//! 便携模式下只有经用户核对的目录可供索引。程序记录目录身份，不建立联接、不复制原工程。
use crate::{discovery, gitops::Res, ledger, lock, trial, vault, Settings};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as V};
use std::{
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf, Prefix},
    sync::{Mutex, OnceLock},
};
use uuid::Uuid;
pub mod workspaces;
pub(crate) mod recovery;

pub const ACTIVE: bool = cfg!(all(feature = "portable", not(test)));
pub const OFFICIAL: bool = cfg!(all(feature = "official", not(test)));
pub const PUBLIC: bool = OFFICIAL && !cfg!(feature = "lab");
static HOME: OnceLock<PathBuf> = OnceLock::new();
fn package_home() -> PathBuf {
    HOME.get().cloned().unwrap_or_else(trial::executable_dir)
}
pub const ORIGINALS: &str = "模拟原件";
pub const LIST: &str = "项目范围.json";
const INTERNAL: &str = "独立工作树/";
const INVALID: &str = "范围清单损坏或无法读取。原件仍在，请核对后重试。";
const CHANGED: &str = "目录或清单在预览后发生了变化，请重新选择。";
const OFFLINE: &str = "位置离线、经过链接或目录身份已变化。";
const LEGACY: &str = "请选旧便携版所在目录，仅支持 1.6.3 至 1.6.5。";
const BAD_SOURCE: &str = "旧清单或设置无法完整读取，未导入。请保留原文件，核对格式和权限。";
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Registry {
    scopes: Vec<Scope>,
    history: Vec<Legacy>,
    #[serde(default)]
    bindings: Vec<workspaces::Binding>,
    #[serde(default)]
    grants: std::collections::BTreeMap<String, String>,
}
#[derive(Serialize, Deserialize, Clone)]
struct Scope {
    alias: String,
    path: PathBuf,
    identity: Option<String>,
    git: bool,
}
#[derive(Serialize, Deserialize, Clone)]
struct Legacy {
    source: PathBuf,
    version: String,
    fingerprint: String,
    settings: Option<Settings>,
    imported: u64,
}
struct Plan {
    dir: PathBuf,
    legacy: bool,
    token: String,
    stamp: String,
    next: Registry,
    review: V,
    aliases: Vec<String>,
}
static LIVE: OnceLock<Mutex<Registry>> = OnceLock::new();
static PREVIEW: Mutex<Option<Plan>> = Mutex::new(None);
fn live() -> &'static Mutex<Registry> {
    LIVE.get_or_init(Default::default)
}
fn checked(root: &Path, p: &Path) -> Res<()> {
    if !p.is_absolute()
        || p.parent().is_none()
        || !matches!(p.components().next(),Some(Component::Prefix(x)) if matches!(x.kind(),Prefix::Disk(_)))
        || p.components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        || p.iter()
            .skip(1)
            .filter_map(|s| s.to_str())
            .any(|s| s.contains(':') || s.ends_with([' ', '.']))
    {
        return Err("请选择本地磁盘中的具体项目目录。".into());
    }
    if PUBLIC {
        let low = |d: &Path| PathBuf::from(d.to_string_lossy().to_lowercase());
        let me = low(p);
        let system = [
            "SystemRoot",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramData",
            "LOCALAPPDATA",
            "APPDATA",
        ]
        .iter()
        .filter_map(std::env::var_os)
        .any(|s| me.starts_with(low(Path::new(&s))));
        let broad =
            std::env::var_os("USERPROFILE").is_some_and(|s| low(Path::new(&s)).starts_with(&me));
        if system
            || broad
            || me.starts_with(low(root))
            || low(root).starts_with(&me)
            || p.components()
                .filter_map(|c| {
                    if let Component::Normal(s) = c {
                        s.to_str()
                    } else {
                        None
                    }
                })
                .any(|n| n == trial::ZONE || !discovery::allowed(n))
        {
            return Err("请选择程序目录和系统目录以外的具体项目文件夹。".into());
        }
        return Ok(());
    }
    // 预览版和自动回归始终只读本包专属原件区。
    let allowed = root.join(ORIGINALS);
    if p == allowed || !p.starts_with(&allowed) {
        return Err("空库预览只允许添加本包「模拟原件」中的子目录。".into());
    }
    Ok(())
}
fn check_parents(home: &Path, p: &Path) -> Res<()> {
    let chain = p.ancestors().take_while(|f| *f != home).collect::<Vec<_>>();
    for ancestor in chain.into_iter().rev() {
        if ancestor.parent().is_none() {
            continue;
        }
        if matches!(ancestor.symlink_metadata(),Err(ref e) if e.kind()==std::io::ErrorKind::NotFound)
        {
            break;
        }
        let _pin = vault::Tree::new(ancestor)?;
        if ancestor.join("隔离试用.txt").exists() || ancestor.join(LIST).exists() {
            return Err("不能登记其他版本或程序数据目录。".into());
        }
    }
    Ok(())
}
fn identity(p: &Path) -> Res<String> {
    vault::Tree::new(p)?.identity()
}
fn bytes(p: &Path, max: u64) -> Res<Option<Vec<u8>>> {
    if matches!(p.symlink_metadata(),Err(ref e) if e.kind()==std::io::ErrorKind::NotFound) {
        return Ok(None);
    }
    let mut buf = vec![];
    vault::file(p)
        .map_err(|_| BAD_SOURCE)?
        .take(max + 1)
        .read_to_end(&mut buf)
        .map_err(|_| BAD_SOURCE)?;
    if buf.len() as u64 > max {
        return Err(BAD_SOURCE.into());
    }
    Ok(Some(buf))
}
fn decode(bytes: &[u8]) -> Res<&str> {
    Ok(std::str::from_utf8(bytes)
        .map_err(|_| BAD_SOURCE)?
        .trim_start_matches('\u{feff}'))
}
impl Registry {
    fn add(&mut self, home: &Path, p: &Path, git: bool, allow_missing: bool) -> Res<String> {
        checked(home, p)?;
        check_parents(home, p)?;
        let physical = match identity(p) {
            Ok(id) => Some(id),
            Err(_)
                if allow_missing
                    && matches!(p.symlink_metadata(),Err(ref e) if e.kind()==std::io::ErrorKind::NotFound) =>
            {
                None
            }
            _ => return Err(OFFLINE.into()),
        };
        let label = p
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| discovery::allowed(s) && *s != trial::ZONE)
            .ok_or("请勿选择系统目录、缓存或敏感位置。")?;
        if let Some(prior) = self
            .scopes
            .iter_mut()
            .find(|s| s.path.to_string_lossy().to_lowercase() == p.to_string_lossy().to_lowercase())
        {
            if prior.identity != physical {
                if prior.identity.is_some() {
                    return Err(OFFLINE.into());
                }
                prior.identity = physical;
            }
            prior.git |= git;
            return Ok(prior.alias.clone());
        }
        if self.scopes.len() >= 500 {
            return Err("本机最多登记 500 个扫描根目录。".into());
        }
        let mut alias = label.to_string();
        let mut num = 1;
        while self
            .scopes
            .iter()
            .any(|s| s.alias.to_lowercase() == alias.to_lowercase())
        {
            num += 1;
            alias = format!("{label} · {num}");
        }
        self.scopes.push(Scope {
            alias: alias.clone(),
            path: p.to_owned(),
            identity: physical,
            git,
        });
        Ok(alias)
    }
    fn resolve<'a>(&self, s: &'a str) -> Res<(PathBuf, &'a str)> {
        let (alias, rest) = s.split_once('/').unwrap_or((s, ""));
        let row = self
            .scopes
            .iter()
            .find(|r| r.alias == alias)
            .ok_or(OFFLINE)?;
        if !rest.is_empty() && rest.split('/').any(|name| !discovery::allowed(name)) {
            return Err(OFFLINE.into());
        }
        if row.identity.as_deref() != Some(identity(&row.path)?.as_str()) {
            return Err(OFFLINE.into());
        }
        Ok((row.path.clone(), rest))
    }
}
fn read(home: &Path) -> Res<Registry> {
    let file = home.join(trial::DATA).join(LIST);
    let Some(b) = bytes(&file, 8 * 1024 * 1024).map_err(|_| INVALID)? else {
        return Ok(Registry::default());
    };
    let r: Registry = serde_json::from_slice(&b).map_err(|_| INVALID)?;
    validate_scopes(home, &r)?;
    Ok(r)
}
fn validate_scopes(home: &Path, r: &Registry) -> Res<()> {
    if r.scopes.len() > 500 {
        return Err(INVALID.into());
    }
    let mut names = std::collections::BTreeSet::new();
    for row in &r.scopes {
        checked(home, &row.path)?;
        if row.alias == trial::ZONE
            || !names.insert(row.alias.to_lowercase())
            || !discovery::allowed(&row.alias)
        {
            return Err(INVALID.into());
        }
    }
    Ok(())
}
fn persist(home: &Path, r: &Registry) -> Res<()> {
    let dir = home.join(trial::DATA);
    let _pin = vault::Tree::new(&dir)?;
    let data = serde_json::to_vec_pretty(r).map_err(|_| INVALID)?;
    if data.len() > 8 * 1024 * 1024 {
        return Err("登记信息过多，未更改项目范围。".into());
    }
    let file = dir.join(format!("{}.part", Uuid::new_v4()));
    let mut f = fs::File::create_new(&file).map_err(|_| INVALID)?;
    f.write_all(&data)
        .and_then(|_| f.sync_all())
        .map_err(|_| INVALID)?;
    drop(f);
    fs::rename(file, dir.join(LIST)).map_err(|_| INVALID.into())
}
fn stamp(r: &Registry) -> Res<String> {
    Ok(ledger::hash(
        &serde_json::to_string(r).map_err(|_| INVALID)?,
    ))
}
fn plan(
    dir: &Path,
    base: &Registry,
    next: Registry,
    legacy: bool,
    aliases: Vec<String>,
    mut review: V,
) -> Res<Plan> {
    let token = Uuid::new_v4().to_string();
    review["token"] = json!(token);
    review["places"] = json!(next
        .scopes
        .iter()
        .filter(|s| aliases.contains(&s.alias))
        .map(|s| json!({"label":s.alias,"path":s.path,"offline":s.identity.is_none(),"git":s.git}))
        .collect::<Vec<_>>());
    let mut compare = next.clone();
    for item in &mut compare.history {
        item.imported = 0
    }
    Ok(Plan {
        dir: dir.to_owned(),
        legacy,
        stamp: ledger::hash(&(stamp(base)? + &stamp(&compare)?)),
        token,
        next,
        review,
        aliases,
    })
}
fn legacy_files(home: &Path, dir: &Path, version: [u16; 4], base: &Registry) -> Res<Plan> {
    if !matches!(version, [1, 6, 3..=5, 0]) {
        return Err(LEGACY.into());
    }
    if base.history.iter().any(|record| record.source == dir) {
        return Err("这个旧版已导入，不会重复登记。".into());
    }
    let text = bytes(&dir.join("扫描目录.txt"), 1024 * 1024)?.ok_or(BAD_SOURCE)?;
    let raw = bytes(&dir.join("设置.json"), 4 * 1024 * 1024)?;
    let settings = raw
        .as_deref()
        .map(|options| -> Res<Settings> {
            serde_json::from_str(decode(options)?).map_err(|_| BAD_SOURCE.into())
        })
        .transpose()?;
    let options = raw.unwrap_or_default();
    let mut next = base.clone();
    let mut aliases = vec![];
    for line in decode(&text)?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let name = next.add(home, Path::new(line), false, true)?;
        if !aliases.contains(&name) {
            aliases.push(name)
        }
    }
    if aliases.is_empty() {
        return Err("旧清单里没有可导入的项目。".into());
    }
    let version = format!("{}.{}.{}", version[0], version[1], version[2]);
    let review = json!({"legacy":true,"version":version,"backup":settings.as_ref().map(|s|&s.dir),
        "auto":settings.as_ref().map_or(0,|s|s.auto.len()),"copied":settings.as_ref().map_or(0,|s|s.copied.len())});
    next.history.push(Legacy {
        source: dir.to_path_buf(),
        version,
        settings,
        imported: crate::safety::now(),
        fingerprint: ledger::hash(&format!("{}\n{}", decode(&text)?, decode(&options)?)),
    });
    plan(dir, base, next, true, aliases, review)
}
fn propose(home: &Path, dir: &Path, legacy: bool, base: &Registry) -> Res<Plan> {
    checked(home, dir)?;
    check_parents(home, dir)?;
    let _pinned = vault::Tree::new(dir)?;
    if legacy {
        let exe = dir.join("版本画布.exe");
        let f = vault::file(&exe).map_err(|_| LEGACY)?;
        if f.metadata().map_err(|_| LEGACY)?.len() > 128 * 1024 * 1024 {
            return Err(LEGACY.into());
        }
        let version = crate::one::version(&exe).ok_or(LEGACY)?;
        return legacy_files(home, dir, version, base);
    }
    if dir.join("版本画布.exe").exists() {
        return Err("请选择「从旧版导入」来读取旧目录。".into());
    }
    let mut next = base.clone();
    let label = next.add(home, dir, false, false)?;
    plan(
        dir,
        base,
        next,
        false,
        vec![label],
        json!({"legacy":false,"gitMarker":dir.join(".git").exists()}),
    )
}
pub fn init(home: &Path) -> Res<()> {
    if HOME.get_or_init(|| home.to_owned()) != home {
        return Err(INVALID.into());
    }
    if ACTIVE {
        let registry = read(home)?;
        recovery::verify(home, &registry)?;
        *lock(live()) = registry;
    }
    Ok(())
}
pub(crate) fn consistent(home: &Path) -> Res<()> {
    if ACTIVE && stamp(&read(home)?)? != stamp(&lock(live()))? {
        return Err(CHANGED.into());
    }
    Ok(())
}
pub fn paths() -> V {
    let mut paths = json!({});
    for scope in &lock(live()).scopes {
        paths[&scope.alias] = json!(scope.path)
    }
    paths
}
pub fn aliases() -> Vec<String> {
    lock(live())
        .scopes
        .iter()
        .map(|s| s.alias.clone())
        .collect()
}
pub fn resolve<'a>(root: &Path, relative: &'a str) -> Res<(PathBuf, &'a str)> {
    if ACTIVE && root == package_home().join(crate::samples::LIB) {
        if let Some(rest) = relative.strip_prefix(INTERNAL) {
            if rest.is_empty() || rest.split('/').any(|part| !discovery::allowed(part)) {
                return Err(OFFLINE.into());
            }
            return Ok((package_home().join(trial::ZONE), rest));
        }
        return lock(live()).resolve(relative);
    }
    Ok((root.to_owned(), relative))
}
pub fn label_path(p: &Path) -> Option<String> {
    if ACTIVE {
        if let Ok(tail) = p.strip_prefix(package_home().join(trial::ZONE)) {
            return Some(format!("{INTERNAL}{}", tail.to_str()?.replace('\\', "/")));
        }
    }
    let guard = lock(live());
    let scope = guard
        .scopes
        .iter()
        .filter(|s| p.starts_with(&s.path))
        .max_by_key(|s| s.path.components().count())?;
    let tail = p
        .strip_prefix(&scope.path)
        .ok()?
        .to_str()?
        .replace('\\', "/");
    Some(if tail.is_empty() {
        scope.alias.clone()
    } else {
        format!("{}/{tail}", scope.alias)
    })
}
#[tauri::command(async)]
pub fn places(app: tauri::State<'_, crate::App>, request: V) -> Res<V> {
    if !ACTIVE {
        return Err("本演示包仅支持自带样本。".into());
    }
    let home = trial::executable_dir();
    let _op = lock(&app.op);
    match request["action"].as_str(){
        Some("previewGit"|"connectGit"|"disconnectGit")=>workspaces::connect(&app,&home,&request),
        Some("preview")=>{
            let dir=Path::new(request["path"].as_str().ok_or("请选择项目位置。")?);
            let plan=propose(&home,dir,request["legacy"]==true,&lock(live()))?;
            let result=plan.review.clone();
            *lock(&PREVIEW)=Some(plan);
            Ok(result)
        }
        Some("confirm")=>{
            let plan=lock(&PREVIEW).take().ok_or(CHANGED)?;
            if request["token"]!=plan.token{return Err(CHANGED.into())}
            let mut lib=lock(app.library.as_ref().ok_or(CHANGED)?);
            let mut active=lock(live());
            let fresh=propose(&home,&plan.dir,plan.legacy,&read(&home)?)?;
            if fresh.stamp!=plan.stamp||stamp(&active)?!=stamp(&read(&home)?)?{return Err(CHANGED.into())}
            lib.can_begin()?;
            persist(&home,&fresh.next)?;
            *active=fresh.next;
            drop(active);
            lib.scan_registered(&fresh.aliases)?;
            Ok(json!({"count":fresh.aliases.len()}))
        }
        Some("list")=>Ok(json!(lock(live()).scopes.iter().map(|s|
             json!({"label":s.alias,"path":s.path,"git":s.git,"online":s.identity.is_some()&&identity(&s.path).ok()==s.identity})).collect::<Vec<_>>())),
        _=>Err("未知项目操作".into()),
    }
}
#[cfg(test)]
#[path = "../../.code/places_tests.rs"]
mod tests;
