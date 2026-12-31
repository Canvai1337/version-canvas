//! 防丢：自动备份点、拿回一个文件、抄到另一块硬盘、看哪些没被保护。
//!
//! 备份点是一次放在 refs/canvas/auto/ 下的存档，不在任何线上。
//! 做备份点用的是一份临时的暂存区，不碰项目里的文件，也不碰原来的暂存区。

use crate::folder::{kind_of, BIG_ONE, KINDS, TOOLS};
use crate::gitops::*;
use serde::Serialize;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// 新加的图片、视频这类，加起来超过这么多就不进备份点
const NEW_MEDIA: u64 = 200 << 20;
/// 最近这么多个备份点全留，更早的每天留最后一个
const KEEP: usize = 60;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn mtime(p: &Path) -> (u64, u64) {
    std::fs::metadata(p).map_or((0, 0), |m| {
        (m.len(), m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64))
    })
}

#[derive(Default)]
struct Plan {
    // 只有明确删除的文件才用空内容 ID。打不开的文件始终留在 skipped。
    files: BTreeMap<String, String>,
    skipped: Vec<(String, String)>,
}

/// 汇总暂存、未暂存和新增，同一路径只判断一次。界面和备份共用这一份规则。
fn plan(repo: &Path) -> Res<Plan> {
    let mut p = Plan::default();
    let mut read = vec![];
    let mut media = vec![];
    let mut total = 0;
    for (f, k) in change_paths(repo)? {
        if let Some(reason) = path_issue(&f) {
            p.skipped.push((f, reason.into()));
            continue;
        }
        if trial() {
            if let Err(reason) = crate::managed::eligible(repo, &f) {
                p.skipped.push((f, reason));
                continue;
            }
        }
        let m = match repo.join(&f).symlink_metadata() {
            Ok(m) => Some(m),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && k.contains('D') => None,
            Err(_) => {
                p.skipped.push((f, "无法检查文件，请检查路径和权限".into()));
                continue;
            }
        };
        let size = m.as_ref().map_or(0, |m| m.len());
        let reason = if f.ends_with('/') || m.as_ref().is_some_and(|m| !m.is_file()) {
            "单独的项目或非普通文件"
        } else if sensitive(&f) { "文件名可能涉及密钥" }
        else if size > BIG_ONE { "单个文件超过 20 MB" }
        else if k.starts_with('D') && m.is_some() { "已从暂存区移除，磁盘仍有同名文件" }
        else { "" };
        if !reason.is_empty() {
            p.skipped.push((f, reason.to_string()));
        } else if m.is_none() {
            if !k.starts_with('A') { p.files.insert(f, String::new()); }
        } else if (k.starts_with('A') || k == "??") && kind_of(&f) != "text" {
            total += size;
            media.push(f);
        } else {
            read.push(f);
        }
    }
    if total <= NEW_MEDIA { read.extend(media); }
    else { p.skipped.extend(media.into_iter().map(|f| (f, "新增素材合计超过 200 MB".into()))); }
    // 先按大小、类型及敏感文件规则筛选，再核对剩余内容。备份清单与备份点共用结果。
    let names: Vec<_> = read.iter().map(String::as_str).collect();
    let ids = hash_files(repo, &names)?;
    for (file, id) in read.into_iter().zip(ids) {
        match id {
            Ok(id) => { p.files.insert(file, id); }
            Err(reason) => p.skipped.push((file, reason)),
        }
    }
    Ok(p)
}

/// 内容相同就不重复备份。保留修改时间的导出也能识别。
pub fn print(repo: &Path) -> Res<Option<u64>> {
    let p = plan(repo)?;
    if p.files.is_empty() { return Ok(None); }
    let mut h = DefaultHasher::new();
    checked_tips(repo)?.head_sha.hash(&mut h);
    p.files.hash(&mut h);
    Ok(Some(h.finish()))
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("lock"));
    }
}

/// 给现在的样子留一个备份点。返回装着现在这些内容的存档（没有变化时就是已有的那个），和是不是新留的。
/// need 是一定要留住的文件，不管它多大、有没有被忽略
pub fn snapshot(repo: &Path, why: &str, need: Option<&str>) -> Res<(String, bool)> {
    let (id, created, _) = snapshot_report(repo, why, need)?;
    Ok((id, created))
}

pub fn snapshot_report(repo: &Path, why: &str, need: Option<&str>) -> Res<(String, bool, usize)> {
    if busy(repo) {
        return Err("这个项目有一次合并或变基做到一半，先让 AI 处理完再来。".into());
    }
    let initial = checked_tips(repo)?;
    let head = initial.head_sha;
    let mut p = plan(repo)?;
    if let Some(f) = need {
        if let Some(reason) = path_issue(f) { return Err(format!("“{f}”{reason}")); }
        if sensitive(f) { return Err("这个文件可能包含密钥，无法自动留存。请先自行备份再取回。".into()); }
        p.skipped.retain(|(path, _)| path != f);
        p.files.remove(f);
        if trial() {
            crate::managed::eligible(repo, f)?;
            let id = hash_files(repo, &[f])?.pop().ok_or("未能核对文件内容。")??;
            p.files.insert(f.to_owned(), id);
        }
    }
    let list: Vec<_> = p.files.keys().map(String::as_str).collect();
    let left = p.skipped.len();
    if list.is_empty() && need.is_none() { return Ok((head, false, left)); }
    let dir = git_dir(repo);
    let index = Temp(dir.join(format!("canvas-index-{}-{}", std::process::id(), now())));
    let env: [(&str, &OsStr); 5] = [
        ("GIT_INDEX_FILE", index.0.as_os_str()),
        ("GIT_AUTHOR_NAME", OsStr::new("版本画布")),
        ("GIT_AUTHOR_EMAIL", OsStr::new("canvas@localhost")),
        ("GIT_COMMITTER_NAME", OsStr::new("版本画布")),
        ("GIT_COMMITTER_EMAIL", OsStr::new("canvas@localhost")),
    ];
    let git = |args: &[&str], input: Option<Vec<u8>>| -> Res<String> {
        let o = run_with(repo, args, input, &env)?;
        if o.code == 0 { Ok(String::from_utf8_lossy(&o.out).trim().to_string()) } else { Err(friendly(&o.err)) }
    };
    // 从正式存档开始，未选入的暂存内容不会混入快照。
    git(&["read-tree", if head.is_empty() { "--empty" } else { &head }], None)?;
    if trial() {
        crate::managed::check_message(why)?;
        crate::managed::stage_checked(repo, &index.0, p.files.iter().map(|(p,id)| (p.as_str(), id.as_str())))?;
    } else {
        if !list.is_empty() {
            git(&["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"], Some(list.join("\0").into_bytes()))?;
        }
        if let Some(f) = need {
            git(&["add", "-A", "-f", "--", f], None)?;
        }
    }
    let tree = git(&["write-tree"], None)?;
    if checked_tips(repo)?.head_sha != head { return Err("存档位置变了，稍后再备份。".into()); }
    let delta = run_with(repo, &["diff","--cached","--name-only","--no-renames","-z"], None, &env)?;
    if delta.code != 0 { return Err(friendly(&delta.err)); }
    if delta.out.is_empty() { return Ok((head, false, left)); }
    if split0(&delta.out).iter().any(|f| Some(f.as_str()) != need && (!p.files.contains_key(f) || mtime(&repo.join(f)).0 > BIG_ONE)) {
        return Err("备份时文件又发生变化，稍后再试。".into());
    }
    let old = initial.points;
    if let Some((_, last)) = old.last() {
        if line(repo, &["log", "-1", "--format=%T %P", last]) == format!("{tree} {head}").trim() {
            return Ok((last.clone(), false, left));
        }
    }
    let msg = if left > 0 { format!("{why}\n\n有 {left} 个太大或不适合存的文件没包括在内。") } else { why.to_string() };
    let mut args = vec!["commit-tree", &tree, "-m", &msg];
    if !head.is_empty() {
        args.extend(["-p", &head]);
    }
    let id = git(&args, None)?;
    let mut at = now();
    if let Some(last) = old.last().and_then(|p| p.0.strip_prefix(POINTS)).and_then(|n| n.parse::<u64>().ok()) {
        at = at.max(last + 1); // 保证新的总排在后面
    }
    must(repo, &["update-ref", &format!("{POINTS}{at}"), &id, ""], None)?;
    if !trial() { thin(repo, &old); }
    Ok((id, true, left))
}

/// 备份点太多时，早些天的每天只留最后一个
fn thin(repo: &Path, old: &[(String, String)]) {
    let day = |n: &str| n.strip_prefix(POINTS).and_then(|n| n.parse::<u64>().ok()).map(|t| (t + 8 * 3_600_000) / 86_400_000);
    let mut seen = HashSet::new();
    let drop: Vec<String> = old.iter().rev().enumerate()
        .filter(|(i, (n, _))| !seen.insert(day(n)) && *i >= KEEP)
        .map(|(_, (n, id))| format!("delete {n} {id}\n")).collect();
    if !drop.is_empty() {
        let _ = run(repo, &["update-ref", "--stdin"], Some(drop.concat().into_bytes()));
    }
}

/// 把一个文件换成 rev 那一版的内容，别的都不动。现在的样子先留备份点，确认留住了才动手
pub fn take(repo: &Path, file: &str, rev: &str, before: bool) -> Res<String> {
    inside(file)?;
    if busy(repo) {
        return Err("这个项目有一次合并或变基做到一半，先让 AI 处理完再来。".into());
    }
    let rev = format!("{}{}", sha(repo, rev)?, if before { "^" } else { "" });
    let row = text(repo, &["ls-tree", "-z", &rev, "--", file]).unwrap_or_default();
    let mut cols = row.split(['\t', ' ']);
    let (mode, _, want) = (cols.next().unwrap_or(""), cols.next(), cols.next().unwrap_or("").to_string());
    if !mode.starts_with("100") || want.is_empty() {
        return Err("那一版里没有这个文件，没法拿回来。".into());
    }
    let name = file.rsplit('/').next().unwrap_or(file);
    let path = repo.join(file);
    // 路上有指向别处的快捷文件夹，或者套着别的项目，就不动
    let mut dir = repo.to_path_buf();
    for part in Path::new(file).parent().into_iter().flat_map(|p| p.components()) {
        dir.push(part);
        match std::fs::symlink_metadata(&dir) {
            Err(_) => break,
            Ok(m) if m.is_dir() && !m.file_type().is_symlink() && !dir.join(".git").exists() => {}
            Ok(_) => return Err(format!("“{}”现在不是普通文件夹了，没有动手。", part.as_os_str().to_string_lossy())),
        }
    }
    let recovery = match std::fs::symlink_metadata(&path) {
        Ok(m) if !m.is_file() => return Err(format!("“{name}”现在是个文件夹，没有动手。")),
        Ok(_) => {
            let id = || line(repo, &["hash-object", &format!("--path={file}"), "--", file]);
            let current = id();
            if current.is_empty() { return Err("无法核对当前文件，已停止。".into()); }
            if current == want {
                return Err(format!("“{name}”现在就是这一版的内容，不用拿。"));
            }
            let (kept, _) = snapshot(repo, &format!("拿回「{name}」之前"), Some(file))?;
            let saved = line(repo, &["rev-parse", "--verify", "-q", &format!("{kept}:{file}")]);
            if saved.is_empty() || saved != id() {
                return Err(format!("“{name}”正在被改动，没能先留好备份，所以没有动手。等它停下再试。"));
            }
            if kept == checked_tips(repo)?.head_sha {
                "之前的内容仍在当前存档里。"
            } else {
                "之前的内容可以从备份点取回。"
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "原位置没有文件，未创建备份点。",
        Err(e) => return Err(format!("无法检查“{name}”，没有动手。（{e}）")),
    };
    must(repo, &["restore", &format!("--source={rev}"), "--worktree", "--", file], None)?;
    Ok(format!("“{name}”已经拿回来了，还没存档。{recovery}"))
}

/* ---------- 抄到另一块硬盘 ---------- */

const NOTE: &str = "用版本画布的“从硬盘备份还原”选择一个 .git 项目，再选存放位置。程序会新建文件夹，恢复分支、小旗和画布备份点。\r\n\
普通 git clone 不会取回画布备份点。已经克隆的项目可在新克隆目录中运行 git fetch origin \"refs/canvas/*:refs/canvas/*\"，然后在画布的备份页查看。\r\n\
未进入正式存档或备份点的文件无法从这里恢复。\r\n";

/// 这个项目在备份位置里叫什么。同名的项目靠后面的编号区分
fn place(repo: &Path, dir: &Path) -> PathBuf {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in repo.to_string_lossy().to_lowercase().bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    let name = repo.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    dir.join("版本画布备份").join(format!("{name}-{:08x}.git", h as u32))
}

type Refs = BTreeMap<String, String>;

/// 使用原始标签对象 ID，保留带说明的小旗。游离提交单独保存。
fn raw_refs(repo: &Path) -> Res<Refs> {
    let o = must(repo, &["for-each-ref","--format=%(refname) %(objectname)","refs/heads","refs/tags","refs/canvas"], None)?;
    let mut refs = Refs::new();
    for row in std::str::from_utf8(&o.out).map_err(|_| "分支名无法解码，未复制。")?.lines() {
        let (k,v) = row.split_once(' ').ok_or("无法核对备份清单")?;
        refs.insert(k.into(),v.into());
    }
    Ok(refs)
}

pub(crate) fn source_refs(repo: &Path) -> Res<Refs> {
    let mut refs = raw_refs(repo)?;
    let t = checked_tips(repo)?;
    if t.head.is_empty() && !t.head_sha.is_empty() {
        refs.insert("refs/canvas/head".into(), t.head_sha);
    }
    Ok(refs)
}

fn default_ref(refs: &Refs) -> Option<&str> {
    ["refs/heads/main", "refs/heads/master"].into_iter()
        .find(|n| refs.contains_key(*n))
        .or_else(|| refs.keys().find(|n| n.starts_with("refs/heads/")).map(String::as_str))
}

/// 只向本地目的库取对象。用带旧值核对的事务写引用，不剪掉历史分支。
fn copy_refs(from: &Path, to: &Path, refs: &Refs) -> Res<()> {
    let prev = raw_refs(to)?;
    let mut ids = HashSet::new();
    let mut updates = String::new();
    for (name,id) in refs {
        match prev.get(name) {
            Some(old) if old == id => continue,
            Some(old) => updates += &format!("update {name} {id} {old}\n"),
            None => updates += &format!("create {name} {id}\n"),
        }
        ids.insert(id.as_str());
    }
    if !ids.is_empty() {
        let request = ids.into_iter().collect::<Vec<_>>().join("\n") + "\n";
        let src = from.to_str().ok_or("无法读取来源路径")?;
        must(to, &["-c","protocol.allow=never","-c","protocol.file.allow=always",
            "fetch","-q","--no-tags","--no-write-fetch-head","--no-auto-maintenance",
            "--no-recurse-submodules","--stdin","--",src],Some(request.into_bytes()))?;
        must(to, &["update-ref","--stdin"],Some(updates.into_bytes()))?;
    }
    let there = raw_refs(to)?;
    if refs.iter().any(|(n,id)| there.get(n) != Some(id)) {
        return Err("复制后核对分支、小旗或备份点失败，稍后会重试。".into());
    }
    Ok(())
}

fn object_format(repo: &Path) -> Res<String> {
    match line(repo, &["rev-parse","--show-object-format"]).as_str() {
        "sha1" => Ok("--object-format=sha1".into()),
        "sha256" => Ok("--object-format=sha256".into()),
        _ => Err("无法确认存档格式。".into()),
    }
}

pub fn mirror(repo: &Path, dir: &Path) -> Res<()> {
    if !dir.is_dir() { return Err("备份位置现在打不开，可能硬盘没插上。".into()); }
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let refs = source_refs(repo)?;
    if refs.is_empty() { return Ok(()); }
    let to = place(repo, dir);
    if !to.join("HEAD").exists() {
        std::fs::create_dir_all(&to).map_err(|e| format!("备份位置写不进东西。（{e}）"))?;
        must(&to, &["init","-q","--bare","-b","main",&object_format(repo)?],None)?;
        std::fs::write(to.join("来自哪里.txt"), format!("\u{feff}{}\r\n",repo.display())).map_err(|e| e.to_string())?;
    }
    if line(&to,&["rev-parse","--is-bare-repository"]) != "true" {
        return Err("备份位置不是可用的 Git 裸库，请检查硬盘和目录权限。".into());
    }
    let note = dir.join("版本画布备份").join("如何完整还原.txt");
    if !note.exists() { std::fs::write(note, format!("\u{feff}{NOTE}")).map_err(|e| e.to_string())?; }
    for (k,v) in [("gc.auto","0"),("receive.autogc","false"),("core.logAllRefUpdates","always"),
                  ("gc.reflogExpire","never"),("gc.reflogExpireUnreachable","never"),("core.longpaths","true")] {
        must(&to,&["config",k,v],None)?;
    }
    copy_refs(repo,&to,&refs)?;
    if let Some(name)=default_ref(&refs) {
        must(&to,&["symbolic-ref","HEAD",name],None)?;
        if line(&to,&["symbolic-ref","HEAD"])!=name { return Err("备份默认分支核对失败。".into()); }
    }
    Ok(())
}

/// 恢复时不依赖 clone 的默认 refspec。只在一个独占新建的文件夹里写入。
pub fn recover(source: &Path, parent: &Path) -> Res<PathBuf> {
    if !source.is_absolute() || !source.join("HEAD").is_file()
        || line(source,&["rev-parse","--is-bare-repository"]) != "true" {
        return Err("请选择“版本画布备份”里以 .git 结尾的项目文件夹。".into());
    }
    let (parent,already) = crate::folder::check(parent.to_str().ok_or("无法读取目标位置")?)?;
    if already || parent.ancestors().any(|a| a.join("HEAD").is_file() && a.join("objects").is_dir()) {
        return Err("请把恢复目录选在项目和备份库以外。".into());
    }
    let mut refs = raw_refs(source)?;
    if refs.is_empty() { return Err("这个备份里还没有任何存档或备份点。".into()); }
    if let Some(id) = refs.get("refs/canvas/head").cloned() {
        let mut name = format!("refs/heads/还原-游离存档-{}", &id[..10]);
        while refs.contains_key(&name) { name.push('-'); }
        refs.insert(name,id);
    }
    let head = default_ref(&refs).unwrap_or("refs/heads/main");
    let name = source.file_stem().and_then(|n| n.to_str()).ok_or("备份目录名无法读取。")?;
    let dest = parent.join(format!("{name}-还原"));
    std::fs::create_dir(&dest).map_err(|e| format!("无法新建“{}”。已有同名文件夹时请换一个位置。（{e}）",dest.display()))?;
    let restore = || -> Res<()> {
        must(&dest,&["init","-q","-b",&head["refs/heads/".len()..],&object_format(source)?],None)?;
        must(&dest,&["config","core.autocrlf","false"],None)?;
        must(&dest,&["config","core.longpaths","true"],None)?;
        copy_refs(source, &dest, &refs)?;
        if refs.contains_key(head) {
            let empty = must(&dest,&["mktree"],Some(vec![]))?;
            must(&dest,&["read-tree","-m","-u",String::from_utf8_lossy(&empty.out).trim(),"HEAD"],None)?;
            need_clean(&dest)?;
        }
        must(&dest,&["fsck","--connectivity-only","--no-dangling"],None)?;
        Ok(())
    };
    restore().map_err(|e| format!("还原没有完成，已保留“{}”供检查。\n{e}",dest.display()))?;
    Ok(dest)
}

/// 存档一共占多少地方
pub fn weight(repo: &Path) -> u64 {
    line(repo, &["count-objects", "-v"]).lines()
        .filter_map(|l| l.strip_prefix("size: ").or(l.strip_prefix("size-pack: ")))
        .filter_map(|n| n.parse::<u64>().ok()).sum::<u64>() * 1024
}

/// 两个位置是不是在同一块硬盘上（D 盘和 E 盘可能是同一块）。查不出来就是 None
pub fn same_disk(a: &Path, b: &Path) -> Option<bool> {
    let letter = |p: &Path| p.to_string_lossy().chars().next().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_uppercase());
    let (a, b) = (letter(a)?, letter(b)?);
    if a == b {
        return Some(true);
    }
    // 问一次要半秒多，同一对盘 10 分钟内不再问
    static KNOWN: std::sync::Mutex<Vec<(char, char, u64, bool)>> = std::sync::Mutex::new(vec![]);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    known.retain(|k| now().saturating_sub(k.2) < 600_000);
    if let Some(k) = known.iter().find(|k| (k.0, k.1) == (a, b)) {
        return Some(k.3);
    }
    let mut c = std::process::Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", &format!("(Get-Partition -DriveLetter {a}).DiskNumber;(Get-Partition -DriveLetter {b}).DiskNumber")]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let o = String::from_utf8_lossy(&c.output().ok()?.stdout).into_owned();
    let n: Vec<&str> = o.split_whitespace().collect();
    if n.len() != 2 {
        return None;
    }
    known.push((a, b, now(), n[0] == n[1]));
    Some(n[0] == n[1])
}

/* ---------- 哪些没被保护 ---------- */

#[derive(Serialize, Default)]
pub struct Bare {
    /// 类别名、几个、多大
    pub kinds: Vec<(&'static str, usize, u64)>,
    /// 最大的一些：位置、大小
    pub files: Vec<(String, u64)>,
    /// 里面单独的项目，各存各的
    pub nested: Vec<String>,
    /// 能存但还没存的
    pub unsaved: usize,
    /// 未被忽略，但这次无法收入自动备份点的文件及原因
    pub skipped: Vec<(String, String)>,
}

pub fn bare(repo: &Path) -> Res<Bare> {
    let skip: Vec<String> = TOOLS.iter().map(|t| format!("--exclude={t}/")).collect();
    let mut args = vec!["ls-files", "-o", "-z"];
    let all = split0(&must(repo, &args, None)?.out);
    args.extend(["-i"]);
    args.extend(skip.iter().map(String::as_str));
    let tools: HashSet<String> = split0(&must(repo, &args, None)?.out).into_iter().collect();
    let can: HashSet<String> = untracked(repo)?.into_iter().collect();
    let mut b = Bare { skipped: plan(repo)?.skipped, unsaved: can.iter().filter(|f| !f.ends_with('/')).count(), ..Default::default() };
    let mut sum = vec![(0usize, 0u64); KINDS.len()];
    for f in all {
        if f.ends_with('/') {
            b.nested.push(f.trim_end_matches('/').to_string());
        } else if !can.contains(&f) && !tools.contains(&f) {
            let n = mtime(&repo.join(&f)).0;
            let k = kind_of(&f);
            if let Some(i) = KINDS.iter().position(|x| x.0 == k) {
                sum[i].0 += 1;
                sum[i].1 += n;
            }
            b.files.push((f, n));
        }
    }
    b.kinds = KINDS.iter().zip(sum).filter(|(_, s)| s.0 > 0).map(|(k, s)| (k.1, s.0, s.1)).collect();
    b.kinds.sort_by_key(|k| std::cmp::Reverse(k.2));
    b.files.sort_by_key(|f| std::cmp::Reverse(f.1));
    b.files.truncate(200);
    Ok(b)
}

/// 两分钟内有没有别人在改这个项目。since 是本软件上次动它的时间，那之前的不算。返回文件和几秒前
pub fn fresh(repo: &Path, since: u64) -> Res<Option<(String, u64)>> {
    if git_dir(repo).join("index.lock").exists() {
        return Ok(Some(("Git 存档记录".into(), 0)));
    }
    let t = now();
    let from = since.max(t.saturating_sub(120_000));
    let mut all = split0(&must(repo, &["ls-files", "-z"], None)?.out);
    all.extend(untracked(repo)?);
    Ok(all.into_iter().filter(|f| !f.ends_with('/')).map(|f| (mtime(&repo.join(&f)).1, f)).filter(|(m, _)| *m > from).max()
        .map(|(m, f)| (f, t.saturating_sub(m) / 1000)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::tests::Dir;
    use std::fs;

    fn at(t: &Dir, rev: &str, f: &str) -> Option<String> { text(&t.0, &["show", &format!("{rev}:{f}")]) }

    #[test]
    fn 备份跳过保留名并报告_强制保护不能绕过() {
        let t = Dir::new();
        let root = fs::canonicalize(&t.0).unwrap();
        fs::write(root.join("AUX.txt"), b"keep").unwrap();
        t.w("草稿.md", "draft");
        let skipped = bare(&t.0).unwrap().skipped;
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].0, "AUX.txt");
        assert!(skipped[0].1.contains("保留"));
        assert!(print(&t.0).unwrap().is_some());
        let (id, new, count) = snapshot_report(&t.0, "test", None).unwrap();
        assert!(new && count == 1);
        assert_eq!(at(&t, &id, "草稿.md").as_deref(), Some("draft"));
        assert!(at(&t, &id, "AUX.txt").is_none());
        assert!(snapshot_report(&t.0, "必须保护", Some("AUX.txt")).is_err());
        assert_eq!(fs::read(root.join("AUX.txt")).unwrap(), b"keep");
    }

    #[test]
    fn 备份遇到独占文件要报告且保留其他草稿() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = Dir::new();
        t.w("locked.txt", "busy"); t.w("doc.md", "draft");
        let lock = fs::OpenOptions::new().read(true).share_mode(0).open(t.0.join("locked.txt")).unwrap();
        assert!(print(&t.0).unwrap().is_some());
        let (id, new, n) = snapshot_report(&t.0, "test", None).unwrap();
        assert!(new && n == 1);
        assert_eq!(at(&t, &id, "doc.md").as_deref(), Some("draft"));
        assert!(at(&t, &id, "locked.txt").is_none());
        assert_eq!(bare(&t.0).unwrap().skipped[0].0, "locked.txt");
        assert!(snapshot_report(&t.0, "必须保护", Some("locked.txt")).is_err());
        drop(lock);
        let (id, new, n) = snapshot_report(&t.0, "test", None).unwrap();
        assert!(new && n == 0);
        assert_eq!(at(&t, &id, "locked.txt").as_deref(), Some("busy"));
    }

    #[test]
    fn 备份不能把暂存删除后的同名文件当作普通新增() {
        let t = Dir::new();
        t.w("a.md", "original"); t.save("初稿");
        must(&t.0, &["rm", "--cached", "--", "a.md"], None).unwrap();
        t.w("a.md", "replacement"); t.w("b.md", "draft");
        let (id, new, n) = snapshot_report(&t.0, "test", None).unwrap();
        assert!(new && n == 1, "unexpected count={n}");
        assert_eq!(at(&t, &id, "a.md").as_deref(), Some("original"));
        assert_eq!(at(&t, &id, "b.md").as_deref(), Some("draft"));
        assert_eq!(bare(&t.0).unwrap().skipped[0].0, "a.md");
        assert_eq!(t.r("a.md").unwrap(), "replacement");
        assert!(at(&t, "", "a.md").is_none());
    }

    #[test]
    fn 备份点_不碰原来的东西() {
        let t = Dir::new();
        t.w("a.md", "1"); t.w("删.md", "x"); let c1 = t.save("一");
        assert_eq!(snapshot(&t.0, "自动备份", None).unwrap(), (c1.clone(), false)); // 没改动就不留
        t.w("a.md", "2"); fs::remove_file(t.0.join("删.md")).unwrap(); t.w("新 文/b.md", "b"); t.w(".env", "KEY=1"); t.w("暂存.md", "s");
        must(&t.0, &["add", "暂存.md"], None).unwrap();
        fs::File::create(t.0.join("大.bin")).unwrap().set_len(BIG_ONE + 1).unwrap();
        let state = || (text(&t.0, &["status", "--porcelain"]), fs::read(t.0.join(".git/index")).unwrap(), t.refs(), t.r("a.md"));
        let before = state();
        let (id, new) = snapshot(&t.0, "自动备份", None).unwrap();
        assert!(new && state() == before);
        assert_eq!((at(&t, &id, "a.md").unwrap().as_str(), at(&t, &id, "新 文/b.md").unwrap().as_str(), at(&t, &id, "暂存.md").unwrap().as_str()), ("2", "b", "s"));
        assert!(at(&t, &id, "删.md").is_none() && at(&t, &id, ".env").is_none() && at(&t, &id, "大.bin").is_none());
        assert_eq!(snapshot(&t.0, "自动备份", None).unwrap(), (id.clone(), false)); // 和上一个一样就不重复留
        let r = read_repo(&t.0);
        assert_eq!((r.commits.len(), r.points.len(), r.points[0].p[0].clone(), r.points[0].n), (1, 1, c1, 4));
        assert!(r.points[0].b.contains("2 个"));
        assert!(!fs::read_dir(t.0.join(".git")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("canvas-index")));
        t.w("a.md", "3");
        let s = signature(&t.0);
        snapshot(&t.0, "自动备份", None).unwrap();
        assert_ne!(s, signature(&t.0)); // 界面会知道多了备份点
        assert_eq!(read_repo(&t.0).points[0].h, tips(&t.0).points[1].1); // 新的在前
    }

    #[test]
    fn 备份点_一次都没存过也能留() {
        let t = Dir::new();
        t.w("a.md", "1");
        let (id, new) = snapshot(&t.0, "自动备份", None).unwrap();
        assert!(new && at(&t, &id, "a.md").unwrap() == "1" && read_repo(&t.0).points.len() == 1);
        assert!(line(&t.0, &["rev-parse", "--verify", "-q", "HEAD"]).is_empty());
    }

    #[test]
    fn 备份点_早的每天留一个() {
        let t = Dir::new();
        t.w("a.md", "1"); let c = t.save("一");
        let day = 86_400_000;
        let base = now() - 10 * day;
        let mut cmd = String::new();
        for i in 0..5 { cmd += &format!("create {POINTS}{} {c}\n", (base / day) * day + i * 1000); } // 十天前那天 5 个
        for i in 0..70 { cmd += &format!("create {POINTS}{} {c}\n", now() - 70_000 + i); }
        must(&t.0, &["update-ref", "--stdin"], Some(cmd.into_bytes())).unwrap();
        t.w("a.md", "2");
        snapshot(&t.0, "x", None).unwrap();
        let p = tips(&t.0).points;
        assert_eq!(p.len(), 1 + KEEP + 1);
        assert_eq!(p[0].0, format!("{POINTS}{}", (base / day) * day + 4000)); // 那天留下的是最后一个
    }

    #[test]
    fn 拿回一个文件() {
        let t = Dir::new();
        t.w("稿 [1]/a.md", "旧稿"); t.w("b.md", "1"); let c1 = t.save("一");
        t.w("稿 [1]/a.md", "新稿"); t.w("b.md", "2"); let c2 = t.save("二");
        t.w("稿 [1]/a.md", "没存的稿"); t.w("b.md", "没存");
        take(&t.0, "稿 [1]/a.md", &c1, false).unwrap();
        assert_eq!((t.r("稿 [1]/a.md").unwrap().as_str(), t.r("b.md").unwrap().as_str()), ("旧稿", "没存"));
        let p = read_repo(&t.0);
        assert_eq!((p.points.len(), p.commits.len(), at(&t, &p.points[0].h, "稿 [1]/a.md").unwrap().as_str()), (1, 2, "没存的稿"));
        take(&t.0, "稿 [1]/a.md", &p.points[0].h, false).unwrap(); // 从备份点再拿回来
        assert_eq!(t.r("稿 [1]/a.md").unwrap(), "没存的稿");
        assert!(take(&t.0, "稿 [1]/a.md", &p.points[0].h, false).unwrap_err().contains("不用拿"));
        // 删掉的文件，连文件夹一起拿回来
        fs::remove_dir_all(t.0.join("稿 [1]")).unwrap(); let c3 = t.save("删了");
        take(&t.0, "稿 [1]/a.md", &c3, true).unwrap();
        assert_eq!(t.r("稿 [1]/a.md").unwrap(), at(&t, &c2, "稿 [1]/a.md").unwrap());
        assert!(take(&t.0, "稿 [1]/a.md", &c3, false).unwrap_err().contains("没有这个文件"));
        // 被忽略的、很大的，也要先留住
        t.w("片.mp4", "旧片"); let c4 = t.save("片");
        must(&t.0, &["rm", "-q", "--cached", "片.mp4"], None).unwrap(); t.w(".gitignore", "*.mp4\n");
        fs::File::create(t.0.join("片.mp4")).unwrap().set_len(BIG_ONE + 5).unwrap();
        take(&t.0, "片.mp4", &c4, false).unwrap();
        assert_eq!(t.r("片.mp4").unwrap(), "旧片");
        let kept = read_repo(&t.0).points[0].h.clone();
        assert_eq!(line(&t.0, &["cat-file", "-s", &format!("{kept}:片.mp4")]), (BIG_ONE + 5).to_string());
        for bad in ["../x", "", "C:/x"] { assert!(take(&t.0, bad, &c1, false).is_err()); }
        fs::remove_file(t.0.join("b.md")).unwrap(); fs::create_dir(t.0.join("b.md")).unwrap();
        assert!(take(&t.0, "b.md", &c1, false).unwrap_err().contains("文件夹"));
    }

    #[test]
    fn 抄到别处_只加不删() {
        let (t, mut d) = (Dir::new(), Dir::plain());
        // 可选跨卷测试只在指定的空白测试根内新建本次专用子目录。
        if let Some(root) = std::env::var_os("CANVAS_TEST_MIRROR_ROOT") {
            let path=PathBuf::from(root).join(format!("canvas-test-{}-{}",std::process::id(),now()));
            fs::create_dir(&path).unwrap();
            d=Dir(path);
            println!("跨卷检查 {} -> {}", t.0.display(),d.0.display());
        }
        mirror(&t.0, &d.0).unwrap();
        assert!(!d.0.join("版本画布备份").exists());
        t.w("a.md", "1"); let c1 = t.save("一");
        create_branch(&t.0, "试 一", &c1, &t.refs()).unwrap();
        t.w("a.md", "支线"); let c2 = t.save("支线"); t.w("a.md", "没存"); snapshot(&t.0, "x", None).unwrap();
        mirror(&t.0, &d.0).unwrap();
        let to = place(&t.0, &d.0);
        assert_eq!((line(&to, &["rev-parse", "refs/heads/试-一"]), tips(&to).points.len()), (c2.clone(), 1));
        // 模拟只在旧备份里存在的线，源库继续向前存档，避免删除或改写任何历史。
        must(&to,&["update-ref","refs/heads/仅旧备份",&c2,""],None).unwrap();
        t.w("a.md", "支线"); switch(&t.0, "main", &t.refs()).unwrap();
        t.w("b.md","第二版"); t.save("第二版");
        must(&t.0,&["tag","-a","交付","-m","说明"],None).unwrap();
        mirror(&t.0, &d.0).unwrap();
        assert_eq!(line(&to, &["rev-parse", "refs/heads/试-一"]), c2);
        assert_eq!(line(&to,&["rev-parse","refs/heads/仅旧备份"]),c2);
        assert_eq!(line(&to,&["symbolic-ref","HEAD"]),"refs/heads/main");
        assert_eq!(line(&to, &["rev-parse", "main@{1}"]), c1);
        assert_eq!(line(&to, &["rev-parse", "main"]), line(&t.0, &["rev-parse", "main"]));
        let back = Dir::plain(); // 能还原成项目
        must(&back.0, &["clone", "-q", "--branch", "试-一", &to.to_string_lossy(), "还原"], None).unwrap();
        assert_eq!(back.r("还原/a.md").unwrap(), "支线");
        must(&back.0,&["clone","-q",&to.to_string_lossy(),"普通克隆"],None).unwrap();
        assert_eq!(back.r("普通克隆/b.md").unwrap(),"第二版");
        let restored = recover(&to,&back.0).unwrap();
        assert_eq!(raw_refs(&restored).unwrap(),raw_refs(&to).unwrap());
        assert_eq!(line(&restored,&["cat-file","-t","refs/tags/交付"]),"tag");
        assert_eq!(std::fs::read_to_string(restored.join("b.md")).unwrap(),"第二版");
        let pt = read_repo(&restored).points[0].h.clone();
        assert_eq!(line(&restored,&["show",&format!("{pt}:a.md")]),"没存");
        assert!(recover(&to,&back.0).is_err());
        assert_eq!(std::fs::read_to_string(restored.join("a.md")).unwrap(),"1");
        assert!(mirror(&t.0, &d.0.join("没有")).unwrap_err().contains("打不开"));
        // 用独立的历史模拟源库被替换。备份还能追溯原主线，源库原样保留。
        let other=Dir::new();other.w("other.md","alternate");let alt=other.save("另一个起点");
        let old=line(&to,&["rev-parse","main"]);
        copy_refs(&other.0,&to,&source_refs(&other.0).unwrap()).unwrap();
        assert_eq!(line(&to,&["rev-parse","main"]),alt);
        assert_eq!(line(&to,&["rev-parse","main@{1}"]),old);
        assert_eq!(line(&to,&["rev-parse","refs/heads/试-一"]),c2);
    }

    #[test]
    fn 没被保护的和正在改的() {
        let t = Dir::new();
        t.w(".gitignore", "*.mp4\n"); t.w("a.md", "1"); t.save("一");
        t.w("成片/x.mp4", "12345"); t.w("node_modules/a.js", "x"); t.w("新.md", "x"); t.w("套/b.md", "x");
        must(&t.0.join("套"), &["init", "-q"], None).unwrap();
        let b = bare(&t.0).unwrap();
        assert_eq!((b.kinds.as_slice(), b.files.as_slice()), (&[("视频", 1, 5)][..], &[("成片/x.mp4".to_string(), 5)][..]));
        assert_eq!(b.nested, ["套"]);
        assert!(fresh(&t.0, 0).unwrap().is_some() && fresh(&t.0, now() + 1000).unwrap().is_none());
        let p = print(&t.0).unwrap();
        assert!(p.is_some() && p == print(&t.0).unwrap());
        t.w("新.md", "xx");
        assert_ne!(p, print(&t.0).unwrap());
    }

    #[test]
    fn 暂存也不能绕开排除_只有超限文件要报告() {
        let t=Dir::new();t.w("doc.md","a");t.save("first");
        fs::File::create(t.0.join("big.bin")).unwrap().set_len(BIG_ONE+1).unwrap();
        let (_,new,n)=snapshot_report(&t.0,"manual",None).unwrap();
        assert!(!new && n==1 && tips(&t.0).points.is_empty());
        assert_eq!(bare(&t.0).unwrap().skipped[0].0,"big.bin");
        t.w(".env.example","DUMMY_TEST_DATA");must(&t.0,&["add","big.bin",".env.example"],None).unwrap();
        t.w("doc.md","changed");
        let (id,new,n)=snapshot_report(&t.0,"auto",None).unwrap();
        assert!(new && n==2);
        assert!(at(&t,&id,"big.bin").is_none() && at(&t,&id,".env.example").is_none());
        assert_eq!(at(&t,&id,"doc.md").unwrap(),"changed");
        assert_eq!(line(&t.0,&["show",":.env.example"]),"DUMMY_TEST_DATA");
        let (_,new,n)=snapshot_report(&t.0,"again",None).unwrap();
        assert!(!new && n==2);
    }

    #[test]
    fn 同大小同时间的改写要再次备份() {
        let t=Dir::new();t.w("doc.md","0");t.save("first");t.w("doc.md","11111");
        let file=t.0.join("doc.md");let when=file.metadata().unwrap().modified().unwrap();
        let a=print(&t.0).unwrap();snapshot(&t.0,"one",None).unwrap();
        t.w("doc.md","22222");
        fs::OpenOptions::new().write(true).open(file).unwrap().set_modified(when).unwrap();
        assert_ne!(print(&t.0).unwrap(),a);
        let (id,new)=snapshot(&t.0,"two",None).unwrap();
        assert!(new);assert_eq!(at(&t,&id,"doc.md").unwrap(),"22222");
    }

    #[test]
    fn 只有初稿或游离存档也能从硬盘找回() {
        let (t,d,back)=(Dir::new(),Dir::plain(),Dir::plain());
        t.w("a.md","草稿");let (p,_)=snapshot(&t.0,"备份",None).unwrap();
        mirror(&t.0,&d.0).unwrap();
        let to=place(&t.0,&d.0);
        let restored=recover(&to,&back.0).unwrap();
        assert_eq!(read_repo(&restored).points[0].h,p);
        assert!(line(&restored,&["rev-parse","--verify","-q","HEAD"]).is_empty());
        t.save("first");
        must(&t.0,&["switch","--detach","-q"],None).unwrap();
        let original=source_refs(&t.0).unwrap();
        t.w("a.md","detached");
        must(&t.0,&["commit","-qam","fixture"],None).unwrap();
        assert_ne!(source_refs(&t.0).unwrap(),original);
        let detached=line(&t.0,&["rev-parse","HEAD"]);
        mirror(&t.0,&d.0).unwrap();
        let elsewhere=Dir::plain();
        let restored=recover(&to,&elsewhere.0).unwrap();
        assert!(tips(&restored).branches.values().any(|id|id==&detached));
    }

    #[test]
    fn 原文件已存档时不误报新备份点() {
        let t=Dir::new();
        t.w("draft.txt","old");let old=t.save("old");
        t.w("draft.txt","new");t.save("latest");
        let msg=take(&t.0,"draft.txt",&old,false).unwrap();
        assert!(tips(&t.0).points.is_empty() && msg.contains("当前存档"));
        assert_eq!(t.r("draft.txt").unwrap(),"old");
    }
}
