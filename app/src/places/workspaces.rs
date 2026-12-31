//! 发现 Git 标志不等同于有权运行 Git。连接前后重新核对物理位置与工作树双向指针。
use super::*;
use crate::{gitops, samples};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

const BAD: &str = "仓库已离线，或工作树、配置和目录身份有变化。请重新核对后连接。";
const UNSUPPORTED: &str = "仓库使用了外部配置、工作树重定向或自定义命令，暂时只能建立文件索引。";
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub struct Binding {
    relative: String,
    path: PathBuf,
    common: PathBuf,
    id: String,
    admin_id: String,
    common_id: String,
    config: String,
}
struct Preview {
    id: String,
    token: String,
    items: Vec<Binding>,
    issued: Instant,
}
static PREVIEW_GIT: Mutex<Option<Preview>> = Mutex::new(None);
pub static REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
pub fn group(p: &Path) -> Option<String> {
    lock(live())
        .bindings
        .iter()
        .find(|b| b.path == p)
        .map(|b| b.common_id.clone())
}

fn config_digest(common: &Path) -> Res<String> {
    let raw = bytes(&common.join("config"), 512 * 1024)?.ok_or(BAD)?;
    let text = decode(&raw)?;
    for line in text.lines() {
        let line = line.trim().to_ascii_lowercase();
        let key = line.split(['=', ' ', '\t']).next().unwrap_or_default();
        if [
            "[include",
            "[filter",
            "[diff ",
            "[merge ",
            "[alias",
            "[credential",
            "[gpg",
            "[url ",
        ]
        .iter()
        .any(|p| line.starts_with(p))
            || matches!(
                key,
                "worktree" | "worktreeconfig" | "alternaterefscommand" | "sshcommand" | "pager"
            )
            || line.ends_with('\\')
        {
            return Err(UNSUPPORTED.into());
        }
    }
    if common
        .join("objects/info/alternates")
        .symlink_metadata()
        .is_ok()
        || common.join("config.worktree").symlink_metadata().is_ok()
    {
        return Err(UNSUPPORTED.into());
    }
    Ok(ledger::hash(text))
}
fn check(root: &Path, relative: &str) -> Res<Binding> {
    let path = discovery::checked(root, relative, true)?;
    let root_pin = vault::Tree::new(&path)?;
    let git = path.join(".git");
    let is_dir = git.symlink_metadata().map_err(|_| BAD)?.is_dir();
    if !is_dir {
        vault::pin_data(&git)?;
    }
    let (common_name, admin) =
        discovery::git_marker(root, &path, relative, is_dir, None).ok_or(BAD)?;
    let primary = discovery::checked(root, common_name.strip_suffix("/.git").ok_or(BAD)?, true)?;
    let common = primary.join(".git");
    let admin_pin = vault::Tree::new(&admin)?;
    let common_pin = vault::Tree::new(&common)?;
    for item in ["HEAD", "index", "logs", "logs/HEAD", "config.worktree"] {
        let f = admin.join(item);
        if f.symlink_metadata().is_ok() {
            if item == "config.worktree" {
                return Err(UNSUPPORTED.into());
            }
            if item == "logs" {
                vault::Tree::new(&f)?;
            } else {
                vault::pin_data(&f)?;
            }
        }
    }
    for item in [
        "refs/heads",
        "refs/tags",
        "refs/canvas",
        "worktrees",
        "objects/info",
        "info",
        "logs/refs",
    ] {
        let dir = common.join(item);
        if dir.symlink_metadata().is_ok() {
            vault::Tree::new(&dir)?;
        }
    }
    Ok(Binding {
        relative: relative.to_owned(),
        path,
        config: config_digest(&common)?,
        common,
        id: root_pin.identity()?,
        admin_id: admin_pin.identity()?,
        common_id: common_pin.identity()?,
    })
}
fn root() -> PathBuf {
    package_home().join(samples::LIB)
}
pub fn label(p: &Path) -> String {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let mut path = p.to_string_lossy().to_lowercase();
    if let Some(row) = lock(live()).bindings.iter().find(|b| b.path == p) {
        path.push_str(&row.id);
        path.push_str(&row.common_id);
    }
    format!("{name} · {}", &ledger::hash(&path)[..12])
}
pub fn grant(p: &Path) -> Res<String> {
    let r = lock(live());
    let b = r.bindings.iter().find(|b| b.path == p).ok_or(BAD)?;
    r.grants
        .get(&b.common_id)
        .cloned()
        .ok_or_else(|| BAD.into())
}
pub fn authorized(p: &Path) -> Res<()> {
    let binding = lock(live())
        .bindings
        .iter()
        .find(|b| b.path == p)
        .cloned()
        .ok_or("请先在对应项目中连接 Git。")?;
    if grant(p).is_err() || binding != check(&root(), &binding.relative)? {
        return Err(BAD.into());
    }
    Ok(())
}
pub fn paths(locations: &[String]) -> Vec<PathBuf> {
    let guard = lock(live());
    let mut result: Vec<PathBuf> = locations
        .iter()
        .filter_map(|rel| {
            guard
                .bindings
                .iter()
                .find(|b| &b.relative == rel)
                .map(|b| b.path.clone())
        })
        .collect();
    let owners = guard
        .bindings
        .iter()
        .filter(|b| locations.contains(&b.relative))
        .map(|b| &b.common_id)
        .collect::<BTreeSet<_>>();
    result.extend(
        guard
            .bindings
            .iter()
            .filter(|b| b.relative.starts_with(INTERNAL) && owners.contains(&b.common_id))
            .map(|b| b.path.clone()),
    );
    result
}
pub fn known() -> Vec<PathBuf> {
    let reg = lock(live()).clone();
    reg.bindings
        .into_iter()
        .filter(|b| reg.grants.contains_key(&b.common_id))
        .filter_map(|b| {
            check(&root(), &b.relative)
                .is_ok_and(|n| n == b)
                .then_some(b.path)
        })
        .collect()
}
/// 已登记但暂时离线的工作树仍需要阻止巡检提前确认。
pub(crate) fn registered() -> Vec<PathBuf> {
    let registry = lock(live());
    registry
        .bindings
        .iter()
        .filter(|b| registry.grants.contains_key(&b.common_id))
        .map(|b| b.path.clone())
        .collect()
}
pub fn fork(p: &Path, from: &str, name: &str, dest: &Path) -> Res<String> {
    let home = trial::executable_dir();
    if dest != home.join(trial::ZONE).join(name) || !discovery::allowed(name) {
        return Err(BAD.into());
    }
    let mut next = lock(live()).clone();
    if stamp(&next)? != stamp(&read(&home)?)? {
        return Err(CHANGED.into());
    }
    let original = next.bindings.iter().find(|b| b.path == p).ok_or(BAD)?;
    if next.bindings.iter().any(|b| b.path == dest) {
        return Err("此工作树已有登记，请核对原位置。".into());
    }
    let _pin = vault::Tree::new(&home.join(trial::ZONE))?;
    let _source = vault::Tree::new(p)?;
    authorized(p)?;
    let branch = crate::managed::fork(p, from, name, dest)?;
    let partial = "新支线已建立但未完成登记。请先核对此目录和分支，勿重复创建。";
    let registration = check(&root(), &format!("{INTERNAL}{name}")).map_err(|_| partial)?;
    if registration.path != dest || registration.common_id != original.common_id {
        return Err(partial.into());
    }
    next.bindings.push(registration);
    persist(&home, &next).map_err(|_| partial)?;
    *lock(live()) = next;
    REVISION.fetch_add(1, std::sync::atomic::Ordering::Release);
    Ok(branch)
}
fn candidates(items: &[String]) -> Res<Vec<Binding>> {
    let mut trees = vec![];
    let root = root();
    for name in items {
        let p = discovery::checked(&root, name, true)?;
        if p.join(".git").symlink_metadata().is_ok() {
            trees.push(check(&root, name)?);
        }
    }
    if trees.is_empty() {
        return Err(BAD.into());
    }
    if trees.iter().any(|b| b.common != trees[0].common) {
        return Err("此项目包含多个独立仓库，请在项目整理中拆分位置后再连接。".into());
    }
    if trees.len() > 64 {
        return Err("一个项目的工作树数量超过 64，请缩小范围。".into());
    }
    Ok(trees)
}
fn verify_git(items: &[Binding]) -> Res<()> {
    for b in items {
        let output = gitops::must(
            &b.path,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--show-toplevel",
                "--git-common-dir",
            ],
            None,
        )
        .map_err(|_| "无法读取 Git 历史。请确认 Git 已安装且仓库可以打开，文件索引仍可使用。")?;
        let text = String::from_utf8(output.out).map_err(|_| BAD)?;
        let lines = text.lines().map(Path::new).collect::<Vec<_>>();
        if lines.len() != 2 || identity(lines[0])? != b.id || identity(lines[1])? != b.common_id {
            return Err(BAD.into());
        }
    }
    Ok(())
}
pub(super) fn connect(app: &crate::App, home: &Path, q: &V) -> Res<V> {
    let id = q["project"].as_str().ok_or(BAD)?;
    let locations = lock(app.library.as_ref().ok_or(BAD)?).project_locations(id)?;
    let remove = q["action"] == "disconnectGit";
    if !remove && q["action"] == "previewGit" {
        let items = candidates(&locations)?;
        let token = Uuid::new_v4().to_string();
        let result =
            json!({"token":token,"paths":items.iter().map(|b|&b.path).collect::<Vec<_>>()});
        *lock(&PREVIEW_GIT) = Some(Preview {
            id: id.to_owned(),
            token,
            items,
            issued: Instant::now(),
        });
        return Ok(result);
    }
    let mut next = lock(live()).clone();
    if stamp(&next)? != stamp(&read(home)?)? {
        return Err(CHANGED.into());
    }
    let existing = paths(&locations);
    let connected = if remove {
        if q["paths"] != json!(existing) || existing.is_empty() {
            return Err(CHANGED.into());
        }
        if crate::update::health::idle(&home.join(trial::DATA)).is_err() {
            return Err("请先完成活动任务或扫描，再断开连接。".into());
        }
        vec![]
    } else {
        let prior = lock(&PREVIEW_GIT).take().ok_or(CHANGED)?;
        if q["token"] != prior.token
            || prior.id != id
            || prior.issued.elapsed() > Duration::from_secs(300)
            || prior.items != candidates(&locations)?
        {
            return Err(CHANGED.into());
        }
        verify_git(&prior.items)?;
        prior.items
    };
    next.bindings.retain(|b| !locations.contains(&b.relative));
    if let Some(first) = connected.first() {
        next.grants
            .insert(first.common_id.clone(), format!("repo-{}", Uuid::new_v4()));
    }
    next.bindings.extend(connected);
    next.grants.retain(|id, _| {
        next.bindings
            .iter()
            .any(|b| &b.common_id == id && !b.relative.starts_with(INTERNAL))
    });
    let mut unique = BTreeSet::new();
    if next.bindings.iter().any(|b| !unique.insert(&b.id)) {
        return Err("此仓库已经通过另一个扫描位置连接。".into());
    }
    persist(home, &next)?;
    *lock(live()) = next;
    REVISION.fetch_add(1, std::sync::atomic::Ordering::Release);
    let selected = paths(&locations);
    *lock(&app.known) = known();
    if let Some(book) = &app.book {
        lock(book).mark_all_dirty()
    }
    app.wake();
    Ok(json!({"paths":selected}))
}

#[cfg(test)]
#[path = "../../../.code/workspace_tests.rs"]
mod tests;
