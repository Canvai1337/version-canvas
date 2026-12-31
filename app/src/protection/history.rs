//! 只在已确认的项目里备份本地分支、标签和备份引用。工作文件与历史仓分别还原。
use super::*;
use crate::{managed, places::workspaces};
use serde::{Deserialize, Serialize};

const PACK: &str = "版本记录/项目.bundle";
const META: &str = "版本记录/本地引用.json";
const CORRUPT: &str = "历史引用或 Git 对象不完整。";
const CHANGED: &str = "仓库身份、工作树或引用已变化，请重新预览。";
const LIMIT: &str = "历史超过单次 96 MiB 或 65536 个对象的保护上限。";
const SENSITIVE: &str = "历史中包含链接、敏感路径或需要人工核对的内容。";
#[derive(Serialize, Deserialize, PartialEq)]
struct Index {
    branch: String,
    refs: BTreeMap<String, String>,
    raw: u64,
    checkout: u64,
}

fn permitted(name: &str, hash: &str) -> bool {
    [
        "refs/heads/",
        "refs/tags/",
        "refs/canvas/auto/",
        "refs/dot/backup/",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
        && !name.chars().any(|c| c.is_whitespace() || c.is_control())
        && hash.len() == 40
        && hash.bytes().all(|b| b.is_ascii_hexdigit())
}
fn refs(path: &Path) -> R<BTreeMap<String, String>> {
    let rows = gitops::must(
        path,
        &[
            "for-each-ref",
            "--format=%(refname) %(objectname)",
            "refs/heads",
            "refs/tags",
            "refs/canvas/auto",
            "refs/dot/backup",
        ],
        None,
    )?;
    let mut map = BTreeMap::new();
    for row in std::str::from_utf8(&rows.out)?.lines() {
        let (name, hash) = row.split_once(' ').ok_or(CORRUPT)?;
        if !permitted(name, hash) {
            return Err(CORRUPT.into());
        }
        managed::check_message(name)?;
        map.insert(name.to_owned(), hash.to_owned());
    }
    Ok(map)
}
fn current(p: &Path) -> R<String> {
    let branch = gitops::line(p, &["symbolic-ref", "-q", "HEAD"]);
    if !branch.starts_with("refs/heads/") {
        return Err("先核对当前游离的提交。".into());
    }
    Ok(branch)
}
fn check_tree(mut bytes: &[u8]) -> R<()> {
    while !bytes.is_empty() {
        let end = bytes.iter().position(|c| *c == 0).ok_or(CORRUPT)?;
        let (mode, name) = std::str::from_utf8(&bytes[..end])?
            .split_once(' ')
            .ok_or(CORRUPT)?;
        if !matches!(mode, "100644" | "100755" | "40000")
            || name.contains('/')
            || managed::safe_name(name).is_err()
        {
            return Err(SENSITIVE.into());
        }
        bytes = bytes.get(end + 21..).ok_or(CORRUPT)?;
    }
    Ok(())
}
// 按对象去重、先核对类型与体积，再分批读内容。避免每次提交单独遍历整棵树。
fn inspect(path: &Path, selected: &BTreeMap<String, String>) -> R<u64> {
    let ids = selected
        .values()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let objects = gitops::must(
        path,
        &[
            "--no-replace-objects",
            "rev-list",
            "--objects",
            "--no-object-names",
            "--stdin",
        ],
        Some(ids.into_bytes()),
    )?;
    if objects.out.len() > 65536 * 41 {
        return Err(LIMIT.into());
    }
    let records = gitops::must(
        path,
        &["--no-replace-objects", "cat-file", "--batch-check"],
        Some(objects.out),
    )?;
    let mut entries = Vec::new();
    let mut total = 0;
    for line in std::str::from_utf8(&records.out)?.lines() {
        let mut parts = line.split_whitespace();
        let hash = parts.next().ok_or(CORRUPT)?;
        let kind = parts.next().ok_or(CORRUPT)?;
        let size = parts.next().ok_or(CORRUPT)?.parse::<usize>()?;
        if !matches!(kind, "blob" | "commit" | "tree" | "tag") || hash.len() != 40 {
            return Err(CORRUPT.into());
        }
        total = amount(total, size as u64)?;
        if total > 96 * M {
            return Err(LIMIT.into());
        }
        entries.push((line, hash, kind, size));
    }
    for batch in entries.chunks(256) {
        let input = batch.iter().map(|r| r.1).collect::<Vec<_>>().join("\n") + "\n";
        let out = gitops::must(
            path,
            &["--no-replace-objects", "cat-file", "--batch"],
            Some(input.into_bytes()),
        )?;
        let mut left = &out.out[..];
        for &(line, _, kind, n) in batch {
            let body = left
                .strip_prefix(line.as_bytes())
                .and_then(|b| b.strip_prefix(b"\n"))
                .ok_or(CORRUPT)?;
            let bytes = body.get(..n).ok_or(CORRUPT)?;
            if kind == "tree" {
                check_tree(bytes)?
            } else {
                vault::inspect(bytes, &mut vec![]).map_err(|_| SENSITIVE)?
            }
            left = body
                .get(n..)
                .and_then(|b| b.strip_prefix(b"\n"))
                .ok_or(CORRUPT)?;
        }
        if !left.is_empty() {
            return Err(CORRUPT.into());
        }
    }
    Ok(total)
}
fn build(path: &Path) -> R<(Index, Vec<u8>)> {
    if gitops::line(path, &["rev-parse", "--is-shallow-repository"]) != "false"
        || !gitops::line(
            path,
            &["for-each-ref", "--format=%(refname)", "refs/replace"],
        )
        .is_empty()
    {
        return Err(CORRUPT.into());
    }
    let initial = refs(path)?;
    let branch = current(path)?;
    let head = initial.get(&branch).ok_or("此工作树尚无提交。")?;
    let checkout = archive::checkout_bytes(path, head)?;
    let raw = inspect(path, &initial)?;
    let input = initial
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let bytes = gitops::must(
        path,
        &[
            "--no-replace-objects",
            "bundle",
            "create",
            "--version=2",
            "-",
            "--stdin",
        ],
        Some(input.into_bytes()),
    )?
    .out;
    let end = bytes.windows(2).position(|w| w == b"\n\n").ok_or(CORRUPT)?;
    let mut header = std::str::from_utf8(&bytes[..end])?.lines();
    if header.next() != Some("# v2 git bundle") {
        return Err(CORRUPT.into());
    }
    let mut packed = BTreeMap::new();
    for row in header {
        let (hash, name) = row.split_once(' ').ok_or(CORRUPT)?;
        packed.insert(name.to_string(), hash.to_string());
    }
    if packed != initial || refs(path)? != initial || current(path)? != branch {
        return Err(CHANGED.into());
    }
    Ok((
        Index {
            branch,
            refs: initial,
            raw,
            checkout,
        },
        bytes,
    ))
}
fn plan(
    repos: &[PathBuf],
    reuse: Option<&Images>,
    images: &mut Images,
    rows: &mut Vec<V>,
) -> R<u64> {
    let p = repos.first().ok_or(BAD)?;
    let owner = workspaces::grant(p)?;
    for tree in repos {
        workspaces::authorized(tree)?;
        if workspaces::grant(tree)? != owner || gitops::busy(tree) {
            return Err(CHANGED.into());
        }
    }
    let from = if let Some(saved) = reuse.filter(|s| s.contains_key(META)) {
        let index: Index = serde_json::from_slice(saved.get(META).ok_or(CORRUPT)?)?;
        if index.refs != refs(p)? || index.branch != current(p)? {
            return Err(CHANGED.into());
        }
        saved
    } else {
        let (index, pack) = build(p)?;
        images.insert(PACK.into(), pack);
        images.insert(META.into(), serde_json::to_vec(&index)?);
        &*images
    };
    let index: Index = serde_json::from_slice(&from[META])?;
    let cost = amount(
        index.checkout,
        amount(index.raw, amount(from[PACK].len() as u64, 4 * M)?)?,
    )?;
    for name in [PACK, META] {
        rows.push(json!({"path":name,"role":"Git 历史","size":from[name].len(),"status":"ok","included":true,"required":true,
            "reason":format!("核对 {} 条本地引用，分开恢复工作文件和已提交历史。",index.refs.len()),"via":[]}));
    }
    for tree in repos {
        if gitops::status_entries(tree).map_or(true, |items| !items.is_empty()) {
            rows.push(json!({"path":workspaces::label(tree),"role":"工作区","required":true,"included":false,"status":"unknown","size":0,"via":[],
                "reason":"仓库有未提交的改动。仅单独保护清单列出的工作文件，暂存状态和其他草稿不在 Git 历史中。"}))
        }
    }
    Ok(cost)
}
const BAD: &str = "尚未确认 Git 连接，未运行仓库指令。";
pub(super) fn add(
    lib: &Library,
    id: &str,
    reuse: Option<&Images>,
    images: &mut Images,
    rows: &mut Vec<V>,
) -> R<u64> {
    let paths = workspaces::paths(&lib.project_locations(id).unwrap_or_default());
    match plan(&paths, reuse, images, rows) {
        Ok(extra) => Ok(extra),
        Err(e) if reuse.is_some_and(|s| s.contains_key(META)) => Err(e),
        Err(e) => {
            images.clear();
            let text = e.to_string();
            let reason = match text.as_str() {
                BAD | LIMIT | SENSITIVE | CHANGED | CORRUPT => text,
                _ => "当前无法核实全部 Git 历史，未收录仓库对象。".to_string(),
            };
            rows.push(json!({"path":"Git 历史未导入","role":"版本历史","required":true,"included":false,"status":"unknown","size":0,"via":[],"reason":reason}));
            Ok(0)
        }
    }
}
pub(super) fn contains(b: &V) -> bool {
    included(b).any(|f| f["role"] == "Git 历史" && f["path"] == META)
}
pub(super) fn restore(dest: &Path, reserve: u64) -> R<()> {
    let _pin = vault::Tree::new(dest)?;
    let record: Index = serde_json::from_reader(vault::file(&dest.join(META))?)?;
    if !record.refs.contains_key(&record.branch) || !record.branch.starts_with("refs/heads/") {
        return Err(CORRUPT.into());
    }
    let bundle = dest.join(PACK);
    let _bundle = vault::file(&bundle)?;
    let file = bundle.to_str().ok_or(CORRUPT)?;
    let target = dest.join("Git 仓库");
    fs::create_dir(&target)?;
    let _workspace = vault::Tree::new(&target)?;
    gitops::must(
        &target,
        &["init", "--template=", "-b", &record.branch[11..]],
        None,
    )?;
    gitops::must(&target, &["bundle", "verify", file], None)?;
    vault::budget(
        0,
        0,
        vault::free(&target)?,
        amount(record.raw, record.checkout)?,
        0,
        u64::MAX,
        u64::MAX,
        reserve,
    )?;
    gitops::must(&target, &["bundle", "unbundle", file], None)?;
    let mut updates = String::new();
    for (name, hash) in &record.refs {
        if !permitted(name, hash) {
            return Err(CORRUPT.into());
        }
        updates += &format!("create {name} {hash}\n");
    }
    gitops::must(
        &target,
        &["update-ref", "--stdin"],
        Some(updates.into_bytes()),
    )?;
    gitops::must(&target, &["fsck", "--full", "--strict"], None)?;
    if refs(&target)? != record.refs
        || current(&target)? != record.branch
        || archive::checkout_bytes(&target, "HEAD")? != record.checkout
    {
        return Err(CORRUPT.into());
    }
    gitops::must(&target, &["read-tree", "HEAD"], None)?;
    gitops::must(&target, &["checkout-index", "--all"], None)?;
    if !gitops::status_entries(&target)?.is_empty() {
        return Err(CORRUPT.into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../.code/archive_tests.rs"]
mod tests;
