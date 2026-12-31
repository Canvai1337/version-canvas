//! 1.7 受控写入。调用方校验沙盒、权限、任务归属和请求幂等；这里核对真实 Git 与磁盘。
use crate::folder::BIG_ONE;
use crate::gitops::{self, Choice, Res, Tips};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::{Component, Path},
};

const MAX_BATCH: u64 = 200 << 20;
const STALE: &str = "项目、支线或文件已变化，请重新检查，不会沿用旧清单。";

/// 只看相对路径，不探测磁盘，供采集和备份共用。
pub fn excluded(relative: &str) -> bool {
    relative.split(['/', '\\']).any(|part| {
        let name = part.to_ascii_lowercase();
        gitops::sensitive(&name)
            || matches!(
                name.as_str(),
                ".git"
                    | ".svn"
                    | ".hg"
                    | ".ssh"
                    | ".aws"
                    | ".gnupg"
                    | ".npmrc"
                    | ".netrc"
                    | "_netrc"
                    | ".venv"
                    | "venv"
                    | "__pycache__"
                    | "node_modules"
                    | ".cache"
                    | "cache"
                    | "logs"
                    | "target"
                    | "build"
                    | "dist"
                    | ".next"
                    | ".turbo"
                    | "out"
                    | "tmp"
                    | ".tmp"
                    | "缓存"
                    | "构建输出"
                    | "运行日志"
                    | "id_dsa"
                    | "id_ecdsa"
                    | "desktop.ini"
                    | "thumbs.db"
            )
            || [".log", ".tmp", ".pyc", ".kdbx", ".jks", ".ppk", ".keystore"]
                .iter()
                .any(|suffix| name.ends_with(suffix))
    })
}

pub(crate) fn safe_name(relative: &str) -> Res<()> {
    gitops::inside(relative)?;
    if relative.contains(['\\', ':'])
        || relative.chars().any(char::is_control)
        || relative
            .split('/')
            .any(|p| p.is_empty() || p.ends_with([' ', '.']) || p.eq_ignore_ascii_case("git~1"))
        || gitops::path_issue(relative).is_some()
        || excluded(relative)
    {
        return Err("排除敏感名称、缓存或异常路径。".into());
    }
    Ok(())
}

pub(crate) fn check_text(text: &str) -> Res<()> {
    // 不在错误、状态或日志中回显命中片段。保守拒绝无法判定的疑似凭据。
    let sensitive = text.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        if [
            "test_only_not_a_secret",
            "private key-----",
            "bearer ",
            "github_pat_",
            "ghp_",
            "xoxb-",
            "sk-proj-",
            "-----begin openssh private",
        ]
        .iter()
        .any(|prefix| lower.contains(prefix))
        {
            return true;
        }
        if lower
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
            .any(|word| {
                (word.starts_with("sk-") && word.len() >= 16)
                    || (word.starts_with("akia") && word.len() == 20)
            })
        {
            return true;
        }
        // 同一行中可能有多个 JSON 键。匹配实际赋值，不把空的配置模板当成凭据。
        lower.match_indices(['=', ':']).any(|(i, _)| {
            let key = lower[..i].trim_end_matches([' ', '\t', '"', '\'']);
            let private = [
                "password",
                "passwd",
                "pwd",
                "secret",
                "token",
                "api_key",
                "api-key",
                "apikey",
                "access_key",
                "accesskey",
                "access_key_id",
                "authorization",
                "private_key",
                "privatekey",
                "private-key",
                "cookie",
                "密钥",
                "口令",
                "密码",
            ]
            .iter()
            .any(|suffix| key.ends_with(suffix));
            if !private {
                return false;
            }
            let value = lower[i + 1..].trim_start();
            !value.starts_with("\"\"") && !value.starts_with("''")
        })
    });
    if sensitive {
        return Err("检测到疑似敏感内容，不会自动保存。".into());
    }
    Ok(())
}

pub(crate) fn check_message(message: &str) -> Res<()> {
    if message.len() > 8192 || message.contains('\0') {
        return Err("存档说明过长或含无效字符。".into());
    }
    check_text(message)
}

fn link(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & (0x400 | 0x1000) != 0 {
            return true;
        } // 文件联接或离线占位
    }
    m.is_symlink()
}

/// 拒绝中间目录联接、嵌套仓库、特殊设备、大文件和改名二进制，即使没有扩展名。
fn safe_bytes(repo: &Path, relative: &str) -> Res<Vec<u8>> {
    safe_name(relative)?;
    let mut p = repo.to_owned();
    let mut parts = relative.split('/').peekable();
    while let Some(part) = parts.next() {
        p.push(part);
        let m = p
            .symlink_metadata()
            .map_err(|_| "文件缺失、不可读或已删除，需人工确认。")?;
        if link(&m) {
            return Err("不能经过文件链接或目录联接。".into());
        }
        if parts.peek().is_some() && (!m.is_dir() || p.join(".git").try_exists().unwrap_or(true)) {
            return Err("不能跨越嵌套仓库或异常目录。".into());
        }
        if parts.peek().is_none() && (!m.is_file() || m.len() > BIG_ONE) {
            return Err("只处理不超过 20 MiB 的普通文件。".into());
        }
    }
    let mut open = fs::OpenOptions::new();
    open.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        open.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let mut data = Vec::new();
    open.open(&p)
        .and_then(|f| f.take(BIG_ONE + 1).read_to_end(&mut data))
        .map_err(|_| "文件暂时无法读取。")?;
    if data.len() as u64 > BIG_ONE {
        return Err("单个文件超过 20 MiB。".into());
    }
    let text = std::str::from_utf8(&data).map_err(|_| "自动存档仅支持 UTF-8 文本。请核对文件编码。")?;
    if data
        .iter()
        .any(|b| *b < 32 && !matches!(*b, b'\n' | b'\r' | b'\t' | 0x0c))
    {
        return Err("疑似二进制文件，需独立保护。".into());
    }
    check_text(text)?;
    Ok(data)
}

pub fn eligible(repo: &Path, relative: &str) -> Res<()> {
    safe_bytes(repo, relative).map(|_| ())
}

fn ready(repo: &Path) -> Res<Tips> {
    if !gitops::linked_root(repo) || gitops::busy(repo) {
        return Err("工作目录异常或 Git 操作尚未完成。".into());
    }
    let dir = gitops::git_dir(repo);
    if [
        "sequencer",
        "index.lock",
        "HEAD.lock",
        "BISECT_START",
        "REBASE_HEAD",
    ]
    .iter()
    .any(|p| dir.join(p).try_exists().unwrap_or(true))
    {
        return Err("工作目录异常或 Git 操作尚未完成。".into());
    }
    let tips = gitops::checked_tips(repo)?;
    if tips.head.is_empty() {
        return Err("当前未停在支线上。".into());
    }
    Ok(tips)
}

pub fn proposal(repo: &Path, files: &[String]) -> Res<Value> {
    if files.is_empty() {
        return Err("需要提供已确认归属的文件。".into());
    }
    let before = ready(repo)?;
    let mut selected = HashSet::new();
    let mut total = 0;
    for path in files {
        if !selected.insert(path.as_str()) {
            return Err("有重复的文件路径。".into());
        }
        total += safe_bytes(repo, path)?.len() as u64;
        if total > MAX_BATCH {
            return Err("清单总量超过 200 MiB，请分批检查。".into());
        }
    }
    let changes = gitops::changes_for(repo, Some(&selected))?;
    if changes.len() != files.len() {
        return Err("部分文件没有改动或被忽略，请刷新后选择。".into());
    }
    let mut entries = Vec::new();
    for c in changes {
        if c.blocked || c.warn.is_some() || c.stamp.ends_with('|') {
            return Err(format!(
                "“{}”{}",
                c.path,
                c.warn.as_deref().unwrap_or("不适合自动存档。")
            ));
        }
        entries.push(json!({"path":c.path,"stamp":c.stamp}));
    }
    let refs = gitops::stamp(&before);
    if gitops::stamp(&gitops::checked_tips(repo)?) != refs {
        return Err(STALE.into());
    }
    Ok(json!({"head":before.head_sha,"branch":before.head,"refs":refs,"files":entries}))
}

pub fn save(repo: &Path, plan: &Value, message: &str, ai: &str) -> Res<String> {
    let tips = ready(repo)?;
    let refs = gitops::stamp(&tips);
    if plan["head"] != tips.head_sha || plan["branch"] != tips.head || plan["refs"] != refs {
        return Err(STALE.into());
    }
    let files: Vec<Choice> = serde_json::from_value(plan["files"].clone()).map_err(|_| "缺少文件清单。")?;
    let mut paths = HashSet::new();
    for item in &files {
        safe_name(&item.path)?;
        if !paths.insert(&item.path) || item.stamp.ends_with('|') {
            return Err(STALE.into());
        }
    }
    let msg = message.trim();
    if msg.is_empty()
        || !crate::origin::signed(msg).is_empty()
        || msg.lines().any(|l| {
            l.split_once([':', '：'])
                .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("ai"))
        })
    {
        return Err("请填写不带署名的存档说明，执行者由画布记录。".into());
    }
    let signed = match ai {
        "用户" => msg.to_string(),
        "Codex" | "Dot" | "Claude Code" | "DeepSeek Harness" | "Antigravity" | "DSH" => {
            format!("{msg}\n\nAI: {ai}")
        }
        _ => return Err("无法确认执行工具，不自动署名。".into()),
    };
    gitops::commit_select(repo, &files, &signed, &refs, true)
}

/// 从已核对的字节写临时索引，不让 Git 再按文件名读入另一份可能含密钥的内容。
pub(crate) fn stage_checked<'a>(
    repo: &Path,
    index: &Path,
    files: impl Iterator<Item = (&'a str, &'a str)>,
) -> Res<()> {
    let env = [("GIT_INDEX_FILE", index.as_os_str())];
    let entries = gitops::run_with(repo, &["ls-files", "--stage", "-z"], None, &env)?;
    if entries.code != 0 {
        return Err("无法核对临时索引。".into());
    }
    let rows = gitops::split0(&entries.out);
    let modes: HashMap<_, _> = rows
        .iter()
        .filter_map(|s| {
            let (info, path) = s.split_once('\t')?;
            Some((path, info.split_whitespace().next()?))
        })
        .collect();
    let mut update = String::new();
    let mut total = 0u64;
    for (path, id) in files {
        let bytes = safe_bytes(repo, path)?;
        total += bytes.len() as u64;
        if total > MAX_BATCH {
            return Err("本批文件超过 200 MiB。".into());
        }
        let mode = modes.get(path).copied().unwrap_or("100644");
        if !matches!(mode, "100644" | "100755") || id.is_empty() {
            return Err("不自动处理链接、子模块或删除操作。".into());
        }
        let out = gitops::must(
            repo,
            &["hash-object", "-w", "--stdin", &format!("--path={path}")],
            Some(bytes),
        )?;
        if String::from_utf8_lossy(&out.out).trim() != id {
            return Err(STALE.into());
        }
        update.push_str(&format!("{mode} {id}\t{path}\0"));
    }
    if !update.is_empty() {
        let out = gitops::run_with(
            repo,
            &["update-index", "-z", "--index-info"],
            Some(update.into_bytes()),
            &env,
        )?;
        if out.code != 0 {
            return Err(gitops::friendly(&out.err));
        }
    }
    Ok(())
}

/// 用预览时的分支名和父提交做 CAS。即使其他工具同时推进支线，也不替换它的历史。
pub(crate) fn publish(
    repo: &Path,
    before: &Tips,
    wanted: &[u8],
    message: &str,
    files: &[Choice],
) -> Res<String> {
    let tree = std::str::from_utf8(wanted).map_err(|_| STALE)?.trim();
    let mut args = vec!["commit-tree", tree];
    if !before.head_sha.is_empty() {
        args.extend(["-p", &before.head_sha]);
    }
    let out = gitops::must(repo, &args, Some(format!("{message}\n").into_bytes()))?;
    let id = String::from_utf8(out.out).map_err(|_| STALE)?.trim().to_owned();
    let names: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
    for (f, oid) in files.iter().zip(gitops::hash_files(repo, &names)?) {
        if f.stamp.rsplit('|').next() != Some(oid?.as_str()) {
            return Err(STALE.into());
        }
    }
    if gitops::busy(repo) || gitops::stamp(before) != gitops::stamp(&gitops::checked_tips(repo)?) {
        return Err(STALE.into());
    }
    let branch = format!("refs/heads/{}", before.head);
    gitops::must(
        repo,
        &[
            "update-ref",
            "-m",
            "版本画布 1.7 存一版",
            &branch,
            &id,
            &before.head_sha,
        ],
        None,
    )?;
    let current = gitops::checked_tips(repo)?;
    if current.head != before.head || current.head_sha != id {
        return Err(format!("已生成 {id}，但工作区已切换，保留原暂存区，请核对。"));
    }
    Ok(id)
}

pub fn fork(repo: &Path, from: &str, name: &str, dest: &Path) -> Res<String> {
    let before = ready(repo)?;
    if !matches!(from.len(), 40 | 64) || gitops::sha(repo, from)? != from {
        return Err("请选择完整的起点提交编号。".into());
    }
    let mut parts = name.splitn(3, '-');
    if parts.next() != Some("试")
        || parts.next().is_none_or(str::is_empty)
        || parts.next().is_none_or(str::is_empty)
        || name.contains(['/', '\\'])
        || gitops::check_name(repo, name)? != name
    {
        return Err("请用“试-工具-方案名”命名新支线，不使用目录分隔符或空格。".into());
    }
    if !dest.is_absolute()
        || dest
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err("工作目录须使用绝对路径。".into());
    }
    let parent = dest.parent().ok_or("请选择父目录。")?;
    let leaf = dest
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("工作目录名无效。")?;
    safe_name(leaf)?;
    if !matches!(dest.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Err("目标已存在或不可检查，不复用工作目录。".into());
    }
    for a in parent.ancestors() {
        let m = a.symlink_metadata().map_err(|_| "请选择存在的独立父目录。")?;
        if !m.is_dir() || link(&m) || a.join(".git").try_exists().unwrap_or(true) {
            return Err("不能将工作树放入另一工作树或经过目录联接。".into());
        }
    }
    let target = dest.to_str().ok_or("不能读取工作目录名。")?;
    gitops::must(
        repo,
        &[
            "worktree",
            "add",
            "--quiet",
            "--no-track",
            "-b",
            name,
            "--",
            target,
            from,
        ],
        None,
    )?;
    let current = gitops::checked_tips(repo)?;
    let created = gitops::checked_tips(dest)?;
    if current.head != before.head
        || current.head_sha != before.head_sha
        || created.head != name
        || created.head_sha != from
    {
        return Err("新支线已建立，复核时发现工作目录变化，请手动核对。".into());
    }
    Ok(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::{line, must, tests::Dir};

    fn seed() -> (Dir, String) {
        let t = Dir::new();
        t.w("readme.md", "初版");
        let base = t.save("稳定版");
        (t, base)
    }

    #[test]
    fn 提交只保存本任务并且保留其他人的部分暂存() {
        let (t, base) = seed();
        t.w("readme.md", "A 已暂存");
        must(&t.0, &["add", "readme.md"], None).unwrap();
        t.w("readme.md", "A 继续写");
        t.w("b/内容.txt", "B 任务");
        t.w("未知.txt", "未归属");
        assert!(proposal(&t.0, &["readme.md".into()]).is_err());
        let p = proposal(&t.0, &["b/内容.txt".into()]).unwrap();
        assert_eq!(p["head"], base);
        assert_eq!(p["branch"], "main");
        let id = save(&t.0, &p, "保存 B", "Dot").unwrap();
        assert_eq!(line(&t.0, &["rev-parse", "HEAD"]), id);
        assert_eq!(line(&t.0, &["log", "-1", "--format=%B"]), "保存 B\n\nAI: Dot");
        assert_eq!(line(&t.0, &["show", ":readme.md"]), "A 已暂存");
        assert_eq!(line(&t.0, &["show", "HEAD:readme.md"]), "初版");
        assert_eq!(t.r("readme.md").unwrap(), "A 继续写");
        assert_eq!(line(&t.0, &["diff", "--name-only", &base, "HEAD"]), "b/内容.txt");
        assert!(save(&t.0, &p, "重复", "Dot").is_err());
        t.w("b/内容.txt", "手动修改");
        let p = proposal(&t.0, &["b/内容.txt".into()]).unwrap();
        save(&t.0, &p, "补充", "用户").unwrap();
        assert_eq!(line(&t.0, &["log", "-1", "--format=%B"]), "补充");
    }

    #[test]
    fn 支线和文件过期都不写入() {
        let (t, base) = seed();
        t.w("a.txt", "first");
        let p = proposal(&t.0, &["a.txt".into()]).unwrap();
        t.w("a.txt", "again");
        assert!(save(&t.0, &p, "同长改动", "Dot").is_err());
        t.w("a.txt", "first");
        assert!(save(&t.0, &p, "冒充\n\nAI: 其他", "Dot").is_err());
        must(&t.0, &["switch", "-c", "other"], None).unwrap();
        assert!(save(&t.0, &p, "换线后不提交", "Dot").is_err());
        assert_eq!(line(&t.0, &["rev-parse", "HEAD"]), base);
        t.w(".git/MERGE_HEAD", &base);
        assert!(proposal(&t.0, &["a.txt".into()]).is_err());
    }

    #[test]
    fn 从同一稳定点独立开线且不动原目录() {
        let (t, base) = seed();
        t.w("readme.md", "工作中");
        let parent = Dir::plain();
        for name in ["试-用户-清单", "试-Codex-深色", "试-Dot-分支"] {
            let dest = parent.0.join(name);
            assert_eq!(fork(&t.0, &base, name, &dest).unwrap(), name);
            assert_eq!(line(&dest, &["rev-parse", "HEAD"]), base);
            assert_eq!(fs::read_to_string(dest.join("readme.md")).unwrap(), "初版");
            assert!(fork(&t.0, &base, "试-Dot-占用", &dest).is_err());
            assert!(fork(&t.0, &base, name, &parent.0.join("新工作树")).is_err());
        }
        assert_eq!(t.head(), "main");
        assert_eq!(t.r("readme.md").unwrap(), "工作中");
        assert!(fork(&t.0, &base, "试-Dot-嵌套", &t.0.join("新工作树")).is_err());
        assert!(fork(&t.0, "HEAD", "试-Dot-存档", &parent.0.join("新工作树")).is_err());
    }

    #[test]
    fn 拒绝异常路径新文件名和伪装敏感内容() {
        let (t, _) = seed();
        for path in [
            ".env",
            "credentials.json",
            ".git/config",
            "tmp/old",
            "../file",
            "one/../file",
            "a:.b",
            "aux.txt",
            "node_modules/a.js",
        ] {
            assert!(eligible(&t.0, path).is_err());
        }
        t.w("测试.txt", "TEST_ONLY_NOT_A_SECRET");
        t.w("foo", "bad\0text");
        t.w("普通.txt", "one: value, \"api_key\": \"fake-value\"");
        t.w("子/.git", "模拟嵌套仓库");
        t.w("子/文件.md", "abc");
        fs::File::create(t.0.join("未命名"))
            .unwrap()
            .set_len(BIG_ONE + 1)
            .unwrap();
        for path in ["测试.txt", "foo", "普通.txt", "子/文件.md", "未命名"] {
            assert!(eligible(&t.0, path).is_err(), "{path}");
        }
        t.w("settings.example.json", "{\"api_key\":\"\", \"theme\":\"night\"}");
        assert!(eligible(&t.0, "settings.example.json").is_ok());
    }

    #[test]
    fn 新仓首次受控提交不需要假父节点() {
        let t = Dir::new();
        t.w("a.txt", "first");
        let p = proposal(&t.0, &["a.txt".into()]).unwrap();
        let id = save(&t.0, &p, "测试首版", "Codex").unwrap();
        assert_eq!(line(&t.0, &["log", "-1", "--format=%H %P"]), id);
        assert!(gitops::status_entries(&t.0).unwrap().is_empty());
    }

    #[test]
    fn two_writers_do_not_publish_the_same_request_twice() {
        let (t, _) = seed();
        t.w("复核.md", "已核对");
        let p = proposal(&t.0, &["复核.md".into()]).unwrap();
        let barrier = std::sync::Barrier::new(2);
        let attempt = || {
            barrier.wait();
            save(&t.0, &p, "复核记录", "Codex")
        };
        let (a, b) = std::thread::scope(|scope| {
            let background = scope.spawn(attempt);
            let foreground = attempt();
            (foreground, background.join().unwrap())
        });
        assert_ne!(a.is_ok(), b.is_ok());
        assert_eq!(line(&t.0, &["rev-list", "--count", "HEAD"]), "2");
        assert!(gitops::status_entries(&t.0).unwrap().is_empty());
    }

    #[test]
    fn trial_backup_uses_the_same_content_policy_as_save() {
        // 单独进程启用试用环境，其他并行测试仍保留原始回归设置。
        if !gitops::trial() {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "managed::tests::trial_backup_uses_the_same_content_policy_as_save",
                ])
                .env("CANVAS_TRIAL17", "1")
                .output()
                .unwrap();
            assert!(
                child.status.success(),
                "{}",
                String::from_utf8_lossy(&child.stdout)
            );
            assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"));
            return;
        }
        let (t, old) = seed();
        t.w("普通.txt", "password = \"sample-do-not-store\"");
        t.w("伪装.txt", "abc\0xyz");
        t.w("说明.md", "保留这个草稿");
        let (id, created, skipped) = crate::safety::snapshot_report(&t.0, "自动备份", None).unwrap();
        assert!(created);
        assert_eq!(skipped, 2);
        assert_eq!(line(&t.0, &["diff", "--name-only", &old, &id]), "说明.md");
        assert!(crate::safety::snapshot(&t.0, "取回前保护", Some("普通.txt")).is_err());
        assert!(gitops::commit(&t.0, &["普通.txt".into()], "人工保存", &t.refs()).is_err());
        assert_eq!(line(&t.0, &["rev-parse", "HEAD"]), old);
        assert_eq!(line(&t.0, &["ls-files"]), "readme.md");
        let secret_id = line(&t.0, &["hash-object", "普通.txt"]);
        assert!(!secret_id.is_empty());
        assert_ne!(
            gitops::run(&t.0, &["cat-file", "-e", &secret_id], None)
                .unwrap()
                .code,
            0
        );
    }
}
