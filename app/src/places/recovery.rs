//! 清单缺失时不能把已有的目录别名让给同名新项目。恢复窗口不挂载正常业务接口。
use super::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{os::windows::ffi::OsStrExt, time::Duration};
use tauri::Manager;
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, ReplaceFileW, MOVEFILE_WRITE_THROUGH};

const MISSING: &str = "本机没有足够的位置记录。请从本次安装的可信备份中找回「本机数据\\项目范围.json」，再重新打开。";
const CATALOG: &str = "无法核对本机索引，请检查文件占用和读取权限。未更改范围清单。";
const WRITE: &str = "写入未完成，请保留本机数据中的原件和临时文件，核对空间和写入权限。";
const LIMIT: u64 = 8 * 1024 * 1024;

// 项目库本身属于本机数据。不要把仓库写权限、旧版自动备份设置或工具配置带入恢复记录。
fn positions(mut r: Registry) -> Registry {
    r.bindings.clear();
    r.grants.clear();
    for row in &mut r.scopes {
        row.git = false;
    }
    for prior in &mut r.history {
        prior.settings = None;
    }
    r
}
pub(crate) fn snapshot() -> V {
    json!(positions(lock(live()).clone()))
}

struct Index {
    saved: Option<Registry>,
    used: bool,
}
fn index(home: &Path) -> Res<Index> {
    let data = home.join(trial::DATA);
    let _dir = vault::Tree::new(&data)?;
    let file = data.join("项目库.sqlite3");
    if matches!(file.symlink_metadata(),Err(ref e) if e.kind()==std::io::ErrorKind::NotFound) {
        return Ok(Index { saved: None, used: false });
    }
    let _pin = vault::pin_data(&file).map_err(|_| CATALOG)?;
    let mut pins = vec![];
    for ext in ["-wal", "-shm", "-journal"] {
        let f = data.join(format!("项目库.sqlite3{ext}"));
        if f.symlink_metadata().is_ok() {
            pins.push(vault::pin_data(&f).map_err(|_| CATALOG)?);
        }
    }
    let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| CATALOG)?;
    db.busy_timeout(Duration::from_millis(500)).map_err(|_| CATALOG)?;
    let saved: Option<String> = db.query_row(
        "SELECT CASE WHEN length(CAST(v AS BLOB)) <= ? THEN v END FROM kv WHERE k='scopeRecovery'",
        [LIMIT], |row| row.get(0),
    ).optional().map_err(|_| CATALOG)?;
    let saved = saved.map(|s| -> Res<Registry> {
        let registry = positions(serde_json::from_str(&s).map_err(|_| CATALOG)?);
        validate_scopes(home, &registry)?;
        Ok(registry)
    }).transpose()?;
    // 兼容尚未写入位置记录的旧构建。没有原件依据时绝不猜测同名目录的实际路径。
    let used = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM locations) OR EXISTS(SELECT 1 FROM pending)
         OR EXISTS(SELECT 1 FROM queue) OR EXISTS(SELECT 1 FROM edits)
         OR EXISTS(SELECT 1 FROM guidance)", [], |row| row.get(0)
    ).map_err(|_| CATALOG)?;
    Ok(Index { saved, used })
}
fn compatible(index: &Index, r: &Registry) -> bool {
    if index.used && r.scopes.is_empty() {
        return false;
    }
    index.saved.as_ref().is_none_or(|old| old.scopes.iter().all(|a| {
        r.scopes.iter().any(|b| a.alias == b.alias && a.path == b.path
            && (a.identity.is_none() || a.identity == b.identity))
    }))
}
pub(super) fn verify(home: &Path, registry: &Registry) -> Res<()> {
    if !compatible(&index(home)?, registry) {
        return Err(INVALID.into());
    }
    Ok(())
}

#[derive(PartialEq)]
struct Proposal {
    prior: Option<[u8; 32]>,
    replacement: Vec<u8>,
    rows: V,
}
fn fingerprint(home: &Path) -> Res<Option<[u8; 32]>> {
    Ok(bytes(&home.join(trial::DATA).join(LIST), LIMIT)
        .map_err(|_| "清单被占用、过大或不是普通文件，未写入。")?
        .map(|b| Sha256::digest(b).into()))
}
fn plan(home: &Path) -> Res<Proposal> {
    let index = index(home)?;
    let prior = fingerprint(home)?;
    if read(home).is_ok_and(|r| compatible(&index, &r)) {
        return Err("清单已经可以读取。请关闭此页，重新打开版本画布。".into());
    }
    let saved = index.saved.filter(|r| !r.scopes.is_empty()).ok_or(MISSING)?;
    let mut rows = vec![];
    for row in &saved.scopes {
        let online = row.identity.is_some() && check_parents(home, &row.path).is_ok()
            && identity(&row.path).ok() == row.identity;
        rows.push(json!({"name":row.alias,"path":row.path,"online":online}));
    }
    let replacement = serde_json::to_vec_pretty(&saved).map_err(|_| CATALOG)?;
    if replacement.len() > LIMIT as usize {
        return Err(CATALOG.into());
    }
    Ok(Proposal { prior, replacement, rows: json!(rows) })
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn restore(home: &Path, approved: &Proposal) -> Res<Option<String>> {
    let dir = home.join(trial::DATA);
    let _pin = vault::Tree::new(&dir)?;
    if fingerprint(home)? != approved.prior || &plan(home)? != approved {
        return Err(CHANGED.into());
    }
    let part = dir.join(format!("{}.part", Uuid::new_v4()));
    let mut writer = fs::File::create_new(&part).map_err(|_| WRITE)?;
    writer.write_all(&approved.replacement).and_then(|_| writer.sync_all()).map_err(|_| WRITE)?;
    drop(writer);
    if fingerprint(home)? != approved.prior || bytes(&part, LIMIT)?.as_ref() != Some(&approved.replacement) {
        return Err(CHANGED.into());
    }
    let file = dir.join(LIST);
    let old = approved.prior.map(|_| format!("项目范围.保留-{}.json", Uuid::new_v4()));
    // SAFETY: 父目录已固定，文件名由程序指定，宽字符路径均保留至调用返回。
    // 缺件只允许新建。损坏时同卷替换并由系统留存原件，失败不降级成覆盖。
    let written = unsafe {
        if let Some(ref name) = old {
            ReplaceFileW(wide(&file).as_ptr(), wide(&part).as_ptr(), wide(&dir.join(name)).as_ptr(),
                0, std::ptr::null(), std::ptr::null())
        } else {
            MoveFileExW(wide(&part).as_ptr(), wide(&file).as_ptr(), MOVEFILE_WRITE_THROUGH)
        }
    };
    if written == 0 {
        return Err(WRITE.into());
    }
    if let Some(ref name) = old {
        if bytes(&dir.join(name), LIMIT)?.map(|b| <[u8; 32]>::from(Sha256::digest(b))) != approved.prior {
            return Err("原清单在写入时变化，请保留新旧两份文件并核对。".into());
        }
    }
    if bytes(&file, LIMIT)?.as_ref() != Some(&approved.replacement) {
        return Err("清单已写入但回读不一致，请保留现场。".into());
    }
    verify(home, &read(home)?)?;
    Ok(old)
}

static REVIEW: Mutex<Option<(String, Proposal)>> = Mutex::new(None);
#[tauri::command(async)]
fn scope_review() -> Res<V> {
    let mut approval = lock(&REVIEW);
    *approval = None;
    let plan = plan(&package_home())?;
    let token = Uuid::new_v4().to_string();
    let result = json!({"token":token,"rows":plan.rows,"preserve":plan.prior.is_some()});
    *approval = Some((token, plan));
    Ok(result)
}
#[tauri::command(async)]
fn scope_restore(token: String) -> Res<Option<String>> {
    let mut approval = lock(&REVIEW);
    let (expected, plan) = approval.take().ok_or(CHANGED)?;
    if token != expected {
        return Err(CHANGED.into());
    }
    restore(&package_home(), &plan)
}
pub(crate) fn window(one: crate::one::One, tray: bool) -> Res<()> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    let application = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![scope_review, scope_restore])
        .setup(move |t| {
            let lab = cfg!(feature = "lab");
            let win = WebviewWindowBuilder::new(t, "main", WebviewUrl::App("scope.html".into()))
                .title("版本画布 · 核对项目范围")
                .inner_size(900., 610.).min_inner_size(700., 500.)
                .data_directory(package_home().join(trial::DATA).join("WebView"))
                .visible(!lab).focused(!lab && !tray).skip_taskbar(lab)
                .build()?;
            if tray && !lab {
                win.minimize()?;
            }
            let handle = t.handle().clone();
            std::thread::spawn(move || one.listen_for(&handle, |app| {
                if !cfg!(feature = "lab") {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.unminimize();
                        let _ = window.set_focus();
                    }
                }
            }));
            #[cfg(feature = "lab")]
            crate::lab::watch_recovery(t.handle());
            Ok(())
        }).build(tauri::generate_context!()).map_err(|e| e.to_string())?;
    application.run(|_, _| {});
    Ok(())
}

#[cfg(test)]
#[path = "../../../.code/scope_tests.rs"]
mod tests;
