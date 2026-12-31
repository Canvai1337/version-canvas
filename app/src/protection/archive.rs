//! 仅处理自建的星屿便签。发现库中未知仓库绝不执行 Git。
use super::*;
use rusqlite::{backup::Backup, OpenFlags};
const BUNDLE: &str = "存档/星屿便签.bundle";
const INDEX: &str = "存档/引用表.json";
const DBS: [&str; 2] = ["项目.sqlite3", "项目库.sqlite3"];

fn sql_image(p: &Path) -> R<Vec<u8>> {
    if !plain(p) || !p.is_file() || p.metadata()?.len() > 64 * M {
        return Err("档案数据库不可读或超过试用上限".into());
    }
    let db = Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut copy = Connection::open_in_memory()?;
    Backup::new(&db, &mut copy)?.run_to_completion(256, std::time::Duration::from_millis(1), None)?;
    let check: String = copy.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err("本地档案检查未通过".into());
    }
    let bytes = copy.serialize("main")?.to_vec();
    Ok(bytes)
}
fn refs(repo: &Path) -> R<BTreeMap<String, String>> {
    let o = gitops::must(
        repo,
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
    let mut result = BTreeMap::new();
    for line in std::str::from_utf8(&o.out)?.lines() {
        let (key, value) = line.split_once(' ').ok_or("无法识别存档引用")?;
        if !value.bytes().all(|b| b.is_ascii_hexdigit())
            || value.len() != 40
            || key.chars().any(char::is_whitespace)
        {
            return Err("引用内容异常".into());
        }
        result.insert(key.to_owned(), value.to_owned());
    }
    if !result.contains_key("refs/heads/main") {
        return Err("未找到练习仓主线".into());
    }
    Ok(result)
}
fn repo(home: &Path) -> R<PathBuf> {
    let root = home.join(trial::ZONE);
    let source = root.join(trial::SEED);
    trial::validate(&root, &source)?;
    Ok(source)
}
pub(super) fn check_refs(home: &Path, images: &Images) -> R<()> {
    if serde_json::to_vec(&refs(&repo(home)?)?)? != images[INDEX] {
        return Err("练习仓引用已变，请重新预览。".into());
    }
    Ok(())
}
pub(super) fn checkout_bytes(p: &Path, rev: &str) -> R<u64> {
    let out = gitops::must(p, &["ls-tree", "-r", "-z", "-l", rev], None)?;
    let mut total = 0;
    for row in gitops::split0(&out.out) {
        let (meta, file) = row.split_once('\t').ok_or("文件表无效")?;
        crate::managed::safe_name(file)?;
        let mut fields = meta.split_whitespace();
        if !matches!(fields.next(), Some("100644" | "100755")) || fields.next() != Some("blob") {
            return Err("不恢复链接或子模块".into());
        }
        total = amount(total, fields.nth(1).ok_or("缺少字节数")?.parse()?)?;
    }
    Ok(total)
}
pub(super) fn capture(home: &Path) -> R<(Images, Vec<V>, u64)> {
    let p = repo(home)?;
    let mut images = Images::new();
    let refs = refs(&p)?;
    // 不把意外从外部放进试验仓的凭据、额外仓库或超限源文件装入归档。
    let mut n = 0u64;
    let mut unique = std::collections::HashSet::new();
    let commits = gitops::must(&p, &["rev-list", "--all"], None)?;
    for c in std::str::from_utf8(&commits.out)?.lines() {
        for item in gitops::split0(&gitops::must(&p, &["ls-tree", "-r", "-z", "-l", c], None)?.out) {
            let (meta, file) = item.split_once('\t').ok_or("工程清单异常")?;
            let fields: Vec<_> = meta.split_whitespace().collect();
            if fields.len() != 4 || !matches!(fields[0], "100644" | "100755") || fields[1] != "blob" {
                return Err("仓内发现链接或子模块，暂不自动打包。".into());
            }
            crate::managed::safe_name(file)?;
            if !unique.insert(fields[2].to_string()) {
                continue;
            }
            n = amount(n, fields[3].parse()?)?;
            if n > 64 * M || unique.len() > 4096 {
                return Err("练习仓历史超过本次演练上限".into());
            }
            let blob = gitops::must(&p, &["cat-file", "blob", fields[2]], None)?;
            crate::managed::check_text(
                std::str::from_utf8(&blob.out).map_err(|_| "练习仓历史含未知二进制文件")?,
            )?;
        }
    }
    let mut args = vec!["bundle", "create", "-"];
    args.extend(refs.keys().map(String::as_str));
    let pack = gitops::must(&p, &args, None)?.out;
    images.insert(BUNDLE.into(), pack);
    images.insert(INDEX.into(), serde_json::to_vec(&refs)?);
    check_refs(home, &images)?;
    for name in DBS {
        images.insert(
            format!("档案/{name}"),
            sql_image(&home.join(crate::trial::DATA).join(name))?,
        );
    }
    let mut rows=images.iter().map(|(k,v)|json!({"path":k,"role":if k.ends_with("sqlite3"){"数据库"}else{"Git 历史"},"size":v.len(),"status":"ok","reason":"以预览时刻的已存记录为准","via":[],"required":true,"included":true})).collect::<Vec<_>>();
    for tree in trial::known(&home.join(trial::ZONE)) {
        if gitops::status_entries(&tree).map_or(true, |items| !items.is_empty()) {
            rows.push(json!({"path":format!("未存草稿 · {}",tree.file_name().unwrap_or_default().to_string_lossy()),"status":"unknown","role":"工作区","required":true,"included":false,"reason":"未存改动不包含在已提交的 Git 历史中。","via":[],"size":0}));
        }
    }
    let checkout = checkout_bytes(&p, "refs/heads/main")?;
    // 主线以每个实际路径累计。历史对象按非压缩上限及包大小预留空间。
    let extra = amount(checkout, amount(n, amount(images[BUNDLE].len() as u64, 4 * M)?)?)?;
    Ok((images, rows, extra))
}
pub(super) fn restore(out: &Path, reserve: u64) -> R<()> {
    for name in DBS {
        let p = out.join("档案").join(name);
        let db = Connection::open_with_flags(&p, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? != "ok" {
            return Err("恢复数据未通过校验".into());
        }
    }
    let target = out.join("星屿便签");
    fs::create_dir(&target)?;
    let expected: BTreeMap<String, String> = serde_json::from_slice(&fs::read(out.join(INDEX))?)?;
    let src = out.join(BUNDLE);
    let name = src.to_str().ok_or("恢复目录名无法识别")?;
    gitops::must(&target, &["init", "-b", "main", "--template="], None)?;
    gitops::must(&target, &["bundle", "verify", name], None)?;
    vault::budget(
        0,
        0,
        vault::free(&target)?,
        src.metadata()?.len(),
        0,
        u64::MAX,
        u64::MAX,
        reserve,
    )?;
    gitops::must(&target, &["bundle", "unbundle", name], None)?;
    let mut updates = String::new();
    for (reference, id) in &expected {
        if ![
            "refs/heads/",
            "refs/tags/",
            "refs/canvas/auto/",
            "refs/dot/backup/",
        ]
        .iter()
        .any(|a| reference.starts_with(a))
            || reference.chars().any(char::is_whitespace)
            || id.len() != 40
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("备份引用不符合预期".into());
        }
        gitops::must(&target, &["check-ref-format", reference], None)?;
        updates += &format!("create {reference} {id}\n");
    }
    gitops::must(&target, &["update-ref", "--stdin"], Some(updates.into_bytes()))?;
    if refs(&target)? != expected {
        return Err("恢复的分支、标签或备份点不匹配".into());
    }
    gitops::must(&target, &["fsck", "--full", "--strict"], None)?;
    vault::budget(
        0,
        0,
        vault::free(&target)?,
        checkout_bytes(&target, "HEAD")?,
        0,
        u64::MAX,
        u64::MAX,
        reserve,
    )?;
    gitops::must(&target, &["read-tree", "HEAD"], None)?;
    gitops::must(&target, &["checkout-index", "--all"], None)?;
    if !gitops::status_entries(&target)?.is_empty() {
        return Err("主线导出未通过核对".into());
    }
    Ok(())
}
