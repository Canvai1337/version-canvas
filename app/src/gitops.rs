//! 读取和操作 Git 项目。
//!
//! 原则：动手前先检查，不确定就不做。
//! 这里没有任何会丢弃改动或抹掉历史的操作（没有 reset --hard、clean、强制切换、变基）。

use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

pub type Res<T> = Result<T, String>;

pub(crate) fn trial() -> bool {
    std::env::var_os("CANVAS_TRIAL17").is_some_and(|v| v == "1")
}

const SKIP: &[&str] = &["node_modules", ".venv", "venv", "__pycache__", ".tmp", "dist", "build", "target", ".git"];
const MAX_DEPTH: usize = 4;
const MAX_FILES: usize = 80;
const BIG: u64 = 50 * 1024 * 1024;
/// 看差别时最多读这么多
const MAX_TEXT: usize = 1 << 20;
const MAX_IMAGE: u64 = 40 << 20;

#[derive(Serialize)]
pub struct Commit {
    pub h: String,
    pub p: Vec<String>,
    pub d: String,
    pub s: String,
    pub b: String,
    /// 署名是哪个 AI；没署名就是空的
    pub ai: Vec<String>,
    pub n: usize,
    pub f: Vec<(String, String)>,
}

#[derive(Serialize)]
pub struct Repo {
    name: String,
    path: String,
    main: String,
    /// 现在在哪条线上；没有停在任何线上时为空
    head: String,
    head_sha: String,
    branches: BTreeMap<String, String>,
    pub commits: Arc<Vec<Commit>>,
    /// 界面手里的存档记录还是最新的，这次就不再传一遍
    pub same: bool,
    dirty: usize,
    error: Option<String>,
    /// 其中改动了老文件的数量（切换、合并前必须为 0）
    dirty_tracked: usize,
    busy: bool,
    /// 各条线位置的指纹，操作时带回来核对，防止照着旧画面操作
    pub refs: String,
    /// 自动备份点，不在任何线上；p[0] 是它从哪次存档之后留的
    pub points: Arc<Vec<Commit>>,
    /// 小旗：名字、插在哪次存档上
    pub flags: Vec<(String, String)>,
    /// refs 再加上备份点和小旗的指纹，判断要不要重新传
    pub seen: String,
}

#[derive(Serialize, Debug)]
pub struct Change {
    pub path: String,
    kind: &'static str,
    size: u64,
    pub warn: Option<String>,
    pub blocked: bool,
    pub stamp: String,
}

#[derive(Deserialize)]
pub struct Choice {
    pub path: String,
    pub stamp: String,
}

pub struct Out {
    pub code: i32,
    pub out: Vec<u8>,
    pub err: String,
}

pub(crate) fn run(repo: &Path, args: &[&str], input: Option<Vec<u8>>) -> Res<Out> {
    run_with(repo, args, input, &[])
}

/// 同 run，另外带几个环境变量（比如用一份临时的暂存区）
pub(crate) fn run_with(repo: &Path, args: &[&str], input: Option<Vec<u8>>, env: &[(&str, &std::ffi::OsStr)]) -> Res<Out> {
    let mut c = Command::new("git");
    c.args(["-c", "core.quotepath=false", "-c", "core.fsmonitor=false", "-C"])
        .arg(repo)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("GIT_EDITOR", "true")
        .env("LC_ALL", "C")
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for k in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        c.env_remove(k);
    }
    c.envs(env.iter().copied());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // 不弹黑窗口
    }
    let mut child = c.spawn().map_err(|e| format!("没能启动 Git，确认电脑上装了 Git。（{e}）"))?;
    let writer = input.map(|data| {
        let mut stdin = child.stdin.take().expect("stdin");
        std::thread::spawn(move || {
            let _ = stdin.write_all(&data);
        })
    });
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    if let Some(w) = writer {
        let _ = w.join();
    }
    Ok(Out { code: o.status.code().unwrap_or(-1), out: o.stdout, err: String::from_utf8_lossy(&o.stderr).into_owned() })
}

pub(crate) fn text(repo: &Path, args: &[&str]) -> Option<String> {
    run(repo, args, None).ok().filter(|o| o.code == 0).map(|o| String::from_utf8_lossy(&o.out).into_owned())
}

pub(crate) fn line(repo: &Path, args: &[&str]) -> String {
    text(repo, args).unwrap_or_default().trim().to_string()
}

pub fn must(repo: &Path, args: &[&str], input: Option<Vec<u8>>) -> Res<Out> {
    let o = run(repo, args, input)?;
    if o.code == 0 { Ok(o) } else { Err(friendly(&o.err)) }
}

pub(crate) fn friendly(err: &str) -> String {
    let has = |s: &str| err.contains(s);
    if has("index.lock") {
        "这个项目的 Git 正被别的程序占用，可能是 AI 正在存档。等几秒再试。".into()
    } else if has("Please tell me who you are") || has("unable to auto-detect email") {
        "Git 还不知道你的名字和邮箱，跟 AI 说一声“帮我设好 Git 的名字和邮箱”。".into()
    } else if has("already used by worktree") || has("already checked out") {
        "这条线正在另一个文件夹里使用，不能在这里切过去。".into()
    } else if has("would be overwritten") {
        "有还没存档的文件会被覆盖，所以没有动手。先存一版再试。".into()
    } else {
        let t: String = err.trim().chars().take(400).collect();
        format!("Git 没有执行成功。\n{t}")
    }
}

pub(crate) fn linked_root(dir: &Path) -> bool {
    let top = line(dir, &["rev-parse", "--show-toplevel"]);
    !top.is_empty() && std::fs::canonicalize(dir).is_ok_and(|p| std::fs::canonicalize(top).is_ok_and(|q| p == q))
}

pub fn find_repos(roots: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let subs: Vec<_> = rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).collect();
        // 链接工作树及子模块使用 .git 文件。让 Git 解析它，避免误收父仓库的普通子目录。
        if subs.iter().any(|e| e.file_name() == ".git") || (dir.join(".git").is_file() && linked_root(dir)) {
            out.push(dir.to_path_buf());
        }
        if depth < MAX_DEPTH {
            for e in subs {
                if !SKIP.contains(&e.file_name().to_string_lossy().as_ref()) {
                    walk(&e.path(), depth + 1, out);
                }
            }
        }
    }
    let mut out = vec![];
    for r in roots {
        walk(r, 0, &mut out);
    }
    // 两个扫描目录有重叠时，同一个项目只留一份
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert(p.to_string_lossy().to_lowercase()));
    out
}

pub(crate) fn status_entries(repo: &Path) -> Res<Vec<(String, String)>> {
    let o = must(repo, &["status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=normal"], None)?;
    Ok(split0(&o.out).into_iter().filter(|s| s.len() > 3).map(|s| (s[..2].to_string(), s[3..].to_string())).collect())
}

pub(crate) fn split0(b: &[u8]) -> Vec<String> {
    b.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect()
}

/// 这个项目的 Git 数据放在哪。启动一次 Git 要几十毫秒，所以记住结果
pub(crate) fn git_dir(repo: &Path) -> PathBuf {
    static KNOWN: OnceLock<Mutex<HashMap<PathBuf, PathBuf>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Default::default);
    if let Some(d) = known.lock().unwrap_or_else(|e| e.into_inner()).get(repo).filter(|d| d.join("HEAD").exists()) {
        return d.clone();
    }
    let d = PathBuf::from(line(repo, &["rev-parse", "--absolute-git-dir"]));
    if d.join("HEAD").exists() {
        known.lock().unwrap_or_else(|e| e.into_inner()).insert(repo.to_path_buf(), d.clone());
    }
    d
}

pub(crate) fn busy(repo: &Path) -> bool {
    let dir = git_dir(repo);
    ["MERGE_HEAD", "rebase-merge", "rebase-apply", "CHERRY_PICK_HEAD", "REVERT_HEAD"].iter().any(|f| dir.join(f).exists())
}

/// 各条线停在哪，和现在在哪条线上（没停在线上时，后一项是空的）
#[derive(Default)]
pub(crate) struct Tips {
    pub branches: BTreeMap<String, String>,
    pub head: String,
    pub head_sha: String,
    pub flags: Vec<(String, String)>,
    /// 自动备份点，旧的在前
    pub points: Vec<(String, String)>,
}

pub(crate) const POINTS: &str = "refs/canvas/auto/";

pub(crate) fn tips(repo: &Path) -> Tips {
    checked_tips(repo).unwrap_or_default()
}

pub(crate) fn checked_tips(repo: &Path) -> Res<Tips> {
    let (mut branches, mut flags, mut points) = (BTreeMap::new(), vec![], vec![]);
    let format = "--format=%(refname)%09%(objectname)%09%(*objectname)";
    let refs = must(repo, &["for-each-ref", format, "refs/heads", "refs/tags", POINTS], None)?;
    for l in String::from_utf8_lossy(&refs.out).lines() {
        let mut v = l.split('\t');
        let (Some(name), Some(at)) = (v.next(), v.next()) else { continue };
        let at = v.next().filter(|x| !x.is_empty()).unwrap_or(at).to_string();
        if let Some(n) = name.strip_prefix("refs/heads/") {
            branches.insert(n.to_string(), at);
        } else if let Some(n) = name.strip_prefix("refs/tags/") {
            flags.push((n.to_string(), at));
        } else {
            points.push((name.to_string(), at));
        }
    }
    let file = std::fs::read_to_string(git_dir(repo).join("HEAD")).map_err(|e| format!("无法读取 HEAD。（{e}）"))?;
    let (head, head_sha) = match file.trim().strip_prefix("ref: refs/heads/") {
        Some(b) if b != ".invalid" => (b.to_string(), branches.get(b).cloned().unwrap_or_default()),
        _ => (line(repo, &["symbolic-ref", "--short", "-q", "HEAD"]), line(repo, &["rev-parse", "--verify", "-q", "HEAD"])),
    };
    Ok(Tips { branches, head, head_sha, flags, points })
}

/// 备份点和小旗的指纹
fn mark(t: &Tips) -> String {
    let mut h = DefaultHasher::new();
    (&t.flags, &t.points).hash(&mut h);
    format!("{:x}", h.finish())
}

pub(crate) fn stamp(t: &Tips) -> String {
    let mut h = DefaultHasher::new();
    (&t.branches, &t.head, &t.head_sha).hash(&mut h);
    format!("{:x}", h.finish())
}

fn refs_of(repo: &Path) -> String {
    stamp(&tips(repo))
}

/// 用来判断“有没有变化”的指纹，自动刷新靠它
pub fn signature(repo: &Path) -> String {
    let (refs, st) = std::thread::scope(|s| {
        let st = s.spawn(|| text(repo, &["status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=normal"]));
        let t = tips(repo);
        (format!("{} {}", stamp(&t), mark(&t)), st.join().unwrap_or_default())
    });
    let mut h = DefaultHasher::new();
    st.hash(&mut h);
    format!("{refs}-{:x}-{}", h.finish(), busy(repo))
}

pub(crate) const FORMAT: &str = "--format=%x1e%H%x1f%P%x1f%cI%x1f%s%x1f%b%x1f";

/// 读 git log 用 FORMAT 加 --name-status 打出来的内容
pub(crate) fn parse(log: &str) -> Vec<Commit> {
    log.split('\x1e').skip(1).filter_map(|rec| {
        let v: Vec<&str> = rec.splitn(6, '\x1f').collect();
        if v.len() < 6 {
            return None;
        }
        let files: Vec<(String, String)> =
            v[5].lines().filter_map(|l| l.split_once('\t')).map(|(k, f)| (k.to_string(), f.to_string())).collect();
        Some(Commit {
            h: v[0].into(),
            p: v[1].split_whitespace().map(Into::into).collect(),
            d: v[2].into(),
            s: v[3].into(),
            b: v[4].trim().into(),
            ai: crate::origin::signed(v[4]),
            n: files.len(),
            f: files.into_iter().take(MAX_FILES).collect(),
        })
    }).collect()
}

/// 自动备份点的内容，新的在前。没变过就用上次读的
fn points(repo: &Path, t: &Tips) -> Arc<Vec<Commit>> {
    type Kept = HashMap<PathBuf, (Vec<(String, String)>, Arc<Vec<Commit>>)>;
    static KEPT: OnceLock<Mutex<Kept>> = OnceLock::new();
    if t.points.is_empty() {
        return Default::default();
    }
    let kept = KEPT.get_or_init(Default::default);
    if let Some((_, c)) = kept.lock().unwrap_or_else(|e| e.into_inner()).get(repo).filter(|k| k.0 == t.points) {
        return c.clone();
    }
    let ids = t.points.iter().rev().map(|p| p.1.as_str()).collect::<Vec<_>>().join("\n");
    let log = run(repo, &["log", "--no-walk=unsorted", "--stdin", "--name-status", "--no-renames", FORMAT], Some(ids.into_bytes()));
    let c = Arc::new(log.map(|o| parse(&String::from_utf8_lossy(&o.out))).unwrap_or_default());
    kept.lock().unwrap_or_else(|e| e.into_inner()).insert(repo.to_path_buf(), (t.points.clone(), c.clone()));
    c
}

/// 读存档记录。各条线都没动过就用上次读的
fn history(repo: &Path, t: &Tips, refs: &str) -> Arc<Vec<Commit>> {
    type Kept = HashMap<PathBuf, (String, Arc<Vec<Commit>>)>;
    static KEPT: OnceLock<Mutex<Kept>> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    if let Some((_, c)) = kept.lock().unwrap_or_else(|e| e.into_inner()).get(repo).filter(|k| k.0 == refs) {
        return c.clone();
    }
    let mut commits = vec![];
    let mut args = vec!["log", "--branches", "--date-order", "--reverse", "--diff-merges=first-parent", "--name-status", "--no-renames", FORMAT];
    if !t.head_sha.is_empty() {
        args.push("HEAD");
    }
    let mut read = true;
    if !t.branches.is_empty() || !t.head_sha.is_empty() {
        let log = text(repo, &args);
        read = log.is_some();
        commits = parse(&log.unwrap_or_default());
    }
    let commits = Arc::new(commits);
    if read && refs_of(repo) == refs { // 读的时候又有新存档，就不记，下次重读
        kept.lock().unwrap_or_else(|e| e.into_inner()).insert(repo.to_path_buf(), (refs.to_string(), commits.clone()));
    }
    commits
}

/// have 是界面手里那份的指纹；还是最新的就只传有没有改动，不传存档记录
pub fn read_repo_if(repo: &Path, have: Option<&str>) -> Repo {
    let (t, st) = std::thread::scope(|s| {
        let st = s.spawn(|| status_entries(repo));
        (checked_tips(repo), st.join().unwrap_or_else(|_| Err("无法读取改动。".into())))
    });
    let error = t.as_ref().err().or(st.as_ref().err()).cloned();
    let (t, st) = (t.unwrap_or_default(), st.unwrap_or_default());
    let refs = stamp(&t);
    let seen = format!("{refs} {}", mark(&t));
    let same = have == Some(seen.as_str());
    let (commits, points) = if same { Default::default() } else { (history(repo, &t, &refs), points(repo, &t)) };
    let main = ["main", "master"]
        .iter()
        .map(|s| s.to_string())
        .find(|b| t.branches.contains_key(b))
        .or_else(|| t.branches.contains_key(&t.head).then(|| t.head.clone()))
        .or_else(|| t.branches.keys().next().cloned())
        .unwrap_or_default();
    Repo {
        name: repo.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        path: repo.to_string_lossy().into_owned(),
        main,
        head: t.head,
        head_sha: t.head_sha,
        branches: t.branches,
        commits,
        same,
        dirty: st.iter().map(|(_,path)| path).collect::<HashSet<_>>().len(),
        error,
        dirty_tracked: st.iter().filter(|(k, _)| k != "??").count(),
        busy: busy(repo),
        refs,
        points,
        flags: t.flags,
        seen,
    }
}

pub fn read_repo(repo: &Path) -> Repo {
    read_repo_if(repo, None)
}

/// 发展路线只取当前链和最近的支线。按提交号去重，缺失父节点不能由日期猜测。
pub fn route_history(path:&Path)->Res<serde_json::Value>{
    let tips=checked_tips(path)?;
    let mut seen=HashSet::new();
    let mut commits=Vec::new();
    let mut partial=false;
    if !tips.head_sha.is_empty(){
        for range in [&["--first-parent","-n","65","HEAD"][..],&["-n","193","--branches"][..]]{
            let mut args=vec!["log","--date-order","--diff-merges=first-parent","--name-status","--no-renames",FORMAT];
            args.extend(range);
            let result=must(path,&args,None)?;
            for mut item in parse(&String::from_utf8_lossy(&result.out)){
                if !seen.insert(item.h.clone()){continue}
                item.b.clear();
                item.f.truncate(16);
                item.s=item.s.chars().take(240).collect();
                commits.push(item)
            }
        }
        if !seen.contains(&tips.head_sha){return Err("没有取得当前提交，请在 Git 历史中核对。".into())}
        partial=commits.len()>=193;
    }
    if stamp(&checked_tips(path)?)!=stamp(&tips){return Err("读取期间分支有变化，请重新打开画布。".into())}
    Ok(serde_json::json!({"head":tips.head,"head_sha":tips.head_sha,"branches":tips.branches,
        "path":path,"commits":commits,"flags":tips.flags,"partial":partial}))
}

pub(crate) fn sensitive(path: &str) -> bool {
    let n = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    n.starts_with(".env")
        || n.starts_with("id_rsa")
        || n.starts_with("id_ed25519")
        || [".pem", ".key", ".pfx", ".p12"].iter().any(|e| n.ends_with(e))
        || ["credential", "secret", "token.json", "cookies"].iter().any(|k| n.contains(k))
}

/// 还没存过档的新文件，一个一个列；里面单独的 Git 项目只列文件夹，以 / 结尾
pub(crate) fn untracked(repo: &Path) -> Res<Vec<String>> {
    Ok(split0(&must(repo, &["ls-files", "-o", "--exclude-standard", "-z"], None)?.out))
}

/// 两份清单必须保留同名冲突。不能让未跟踪的替代文件盖掉暂存删除状态。
pub(crate) fn change_paths(repo: &Path) -> Res<BTreeMap<String, String>> {
    let mut all: BTreeMap<_, _> = status_entries(repo)?.into_iter().filter(|(k, _)| k != "??").map(|(k, f)| (f, k)).collect();
    for f in untracked(repo)? {
        all.entry(f).and_modify(|k| *k = "D?".into()).or_insert("??".into());
    }
    Ok(all)
}

/// 先检查路径的每一段。Windows 的设备名即使带扩展名也不能当普通文件打开。
pub(crate) fn path_issue(path: &str) -> Option<&'static str> {
    if path.contains(['\n', '\r']) { return Some("文件名含换行，请改名后重试"); }
    for part in path.split('/') {
        let stem = part.split('.').next().unwrap_or("").trim_end_matches(' ');
        let name = stem.to_ascii_uppercase();
        let port = name.strip_prefix("COM").or_else(|| name.strip_prefix("LPT"));
        if matches!(name.as_str(), "AUX" | "CON" | "PRN" | "NUL" | "CONIN$" | "CONOUT$")
            || port.is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
        {
            return Some("路径含 Windows 保留名，请改名后重试");
        }
    }
    None
}

/// Git 按输入顺序输出内容 ID。外层错误中止整批，内层错误只拦对应文件。
/// 只读模式下 Git 可能在报告编码错误后仍输出一个 ID，不能拿它确认存档。
pub(crate) fn hash_files(repo: &Path, mut names: &[&str]) -> Res<Vec<Res<String>>> {
    let mut ids = Vec::with_capacity(names.len());
    if names.is_empty() { return Ok(ids); }
    let strict = matches!(line(repo, &["config", "--get", "core.safecrlf"]).to_ascii_lowercase().as_str(),
        "true" | "yes" | "on" | "1");
    let skip_eol = if strict && names.len() > 16 { unchanged_eol(repo, names) } else { HashSet::new() };
    while !names.is_empty() {
        // 单个读错会让 Git 停在该文件。限定批次，避免反复发送很长的剩余清单。
        let count = names.len().min(1024);
        let input = (names[..count].join("\n") + "\n").into_bytes();
        let o = run(repo, &["hash-object", "--stdin-paths"], Some(input))?;
        let output = std::str::from_utf8(&o.out).map_err(|_| "Git 返回的内容标识无效。")?;
        let n = output.lines().count();
        if n > count || (o.code == 0 && n != count) { return Err("Git 返回的文件数量不一致，已停止。".into()); }
        let errors: Vec<_> = o.err.lines().filter_map(|s| s.strip_prefix("error: ")).collect();
        for (file, id) in names.iter().zip(output.lines()) {
            if !matches!(id.len(), 40 | 64) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("Git 返回的内容标识无效。".into());
            }
            let bad_encoding = errors.iter().any(|e|
                e.starts_with(&format!("BOM is required in '{file}' if encoded as "))
                || e.starts_with(&format!("BOM is prohibited in '{file}' if encoded as "))
                || e.starts_with(&format!("failed to encode '{file}' from ")));
            ids.push(if bad_encoding {
                Err("文件编码与 Git 属性不一致，请检查编码和 .gitattributes".into())
            } else if strict && !skip_eol.contains(*file) && unsafe_eol(repo, file)? {
                Err("Git 禁止自动转换此文件的换行符，请检查 LF 和 CRLF".into())
            } else { Ok(id.to_string()) });
        }
        names = &names[n..];
        if o.code == 0 { continue; }
        if n == count { return Err(friendly(&o.err)); }
        let Some(file) = names.first() else { return Err(friendly(&o.err)); };
        if !o.err.lines().any(|s| s.starts_with(&format!("fatal: could not open '{file}' for reading:"))
            || s == format!("fatal: unable to hash {file}")
            || s.starts_with(&format!("fatal: {file}: clean filter "))) {
            return Err(friendly(&o.err));
        }
        ids.push(Err("Git 无法读取，请检查权限、文件占用或过滤器后重试".into()));
        names = &names[1..];
    }
    Ok(ids)
}

/// 大批文件先用 Git 排除无换行、二进制和已是目标换行的文件。
/// 只查本批候选路径，命令行给 Windows 留足余量。无法确认的交给 diff。
fn unchanged_eol(repo: &Path, mut files: &[&str]) -> HashSet<String> {
    let mut safe = HashSet::new();
    let mode = line(repo, &["config", "--get", "core.autocrlf"]).to_ascii_lowercase();
    while !files.is_empty() {
        let mut args = vec!["ls-files", "--eol", "-z", "--cached", "--others", "--exclude-standard", "--"];
        let mut bytes = 0;
        while let Some(&name) = files.first() {
            if bytes > 0 && bytes + name.len() > 16000 { break; }
            args.push(name);
            bytes += name.len() + 3;
            files = &files[1..];
        }
        let Some(rows) = text(repo, &args) else { continue; };
        for row in rows.split_terminator('\0') {
            let Some((info, name)) = row.split_once('\t') else { continue; };
            let Some((eol, attrs)) = info.split_once("attr/") else { continue; };
            let attrs = attrs.trim();
            let work = eol.split_ascii_whitespace().nth(1);
            let unchanged = match work {
                Some("w/none") => true,
                Some("w/-text") => !attrs.starts_with("text"),
                Some("w/crlf") => attrs.ends_with("eol=crlf") || (attrs.is_empty() && mode == "true"),
                Some("w/lf") => attrs.ends_with("eol=lf") || (attrs.is_empty() && mode == "input"),
                _ => false,
            };
            if unchanged || attrs == "-text" || (attrs.is_empty() && mode == "false") {
                safe.insert(name.to_owned());
            }
        }
    }
    safe
}

/// 只在仓库启用严格换行检查时询问 Git。hash-object 不写对象时不检查
/// safecrlf，而 diff 会给出实际的转换方向，不需要写入暂存区或对象库。
fn unsafe_eol(repo: &Path, file: &str) -> Res<bool> {
    let o = run(repo, &["diff", "--no-index", "--no-ext-diff", "--no-textconv", "--numstat", "--", "/dev/null", file], None)?;
    if !matches!(o.code, 0 | 1) { return Err(friendly(&o.err)); }
    Ok(o.err.lines().any(|s| s.starts_with(&format!("warning: in the working copy of '{file}', "))
        && (s.contains("LF will be replaced by CRLF") || s.contains("CRLF will be replaced by LF"))))
}

fn index_entries(out: &[u8]) -> Res<HashMap<String, String>> {
    let mut entries = HashMap::new();
    for row in split0(out) {
        let (info, path) = row.split_once('\t').ok_or("暂存清单不完整")?;
        if !info.ends_with(" 0") { return Err("还有未解决的文件冲突，请先处理。".into()); }
        entries.insert(path.to_string(), info.to_string());
    }
    Ok(entries)
}

/// 同一路径只作一次选择，避免把暂存删除和同名新文件混为一谈。
pub fn changes(repo: &Path) -> Res<Vec<Change>> {
    changes_for(repo, None)
}

/// 清单展示全部改动。提交时仍重新查状态和暂存区，只核对勾选项的内容。
pub(crate) fn changes_for(repo: &Path, selected: Option<&HashSet<&str>>) -> Res<Vec<Change>> {
    let all = change_paths(repo)?;
    let index = index_entries(&must(repo, &["ls-files", "--stage", "-z"], None)?.out)?;
    let mut result = vec![];
    let mut read = vec![];
    for (path, k) in all {
        if selected.is_some_and(|s| !s.contains(path.as_str())) { continue; }
        let nested = path.ends_with('/');
        let mut issue = path_issue(&path);
        let m = if issue.is_some() { None } else {
            match repo.join(&path).symlink_metadata() {
                Ok(m) => Some(m),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && k.contains('D') => None,
                Err(_) => { issue = Some("无法检查文件，请检查路径和权限后重试"); None }
            }
        };
        // 暂存删除后同名文件可能被 .gitignore 隐藏，仍不能把它作为删除提交。
        let mixed = (k != "??" && !k.contains(' ')) || (k.starts_with('D') && m.is_some());
        let size = m.as_ref().map_or(0, |m| if m.is_file() { m.len() } else { 0 });
        let mut warn = vec![];
        if let Some(reason) = issue { warn.push(reason); }
        else if nested { warn.push("里面有单独的 Git 项目，要到那个项目里存"); }
        else if mixed { warn.push("暂存版和磁盘版不同，请先在 Git 中确认要保留哪一版"); }
        else if m.as_ref().is_some_and(|m| !m.is_file()) { warn.push("不是普通文件，请在 Git 中单独处理"); }
        let trial_issue = if trial() && warn.is_empty() {
            crate::managed::eligible(repo, &path).err()
        } else { None };
        if let Some(reason) = trial_issue.as_deref() { warn.push(reason); }
        let blocked = !warn.is_empty();
        if size > BIG { warn.push("超过 50 MB 的大文件"); }
        if sensitive(&path) { warn.push("可能有密钥或密码"); }
        if !blocked && m.is_some() { read.push(result.len()); }
        let entry = index.get(&path).map_or("",String::as_str);
        result.push(Change {
            kind: if mixed { "待确认" } else if k == "??" || k.contains('A') { "新增" } else if k.contains('D') { "删除" } else { "修改" },
            size, warn: (!warn.is_empty()).then(|| warn.join("；")), blocked, stamp: format!("{k}|{entry}|"), path,
        });
    }
    let names: Vec<_> = read.iter().map(|&i| result[i].path.as_str()).collect();
    let hashes = hash_files(repo, &names)?;
    for (i, id) in read.into_iter().zip(hashes) {
        let c = &mut result[i];
        match id {
            Ok(id) => c.stamp.push_str(&id),
            Err(reason) => { c.blocked = true; c.warn = Some(reason); }
        }
    }
    Ok(result)
}

pub(crate) fn inside(file: &str) -> Res<()> {
    let ok = !file.is_empty() && Path::new(file).components().all(|c| matches!(c, std::path::Component::Normal(_)));
    if ok { Ok(()) } else { Err("没找到这个文件。".into()) }
}

/// 一个文件改了什么。rev 为空时看还没存的改动；给了 base 就比较这两版。
/// 第一个字节说明后面是什么：D 前后差别，N 新文件的全文，B 不是文字
pub fn diff(repo: &Path, file: &str, rev: &str, base: &str) -> Res<Vec<u8>> {
    inside(file)?;
    let mut out;
    if rev.is_empty() && run(repo, &["cat-file", "-e", &format!("HEAD:{file}")], None)?.code != 0 {
        use std::io::Read;
        out = vec![b'N'];
        let f = std::fs::File::open(repo.join(file)).map_err(|_| "这个文件现在打不开，可能刚被删掉或正在被占用。".to_string())?;
        f.take(MAX_TEXT as u64 + 1).read_to_end(&mut out).map_err(|e| e.to_string())?;
        if out.contains(&0) {
            return Ok(vec![b'B']);
        }
    } else {
        let opt = ["--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "-U3"];
        let rev = if rev.is_empty() { None } else if base.is_empty() { Some(sha(repo, rev)?) } else { Some(tree(repo, rev)?) };
        let base = if base.is_empty() { None } else { Some(tree(repo, base)?) };
        let mut args = if rev.is_some() && base.is_none() { vec!["show", "--format=", "--diff-merges=first-parent"] } else { vec!["diff"] };
        args.extend(opt);
        args.extend(base.as_deref());
        args.extend([rev.as_deref().unwrap_or("HEAD"), "--", file]);
        out = vec![b'D'];
        out.extend(must(repo, &args, None)?.out);
        let body = out.windows(3).position(|w| w == b"\n@@");
        if body.is_none() && String::from_utf8_lossy(&out).contains("\nBinary files ") {
            return Ok(vec![b'B']);
        }
    }
    if out.len() > MAX_TEXT {
        out.truncate(MAX_TEXT);
        if let Some(i) = out.iter().rposition(|c| *c == b'\n') {
            out.truncate(i + 1);
        }
        out.extend(b"\0"); // 结尾的 0 表示没显示完
    }
    Ok(out)
}

/// 取一个文件的内容，给图片前后对比用。before 是改之前的；没有这个文件就返回空
pub fn blob(repo: &Path, file: &str, rev: &str, before: bool) -> Res<Vec<u8>> {
    inside(file)?;
    let big = || Err("图片太大，这里就不显示了。".to_string());
    if rev.is_empty() && !before {
        let p = repo.join(file);
        return match std::fs::metadata(&p) {
            Ok(m) if m.len() > MAX_IMAGE => big(),
            Ok(m) if m.is_file() => std::fs::read(&p).map_err(|e| e.to_string()),
            _ => Ok(vec![]),
        };
    }
    let at = if rev.is_empty() { "HEAD".into() } else { if before { sha(repo, rev)? + "^" } else { tree(repo, rev)? } };
    let spec = format!("{at}:{file}");
    match line(repo, &["cat-file", "-s", &spec]).parse::<u64>() {
        Err(_) => Ok(vec![]),
        Ok(n) if n > MAX_IMAGE => big(),
        Ok(_) => Ok(must(repo, &["cat-file", "blob", &spec], None)?.out),
    }
}

/// 每个操作开头都要过的检查
fn guard(repo: &Path, refs: &str) -> Res<()> {
    if busy(repo) {
        return Err("这个项目有一次合并或变基做到一半，先让 AI 处理完再来。".into());
    }
    if stamp(&checked_tips(repo)?) != refs {
        return Err("刚刚有新的存档，画面已经过时。已为你刷新，看清楚后再试一次。".into());
    }
    Ok(())
}

pub(crate) fn need_clean(repo: &Path) -> Res<()> {
    let n = status_entries(repo)?.iter().filter(|(k, _)| k != "??").count();
    if n > 0 { Err(format!("还有 {n} 处改动没存档。先存一版，再做这一步，免得弄丢。")) } else { Ok(()) }
}

/// 从 from 换到 to 会新冒出来的文件，如果磁盘上已经有同名的（包括被忽略的），就不动手
fn no_clobber(repo: &Path, from: &str, to: &str) -> Res<()> {
    let o = must(repo, &["diff", "--name-only", "--no-renames", "--diff-filter=A", "-z", from, to], None)?;
    match split0(&o.out).into_iter().find(|f| repo.join(f).symlink_metadata().is_ok()) {
        Some(f) => Err(format!("“{f}”这个文件没有存过档，继续的话会被旧版本覆盖，所以没有动手。先把它存档或挪走。")),
        None => Ok(()),
    }
}

/// 只清理本次成功独占创建的锁和临时索引。真实索引在提交成功前始终不变。
struct Reserved(PathBuf);
impl Reserved {
    fn create(p: PathBuf) -> Res<Self> {
        std::fs::File::create_new(&p).map_err(|e| format!("暂存区正被占用或无法写入，请稍后再试。（{e}）"))?;
        Ok(Self(p))
    }
}
impl Drop for Reserved {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
}
fn with_index(repo: &Path, index: &Path, args: &[&str], data: Option<Vec<u8>>) -> Res<Out> {
    let o = run_with(repo, args, data, &[("GIT_INDEX_FILE", index.as_os_str())])?;
    if o.code != 0 { Err(friendly(&o.err)) } else { Ok(o) }
}

pub fn commit_checked(repo: &Path, files: &[Choice], message: &str, refs: &str) -> Res<String> {
    commit_select(repo, files, message, refs, trial()).map(|_| "存好了".into())
}

pub(crate) fn commit_select(repo: &Path, files: &[Choice], message: &str, refs: &str, strict: bool) -> Res<String> {
    guard(repo, refs)?;
    let message = message.trim();
    if message.is_empty() { return Err("写一句这版改了什么。".into()); }
    if strict { crate::managed::check_message(message)?; }
    if files.is_empty() { return Err("至少勾选一项。".into()); }
    let dir = git_dir(repo);
    let index = dir.join("index");
    let _lock = Reserved::create(dir.join("index.lock"))?;
    let before = checked_tips(repo)?;
    if stamp(&before) != refs { return Err("取得暂存区时支线有变化，请重新检查。".into()); }
    if before.head.is_empty() { return Err("现在没有停在支线上，请先从当前位置开一条支线再存档。".into()); }
    let paths = files.iter().map(|f| f.path.as_str()).collect();
    let now: HashMap<_, _> = changes_for(repo, Some(&paths))?.into_iter().map(|c| (c.path.clone(), c)).collect();
    let mut selected = BTreeMap::new();
    for f in files {
        let c = now.get(&f.path).ok_or("文件已变化，请重新打开存档清单。")?;
        if c.blocked { return Err(format!("“{}”{}", f.path, c.warn.as_deref().unwrap_or("暂时不能存档"))); }
        if f.stamp != c.stamp { return Err(format!("“{}”在预览后发生变化，请重新查看差异。",f.path)); }
        selected.insert(f.path.as_str(), c.stamp.rsplit('|').next().unwrap_or_default());
    }
    // read-tree 不接受空索引。先保留唯一目录，里面只写本次操作的临时文件。
    let tmp = dir.join(format!("canvas-commit-{}-{}", std::process::id(), crate::safety::now()));
    std::fs::create_dir(&tmp).map_err(|e| e.to_string())?;
    struct Work(PathBuf);
    impl Drop for Work {
        fn drop(&mut self) {
            for name in ["candidate","publish"] { let _ = std::fs::remove_file(self.0.join(name)); }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let work = Work(tmp);
    let candidate = work.0.join("candidate");
    let publish = work.0.join("publish");
    let git = |args: &[&str], data| with_index(repo, &candidate, args, data);
    let base = if before.head_sha.is_empty() { "--empty" } else { &before.head_sha };
    git(&["read-tree", base], None)?;
    if strict {
        crate::managed::stage_checked(repo, &candidate, selected.iter().map(|(&p, &id)| (p, id)))?;
    } else {
        let spec = selected.keys().copied().collect::<Vec<_>>().join("\0");
        git(&["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"], Some(spec.into_bytes()))?;
    }
    let staged = index_entries(&git(&["ls-files","--stage","-z"],None)?.out)?;
    let delta = git(&["diff","--cached","--name-only","--no-renames","-z"], None)?;
    let mut update = String::new();
    let zeros = "0".repeat(before.head_sha.len().max(40));
    let changed = split0(&delta.out);
    if changed.len() != selected.len() || changed.iter().any(|p| !selected.contains_key(p.as_str())) {
        return Err("实际改动与勾选清单不一致，请重新查看。".into());
    }
    for (path, expected) in selected {
        let info = staged.get(path).map_or("",String::as_str);
        if info.split_whitespace().nth(1).unwrap_or("") != expected {
            return Err(format!("“{path}”在存档时又被改动，请重新查看差异。"));
        }
        if info.is_empty() { update += &format!("0 {zeros}\t{path}\0"); }
        else { update += &format!("{info}\t{path}\0"); }
    }
    // 让 Git 按原时间判断同一秒内的修改，保留未选文件及部分暂存。禁止原地回写旧索引。
    if index.try_exists().map_err(|e| e.to_string())? {
        let old_time = index.metadata().and_then(|m| m.modified()).map_err(|e| e.to_string())?;
        std::fs::copy(&index, &publish).map_err(|e| e.to_string())?;
        std::fs::OpenOptions::new().write(true).open(&publish).and_then(|f| f.set_modified(old_time)).map_err(|e| e.to_string())?;
        with_index(repo, &publish, &["update-index","-z","--index-info"],Some(update.into_bytes()))?;
    } else {
        std::fs::copy(&candidate, &publish).map_err(|e| e.to_string())?;
    }
    let wanted = git(&["write-tree"], None)?.out;
    guard(repo, refs)?;
    let saved = if strict {
        crate::managed::publish(repo, &before, &wanted, message, files)?
    } else {
        git(&["commit", "-q", "-m", message], None)?;
        String::new()
    };
    if text(repo, &["rev-parse","HEAD^{tree}"]).is_none_or(|v| v.as_bytes() != wanted) {
        return Err("已生成存档，但提交检查改变了内容。保留原暂存区，请检查最新存档和改动。".into());
    }
    std::fs::rename(&publish, &index).map_err(|e| format!("已存档，暂存区同步失败，请检查后再操作。（{e}）"))?;
    Ok(saved)
}

#[cfg(test)]
pub fn commit(repo: &Path, files: &[String], message: &str, refs: &str) -> Res<String> {
    let seen = changes(repo)?;
    let choices: Vec<_> = files.iter().map(|path| Choice {
        path: path.clone(), stamp: seen.iter().find(|c| c.path == *path).map(|c| c.stamp.clone()).unwrap_or_default(),
    }).collect();
    commit_checked(repo, &choices, message, refs)
}

pub(crate) fn check_name(repo: &Path, name: &str) -> Res<String> {
    let name = name.trim().replace(' ', "-");
    if name.is_empty() {
        return Err("给支线起个名字。".into());
    }
    if name.starts_with('-') || run(repo, &["check-ref-format", "--branch", &name], None)?.code != 0 {
        return Err("这个名字 Git 不认，换成普通的中文、字母、数字或短横线。".into());
    }
    let taken = line(repo, &["for-each-ref", "--format=%(refname:lstrip=2)", "refs/heads"]);
    if taken.lines().any(|b| b.to_lowercase() == name.to_lowercase()) {
        return Err(format!("已经有一条叫“{name}”的线了，换个名字。"));
    }
    Ok(name)
}

pub(crate) fn sha(repo: &Path, rev: &str) -> Res<String> {
    if rev.len() < 7 || !rev.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("没找到这个存档。".into());
    }
    let s = line(repo, &["rev-parse", "--verify", "-q", &format!("{rev}^{{commit}}")]);
    if s.is_empty() { Err("没找到这个存档。".into()) } else { Ok(s) }
}

/// 一版的全部内容；rev 可以是存档，也可以直接是试合出来的内容
fn tree(repo: &Path, rev: &str) -> Res<String> {
    if rev.len() < 7 || !rev.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("没找到这一版。".into());
    }
    let s = line(repo, &["rev-parse", "--verify", "-q", &format!("{rev}^{{tree}}")]);
    if s.is_empty() { Err("没找到这一版。".into()) } else { Ok(s) }
}

pub(crate) fn branch_ref(repo: &Path, name: &str) -> Res<String> {
    let r = format!("refs/heads/{name}");
    if line(repo, &["rev-parse", "--verify", "-q", &r]).is_empty() { Err(format!("没找到叫“{name}”的线。")) } else { Ok(r) }
}

/// 首次存档前以空树为起点。仍然检查同名文件，不覆盖尚未存档的草稿。
fn current_base(repo: &Path) -> Res<String> {
    let t = checked_tips(repo)?;
    if !t.head_sha.is_empty() { return Ok(t.head_sha); }
    if t.head.is_empty() { return Err("无法确定当前位置，请重新检查项目。".into()); }
    let o = must(repo, &["mktree"], Some(vec![]))?;
    Ok(String::from_utf8_lossy(&o.out).trim().to_owned())
}

pub fn create_branch(repo: &Path, name: &str, from: &str, refs: &str) -> Res<String> {
    guard(repo, refs)?;
    let name = check_name(repo, name)?;
    let from = sha(repo, from)?;
    let base = current_base(repo)?;
    if from != base {
        need_clean(repo)?;
        no_clobber(repo, &base, &from)?;
    }
    must(repo, &["switch", "-q", "--no-overwrite-ignore", "-c", &name, &from], None)?;
    Ok(format!("已开好支线“{name}”，现在就在这条线上"))
}

fn switch_raw(repo: &Path, name: &str) -> Res<()> {
    need_clean(repo)?;
    no_clobber(repo, &current_base(repo)?, &branch_ref(repo, name)?)?;
    must(repo, &["switch", "-q", "--no-overwrite-ignore", "--no-guess", name], None).map(|_| ())
}

pub fn switch(repo: &Path, name: &str, refs: &str) -> Res<String> {
    guard(repo, refs)?;
    switch_raw(repo, name)?;
    Ok(format!("已切到“{name}”，项目文件夹里现在是这条线的内容"))
}

/// 把 source 合进 target。先在内存里试合，有冲突就不碰文件。
pub fn merge(repo: &Path, source: &str, target: &str, refs: &str) -> Res<String> {
    guard(repo, refs)?;
    need_clean(repo)?;
    let (s, t) = (branch_ref(repo, source)?, branch_ref(repo, target)?);
    if run(repo, &["merge-base", "--is-ancestor", &s, &t], None)?.code == 0 {
        return Err(format!("“{source}”的内容已经都在“{target}”里了，不用再合。\n如果之前撤销过这次合并，现在又想要：点当时那个合并节点，选“回到这一版”。"));
    }
    let trial = run(repo, &["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", &t, &s], None)?;
    let parts = split0(&trial.out);
    match trial.code {
        0 => {}
        1 => {
            let files = parts.iter().skip(1).take(12).map(|f| format!("· {f}")).collect::<Vec<_>>().join("\n");
            return Err(format!("两条线改了同一个地方，需要有人拍板，所以没有合并，项目没动。\n{files}\n\n可以跟 AI 说：把“{source}”合进“{target}”，冲突你能定的就定，涉及取舍的列出来问我。"));
        }
        _ => return Err(friendly(&trial.err)),
    }
    let tree = parts.first().cloned().unwrap_or_default();
    let back = line(repo, &["symbolic-ref", "--short", "-q", "HEAD"]);
    if back != target {
        switch_raw(repo, target)?;
    }
    let msg = format!("合并：把「{source}」合进「{target}」");
    let done = no_clobber(repo, "HEAD", &tree)
        .and_then(|_| must(repo, &["merge", "-q", "--no-ff", "--no-overwrite-ignore", "-m", &msg, &s], None));
    if let Err(e) = done {
        if busy(repo) {
            let _ = run(repo, &["merge", "--abort"], None);
        }
        if !back.is_empty() && back != target {
            let _ = switch_raw(repo, &back);
        }
        return Err(e);
    }
    Ok(format!("合好了，现在在“{target}”上"))
}

/// 回到旧版：在后面新加一次存档，内容等于旧版。历史一个都不少。
pub fn restore(repo: &Path, rev: &str, refs: &str) -> Res<String> {
    guard(repo, refs)?;
    need_clean(repo)?;
    if line(repo, &["symbolic-ref", "-q", "HEAD"]).is_empty() {
        return Err("现在没有停在任何一条线上，先切到一条线。".into());
    }
    let old = sha(repo, rev)?;
    let now = current_base(repo)?;
    if tree(repo, &old)? == tree(repo, &now)? {
        return Err("现在的内容和这一版一模一样，不用回。".into());
    }
    no_clobber(repo, &now, &old)?;
    let subject = line(repo, &["log", "-1", "--format=%s", &old]);
    let _ = run(repo, &["update-index", "-q", "--refresh"], None);
    must(repo, &["read-tree", "-m", "-u", &now, &old], None)?;
    let msg = format!("回到旧版：{subject}\n\n内容恢复成 {} 那一版，中间的存档都还在。", &old[..10]);
    if let Err(e) = must(repo, &["commit", "-q", "-m", &msg], None) {
        let _ = run(repo, &["read-tree", "-m", "-u", &old, &now], None);
        return Err(e);
    }
    Ok("已回到这一版，后面的存档也都还在".into())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub struct Dir(pub PathBuf);
    type T = Dir;
    impl T {
        /// 普通文件夹，还没用 Git
        pub fn plain() -> T {
            static N: AtomicUsize = AtomicUsize::new(0);
            let d = std::env::temp_dir().join(format!("版本画布 测试-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
            fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
        pub fn new() -> T {
            let t = T::plain();
            for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "测试"], &["config", "user.email", "t@example.com"],
                      &["config", "core.autocrlf", "false"], &["config", "commit.gpgsign", "false"]] {
                must(&t.0, a, None).unwrap();
            }
            t
        }
        pub fn w(&self, f: &str, s: &str) { let p = self.0.join(f); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(p, s).unwrap(); }
        pub fn r(&self, f: &str) -> Option<String> { fs::read_to_string(self.0.join(f)).ok() }
        pub fn refs(&self) -> String { refs_of(&self.0) }
        pub fn save(&self, m: &str) -> String {
            let f: Vec<String> = changes(&self.0).unwrap().into_iter().map(|c| c.path).collect();
            commit(&self.0, &f, m, &self.refs()).unwrap();
            line(&self.0, &["rev-parse", "HEAD"])
        }
        pub fn head(&self) -> String { line(&self.0, &["symbolic-ref", "--short", "HEAD"]) }
        fn count(&self) -> usize { read_repo(&self.0).commits.len() }
    }
    impl Drop for T { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

    #[test]
    fn 存档_只存勾选的() {
        let t = T::new();
        t.w("稿子 一.md", "1"); t.w("素材/[a] 1.txt", "x"); t.w("别存.txt", "no");
        commit(&t.0, &["稿子 一.md".into(), "素材/[a] 1.txt".into()], "第一版", &t.refs()).unwrap();
        let r = read_repo(&t.0);
        assert_eq!((r.commits.len(), r.commits[0].n, r.dirty), (1, 2, 1));
        // 改、删、新增一起存；别人事先放进暂存区的东西不会被顺带存进去
        t.w("稿子 一.md", "2"); fs::remove_file(t.0.join("素材/[a] 1.txt")).unwrap(); t.w("新.md", "n");
        must(&t.0, &["add", "别存.txt"], None).unwrap();
        commit(&t.0, &["稿子 一.md".into(), "新.md".into(), "素材/[a] 1.txt".into()], "第二版", &t.refs()).unwrap();
        assert_eq!(read_repo(&t.0).commits[1].n, 3);
        assert!(changes(&t.0).unwrap().iter().any(|c| c.path == "别存.txt"));
    }

    #[test]
    fn 存档_删除文件() {
        let t = T::new();
        t.w("a.md", "1"); t.w("b.md", "1"); t.save("一");
        fs::remove_file(t.0.join("a.md")).unwrap();
        t.save("删掉 a");
        assert_eq!(read_repo(&t.0).commits[1].f, vec![("D".to_string(), "a.md".to_string())]);
    }

    #[test]
    fn 存档失败时暂存区恢复原样() {
        let t = T::new();
        t.w("a.md", "1"); t.save("一");

        fs::write(t.0.join(".git/hooks/pre-commit"), "#!/bin/sh\nexit 1\n").unwrap();
        t.w("a.md", "2"); t.w("b.md", "2");
        let before = text(&t.0, &["status", "--porcelain"]).unwrap();
        assert!(commit(&t.0, &["a.md".into(), "b.md".into()], "x", &t.refs()).is_err());
        assert_eq!(text(&t.0, &["status", "--porcelain"]).unwrap(), before);
        assert_eq!((t.count(), t.r("a.md").unwrap().as_str()), (1, "2"));
    }

    #[test]
    fn 提醒大文件密钥和嵌套项目() {
        let t = T::new();
        t.w("a.md", "1"); t.w(".env", "KEY=1"); t.w("套/里面/x.txt", "1");
        must(&t.0.join("套/里面"), &["init", "-q"], None).unwrap();
        fs::File::create(t.0.join("大.mp4")).unwrap().set_len(BIG + 1).unwrap();
        let c = changes(&t.0).unwrap();
        let g = |p: &str| c.iter().find(|x| x.path == p).unwrap_or_else(|| panic!("{p} {c:?}"));
        assert!(g("a.md").warn.is_none() && g(".env").warn.is_some() && g("大.mp4").warn.is_some() && g("套/里面/").blocked);
        assert!(commit(&t.0, &["套/里面/".into()], "x", &t.refs()).is_err());
    }

    #[test]
    fn 路径检查覆盖保留名和多重后缀且不误伤相近名字() {
        for path in ["aux", "Aux.png", "dir/NUL.tar.gz", "con .jpg", "PRN/x", "COM1.txt", "lpt²", "a\nb"] {
            assert!(path_issue(path).is_some(), "{path}");
        }
        for path in ["auxiliary.png", "aux2.txt", "conan", ".aux", "a.aux", "LPT10.txt", "comics/file.md"] {
            assert!(path_issue(path).is_none(), "{path}");
        }
    }

    #[test]
    fn 保留名只拦对应文件_正常文件能单独存档() {
        let t = T::new();
        // 用 Windows 扩展路径重现目录中有文件、Git 却打不开的情况。
        let root = fs::canonicalize(&t.0).unwrap();
        fs::create_dir(root.join("素材")).unwrap();
        fs::write(root.join(r"素材\aux.png"), b"image").unwrap();
        fs::write(root.join("AUX.txt"), b"prompt").unwrap();
        t.w("素材/auxiliary.png", "ok");
        let list = changes(&t.0).unwrap();
        assert_eq!(list.len(), 3);
        for path in ["素材/aux.png", "AUX.txt"] {
            let c = list.iter().find(|c| c.path == path).unwrap();
            assert!(c.blocked && c.warn.as_deref().unwrap().contains("保留"));
            let pick = Choice { path: path.into(), stamp: c.stamp.clone() };
            assert!(commit_checked(&t.0, &[pick], "不能存", &t.refs()).is_err());
        }
        let ok = list.iter().find(|c| c.path == "素材/auxiliary.png").unwrap();
        assert!(!ok.blocked && ok.warn.is_none());
        let pick = Choice { path: ok.path.clone(), stamp: ok.stamp.clone() };
        commit_checked(&t.0, &[pick], "正常文件", &t.refs()).unwrap();
        assert_eq!(line(&t.0, &["ls-files"]), "素材/auxiliary.png");
        assert_eq!(fs::read(root.join("AUX.txt")).unwrap(), b"prompt");
        assert_eq!(fs::read(root.join(r"素材\aux.png")).unwrap(), b"image");
    }

    #[test]
    fn 批量读取遇到独占文件时前后文件仍能核对() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = T::new();
        for name in ["a.txt", "b.txt", "c.txt"] { t.w(name, name); }
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(t.0.join("b.txt")).unwrap();
        let list = changes(&t.0).unwrap();
        assert_eq!(list.len(), 3);
        assert!(list[1].blocked && list[1].warn.is_some());
        for c in [&list[0], &list[2]] {
            assert!(!c.blocked);
            let id = line(&t.0, &["hash-object", "--", &c.path]);
            assert!(!id.is_empty() && c.stamp.ends_with(&id));
        }
        let pick = |i: usize| Choice { path: list[i].path.clone(), stamp: list[i].stamp.clone() };
        assert!(commit_checked(&t.0, &[pick(1)], "禁止", &t.refs()).is_err());
        commit_checked(&t.0, &[pick(0), pick(2)], "可读文件", &t.refs()).unwrap();
        drop(lock);
        let remaining = changes(&t.0).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].path, "b.txt");
        assert!(!remaining[0].blocked);
    }

    #[test]
    fn 跨批次连续读错不能错配内容或漏掉末尾文件() {
        let t = T::new();
        t.w("前.txt", "first"); t.w("尾.txt", "last");
        let mut names = vec!["前.txt"; 1023];
        names.extend(["找不到1.txt", "找不到2.txt", "尾.txt"]);
        let ids = hash_files(&t.0, &names).unwrap();
        assert_eq!(ids.len(), names.len());
        let first = line(&t.0, &["hash-object","前.txt"]);
        let last = line(&t.0, &["hash-object","尾.txt"]);
        assert!(ids[..1023].iter().all(|id| id.as_ref() == Ok(&first)));
        assert!(ids[1023].is_err() && ids[1024].is_err());
        assert_eq!(ids[1025].as_ref(), Ok(&last));
    }

    #[test]
    fn 只警告换行时不误拦_严格模式仍允许指定的换行() {
        let t = T::new();
        must(&t.0, &["config", "core.autocrlf", "true"], None).unwrap();
        must(&t.0, &["config", "core.safecrlf", "warn"], None).unwrap();
        t.w("稿件.txt","text\n");
        assert!(!changes(&t.0).unwrap()[0].blocked);
        must(&t.0, &["config", "core.safecrlf", "true"], None).unwrap();
        t.w(".gitattributes", "*.txt text eol=lf\r\n");
        assert!(changes(&t.0).unwrap().iter().all(|c| !c.blocked));
        t.save("使用项目指定的换行格式");
        assert_eq!(text(&t.0,&["show","HEAD:稿件.txt"]).unwrap(),"text\n");
    }

    #[test]
    fn 严格换行批量检查保留例外并定位错误文件() {
        let t = T::new();
        must(&t.0, &["config", "core.autocrlf", "true"], None).unwrap();
        must(&t.0, &["config", "core.safecrlf", "true"], None).unwrap();
        for i in 0..20 { t.w(&format!("子目录/稿 {i}.md"),"ok\r\n"); }
        t.w(".gitattributes", "*.sh text eol=lf\r\n*.dat -text\r\n");
        t.w("脚本.sh", "ok\n");
        t.w("原样.dat", "ok\n");
        t.w("错误.md", "wrong\n");
        let list = changes(&t.0).unwrap();
        assert_eq!(list.len(), 24);
        assert_eq!(list.iter().filter(|c| c.blocked).map(|c| c.path.as_str()).collect::<Vec<_>>(), ["错误.md"]);
        let names = ["子目录/稿 0.md", "脚本.sh", "原样.dat", "错误.md"];
        let safe = unchanged_eol(&t.0, &names);
        assert_eq!(safe.len(), 3);
        assert!(!safe.contains("错误.md"));
        let (id, new, n) = crate::safety::snapshot_report(&t.0, "严格换行", None).unwrap();
        assert!(new && n == 1);
        assert_eq!(line(&t.0,&["ls-tree","-r","--name-only",&id]).lines().count(), 23);
    }

    #[test]
    fn 单个文件换行被拒绝时前后文件仍能存档() {
        let t = T::new();
        must(&t.0, &["config", "core.autocrlf", "true"], None).unwrap();
        must(&t.0, &["config", "core.safecrlf", "true"], None).unwrap();
        t.w("a.txt", "before\r\n");
        t.w("b 换行.txt", "git refuses this\n");
        t.w("c.txt", "after\r\n");
        let list = changes(&t.0).unwrap();
        assert_eq!(list.len(), 3);
        assert!(!list[0].blocked && list[1].blocked && !list[2].blocked);
        commit(&t.0, &["a.txt".into(), "c.txt".into()], "存可读的", &t.refs()).unwrap();
        assert_eq!(line(&t.0, &["ls-files"]), "a.txt\nc.txt");
        assert_eq!(t.r("b 换行.txt").unwrap(), "git refuses this\n");
    }

    #[test]
    fn 文件编码与属性冲突时只拦错误项() {
        let t = T::new();
        t.w(".gitattributes", "*.utf16 working-tree-encoding=UTF-16\n");
        t.w("a.txt", "ok");
        t.w("b.utf16", "not utf16");
        t.w("c.txt", "ok");
        let list = changes(&t.0).unwrap();
        assert_eq!(list.iter().filter(|c| c.blocked).map(|c| c.path.as_str()).collect::<Vec<_>>(), ["b.utf16"]);
        commit(&t.0, &["a.txt".into(), "c.txt".into()], "只存普通文件", &t.refs()).unwrap();
        assert_eq!(line(&t.0, &["ls-files"]), "a.txt\nc.txt");
    }

    #[test]
    fn 已跟踪的文件独占后不影响未选中的内容() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = T::new();
        t.w("旧稿.md","aaa"); t.w("另一稿.md","aaa"); t.save("初稿");
        t.w("旧稿.md","changed"); t.w("另一稿.md","good");
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(t.0.join("旧稿.md")).unwrap();
        let list = changes(&t.0).unwrap();
        assert!(list.iter().any(|c| c.path=="旧稿.md" && c.blocked), "{list:?}");
        commit(&t.0, &["另一稿.md".into()], "只存另一稿", &t.refs()).unwrap();
        drop(lock);
        assert_eq!(line(&t.0,&["show","HEAD:旧稿.md"]), "aaa");
        assert_eq!(t.r("旧稿.md").unwrap(), "changed");
        assert_eq!(line(&t.0,&["show","HEAD:另一稿.md"]), "good");
    }

    #[test]
    fn 支线合并与同步() {
        let t = T::new();
        t.w("a.md", "1"); let c1 = t.save("一");
        t.w("a.md", "没存的改动");
        create_branch(&t.0, "试 新画风", &c1, &t.refs()).unwrap(); // 从当前位置开，改动跟着走
        assert_eq!((t.head().as_str(), t.r("a.md").unwrap().as_str()), ("试-新画风", "没存的改动"));
        assert!(switch(&t.0, "main", &t.refs()).is_err());
        assert_eq!(t.r("a.md").unwrap(), "没存的改动");
        t.save("支线改动");
        assert!(create_branch(&t.0, "试-新画风", &c1, &t.refs()).is_err());
        assert!(create_branch(&t.0, "--bad", &c1, &t.refs()).is_err());
        switch(&t.0, "main", &t.refs()).unwrap();
        assert_eq!(t.r("a.md").unwrap(), "1");
        t.w("b.md", "主线"); t.save("主线新增");
        merge(&t.0, "main", "试-新画风", &t.refs()).unwrap(); // 同步
        assert_eq!((t.head().as_str(), t.r("b.md").unwrap().as_str()), ("试-新画风", "主线"));
        merge(&t.0, "试-新画风", "main", &t.refs()).unwrap();
        assert_eq!((t.head().as_str(), t.r("a.md").unwrap().as_str()), ("main", "没存的改动"));
        let r = read_repo(&t.0);
        assert_eq!(r.commits.last().unwrap().p.len(), 2);
        assert!(merge(&t.0, "试-新画风", "main", &t.refs()).unwrap_err().contains("不用再合"));
    }

    #[test]
    fn 冲突时什么都不动() {
        let t = T::new();
        t.w("a.md", "1"); let c1 = t.save("一");
        create_branch(&t.0, "x", &c1, &t.refs()).unwrap();
        t.w("a.md", "支线"); t.save("支线");
        switch(&t.0, "main", &t.refs()).unwrap();
        t.w("a.md", "主线"); t.save("主线");
        switch(&t.0, "x", &t.refs()).unwrap();
        let (refs, n) = (t.refs(), t.count());
        let e = merge(&t.0, "x", "main", &refs).unwrap_err();
        assert!(e.contains("a.md"), "{e}");
        assert_eq!((t.refs(), t.count(), t.r("a.md").unwrap()), (refs, n, "支线".into()));
        assert!(!busy(&t.0) && status_entries(&t.0).unwrap().is_empty());
    }

    #[test]
    fn 回到旧版不丢历史() {
        let t = T::new();
        t.w("a.md", "1"); t.w("旧.md", "旧"); let c1 = t.save("亮色");
        t.w("a.md", "2"); fs::remove_file(t.0.join("旧.md")).unwrap(); t.w("新/b.md", "b"); t.save("暗色");
        t.w("没存过.txt", "留着");
        restore(&t.0, &c1, &t.refs()).unwrap();
        assert_eq!((t.r("a.md").unwrap().as_str(), t.r("旧.md").unwrap().as_str(), t.r("新/b.md")), ("1", "旧", None));
        assert_eq!((t.r("没存过.txt").unwrap().as_str(), t.count()), ("留着", 3));
        assert!(restore(&t.0, &c1, &t.refs()).unwrap_err().contains("一模一样"));
        t.w("a.md", "没存");
        assert!(restore(&t.0, &c1, &t.refs()).is_err());
        assert_eq!(t.r("a.md").unwrap(), "没存");
    }

    #[test]
    fn 不覆盖被忽略的文件() {
        let t = T::new();
        t.w("成片.mp4", "旧成片"); t.w("a.md", "1"); let c1 = t.save("一");
        create_branch(&t.0, "旧线", &c1, &t.refs()).unwrap();
        t.w("c.md", "1"); t.save("旧线改动");
        switch(&t.0, "main", &t.refs()).unwrap();
        fs::remove_file(t.0.join("成片.mp4")).unwrap(); t.w(".gitignore", "*.mp4\n"); t.save("不再存成片");
        t.w("成片.mp4", "最新成片，没存档");
        assert_eq!(read_repo(&t.0).dirty, 0);
        assert!(restore(&t.0, &c1, &t.refs()).is_err());
        assert!(switch(&t.0, "旧线", &t.refs()).is_err());
        assert!(create_branch(&t.0, "y", &c1, &t.refs()).is_err());
        assert_eq!((t.r("成片.mp4").unwrap().as_str(), t.head().as_str()), ("最新成片，没存档", "main"));
    }

    #[test]
    fn 画面过时或被占用时拒绝() {
        let t = T::new();
        t.w("a.md", "1"); t.save("一");
        let old = t.refs();
        t.w("a.md", "2"); t.save("AI 存的");
        t.w("a.md", "3");
        assert!(commit(&t.0, &["a.md".into()], "x", &old).unwrap_err().contains("过时"));
        let s = signature(&t.0);
        fs::write(t.0.join(".git/index.lock"), "").unwrap();
        assert!(commit(&t.0, &["a.md".into()], "x", &t.refs()).unwrap_err().contains("占用"));
        fs::remove_file(t.0.join(".git/index.lock")).unwrap();
        assert_eq!(s, signature(&t.0));
        t.save("三");
        assert_ne!(s, signature(&t.0));
    }

    #[test]
    fn 存档_新文件夹里只挑几个() {
        let t = T::new();
        for i in 0..5 { t.w(&format!("试验/图/{i}.txt"), "x"); t.w(&format!("稿/{i}.md"), "x"); }
        let f: Vec<String> = ["试验/图/2.txt", "稿/0.md", "稿/1.md", "稿/2.md", "稿/3.md", "稿/4.md"].map(Into::into).into();
        commit(&t.0, &f, "挑着存", &t.refs()).unwrap();
        let mut got: Vec<String> = read_repo(&t.0).commits[0].f.iter().map(|x| x.1.clone()).collect();
        got.sort();
        let mut want = f.clone(); want.sort();
        assert_eq!(got, want);
        assert_eq!(changes(&t.0).unwrap().len(), 4);
    }

    #[test]
    fn 看差别() {
        let t = T::new();
        let show = |f: &str, rev: &str| String::from_utf8(diff(&t.0, f, rev, "").unwrap()).unwrap();
        t.w("a [1].md", "第一行\n第二行\n"); t.w("图.png", "\0旧"); let c1 = t.save("一");
        t.w("a [1].md", "第一行\n第二行改了\n"); t.w("图.png", "\0新图"); t.w("新.md", "新的\n");
        assert!(show("a [1].md", "").contains("\n-第二行\n+第二行改了\n"));
        assert_eq!((show("新.md", "").as_str(), show("图.png", "").as_str()), ("N新的\n", "B"));
        assert!(show("a [1].md", &c1).contains("+第一行")); // 第一次存档没有上一版
        let b = |rev: &str, before| String::from_utf8(blob(&t.0, "图.png", rev, before).unwrap()).unwrap();
        assert_eq!((b("", true), b("", false), b(&c1, true), b(&c1, false)), ("\0旧".into(), "\0新图".into(), "".into(), "\0旧".into()));
        let c2 = t.save("二");
        assert!(show("a [1].md", &c2).contains("\n-第二行\n+第二行改了\n"));
        assert_eq!((b(&c2, true), b(&c2, false)), ("\0旧".into(), "\0新图".into()));
        t.w("长.md", &"很长的一行\n".repeat(100_000));
        let l = show("长.md", "");
        assert!(l.ends_with('\0') && l.len() <= MAX_TEXT + 1);
        for bad in ["../外面.txt", "C:/Windows/win.ini", "/x", ""] { assert!(diff(&t.0, bad, "", "").is_err() && blob(&t.0, bad, "", false).is_err()); }
    }

    #[test]
    fn 记住的结果不会过时() {
        let t = T::new();
        t.w("a.md", "1"); let c1 = t.save("一");
        let r = read_repo(&t.0);
        assert!(read_repo_if(&t.0, Some(&r.seen)).same && !read_repo_if(&t.0, Some("旧")).same);
        t.w("a.md", "2");
        let again = read_repo_if(&t.0, Some(&r.seen));
        assert_eq!((again.same, again.dirty, again.commits.len()), (true, 1, 0));
        t.save("二");
        let r = read_repo_if(&t.0, Some(&r.seen));
        assert_eq!((r.same, r.commits.len()), (false, 2));
        must(&t.0, &["switch", "-q", "--detach", &c1], None).unwrap(); // 没停在任何线上
        let d = read_repo(&t.0);
        assert_eq!((d.head.as_str(), d.head_sha == c1, d.refs != r.refs), ("", true, true));
        must(&t.0, &["switch", "-q", "main"], None).unwrap();
        must(&t.0, &["branch", "-m", "main", "换了名"], None).unwrap();
        let n = read_repo(&t.0);
        assert_eq!((n.head.as_str(), n.commits.len(), n.refs != r.refs), ("换了名", 2, true));
    }

    #[test]
    fn 拒绝提交后索引字节和时间不变_切换仍拦截() {
        let t=T::new();
        t.w("a.md","branch"); let id=t.save("base");
        must(&t.0,&["branch","other",&id],None).unwrap();
        t.w("a.md","11111");t.save("original");
        let idx=t.0.join(".git/index");
        let before=(fs::read(&idx).unwrap(),fs::metadata(&idx).unwrap().modified().unwrap());
        t.w("a.md","22222");t.w(".git/hooks/pre-commit","#!/bin/sh\nexit 1\n");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        assert!(commit(&t.0,&["a.md".into()],"blocked",&t.refs()).is_err());
        assert_eq!(before,(fs::read(&idx).unwrap(),fs::metadata(&idx).unwrap().modified().unwrap()));
        assert_eq!(changes(&t.0).unwrap().len(),1);
        assert!(crate::safety::print(&t.0).unwrap().is_some());
        assert!(switch(&t.0,"other",&t.refs()).is_err());
        assert_eq!(t.r("a.md").unwrap(),"22222");
        assert!(!t.0.join(".git/index.lock").exists());
    }

    #[test]
    fn 旧预览_部分暂存_同名新增均不误存() {
        let t=T::new();
        t.w("a.md","0"); t.w("b.md","0");t.save("first");
        t.w("a.md","preview");let now=changes(&t.0).unwrap();
        let old=[Choice{path:"a.md".into(),stamp:now[0].stamp.clone()}];
        t.w("a.md","changed");
        assert!(commit_checked(&t.0,&old,"old",&t.refs()).unwrap_err().contains("预览"));
        must(&t.0,&["add","a.md"],None).unwrap();
        t.w("a.md","different");
        assert!(commit(&t.0,&["a.md".into()],"partial",&t.refs()).is_err());
        t.w("b.md","new");commit(&t.0,&["b.md".into()],"other",&t.refs()).unwrap();
        assert_eq!(line(&t.0,&["show",":a.md"]),"changed");
        assert_eq!(line(&t.0,&["show","HEAD:a.md"]),"0");
        fs::rename(t.0.join("a.md"),t.0.join(".git/aside")).unwrap();
        must(&t.0,&["add","-A","--","a.md"],None).unwrap();
        t.w("a.md","same path");
        let ui=changes(&t.0).unwrap();
        assert_eq!(ui.len(),1);assert!(ui[0].blocked);
        assert_eq!(read_repo(&t.0).dirty,1);
        assert!(commit(&t.0,&["a.md".into()],"delete",&t.refs()).is_err());
        assert_eq!(t.r("a.md").unwrap(),"same path");
        t.w(".git/info/exclude","a.md\n");
        assert!(changes(&t.0).unwrap()[0].blocked);
        assert!(commit(&t.0,&["a.md".into()],"ignored replacement",&t.refs()).is_err());
    }

    #[test]
    fn 游离状态先开支线_不能直接存() {
        let t=T::new();t.w("a.md","one");let id=t.save("base");
        must(&t.0,&["switch","--detach","-q"],None).unwrap();t.w("a.md","two");
        assert!(commit(&t.0,&["a.md".into()],"orphan",&t.refs()).unwrap_err().contains("支线"));
        create_branch(&t.0,"keep",&id,&t.refs()).unwrap();
        let saved=t.save("kept");
        assert_eq!(line(&t.0,&["rev-parse","refs/heads/keep"]),saved);
    }

    #[test]
    fn 读取错误与隐藏新文件() {
        let t=T::new(); t.w("a.md","a");t.save("base");
        must(&t.0,&["config","status.showUntrackedFiles","no"],None).unwrap();
        t.w("new.md","new");
        let r=read_repo(&t.0);
        assert!(r.error.is_none() && r.dirty == 1 && crate::safety::print(&t.0).unwrap().is_some());
        fs::rename(t.0.join(".git/index"),t.0.join(".git/original")).unwrap();
        t.w(".git/index","invalid fixture");
        assert!(read_repo_if(&t.0,Some(&r.seen)).error.is_some());
        assert!(need_clean(&t.0).is_err() && crate::safety::print(&t.0).is_err());
    }

    #[test]
    fn 扫描链接工作树和原仓库() {
        let t=T::new();t.w("a.md","base");t.save("base");
        let root=T::plain();let p=root.0.join("另一个 工作树");
        must(&t.0,&["worktree","add","-q","-b","parallel",p.to_str().unwrap()],None).unwrap();
        root.w("假的/.git","gitdir: invalid\n");
        assert!(crate::folder::preview(p.to_str().unwrap()).unwrap().already);
        assert_eq!(find_repos(&[root.0.clone(),p.clone(),t.0.clone()]),[p.clone(),t.0.clone()]);
        std::fs::write(p.join("a.md"),"changed").unwrap();
        commit(&p,&["a.md".into()],"parallel",&refs_of(&p)).unwrap();
        assert_eq!(line(&p,&["show","HEAD:a.md"]),"changed");
        assert_eq!(line(&t.0,&["show","HEAD:a.md"]),"base");
    }

    #[test]
    fn 首次存档前可从备份恢复或建支线且不覆盖草稿() {
        for branch in [true,false] {
            let t=T::new();t.w("稿.md","old");
            let (p,_)=crate::safety::snapshot(&t.0,"初稿",None).unwrap();
            let action=|| if branch {create_branch(&t.0,"保留",&p,&t.refs())} else {restore(&t.0,&p,&t.refs())};
            t.w("稿.md","new");
            assert!(action().unwrap_err().contains("覆盖"));
            assert_eq!(t.r("稿.md").unwrap(),"new");
            fs::rename(t.0.join("稿.md"),t.0.join("当前另存.md")).unwrap();
            action().unwrap();
            assert_eq!(t.r("稿.md").unwrap(),"old");
            assert_eq!(t.r("当前另存.md").unwrap(),"new");
            assert_eq!(t.head(),if branch {"保留"} else {"main"});
        }
    }

    #[test]
    fn 换行转换和相邻文件改动不影响选中存档() {
        let t = T::new();
        must(&t.0,&["config","core.autocrlf","true"],None).unwrap();
        t.w("文本.txt","one\r\n");t.w("另外.txt","a\r\n");t.save("first");
        t.w("文本.txt","two\r\n");t.w("另外.txt","b\r\n");
        commit(&t.0,&["文本.txt".into()],"only",&t.refs()).unwrap();
        assert_eq!(text(&t.0,&["show","HEAD:文本.txt"]).unwrap(),"two\n");
        assert_eq!(changes(&t.0).unwrap()[0].path,"另外.txt");
        assert!(need_clean(&t.0).is_err());
    }

    #[test]
    fn 合并节点显示相对目标分支的文件和差异() {
        let t = T::new();
        t.w("稿.md","旧稿");let old=t.save("第一版");
        create_branch(&t.0,"side",&old,&t.refs()).unwrap();
        t.w("稿.md","新稿");t.save("支线修改");
        merge(&t.0,"side","main",&t.refs()).unwrap();
        let r=read_repo(&t.0);
        let m=r.commits.last().unwrap();
        assert_eq!(m.f, [("M".into(),"稿.md".into())]);
        let out=String::from_utf8(diff(&t.0,"稿.md",&m.h,"").unwrap()).unwrap();
        assert!(out.contains("-旧稿") && out.contains("+新稿"));
    }

    #[test]
    fn 首次只存选中路径且保留其他暂存() {
        let t=T::new(); t.w("a","a");t.w("b","b");
        must(&t.0,&["add","b"],None).unwrap();
        commit(&t.0,&["a".into()],"只存 a",&t.refs()).unwrap();
        assert_eq!(line(&t.0,&["ls-tree","--name-only","HEAD"]),"a");
        assert_eq!(line(&t.0,&["show",":b"]),"b");
    }
}
