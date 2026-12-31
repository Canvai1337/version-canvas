//! 便携版联网检查。通知、用户选择和检查节奏都由后端独立保存，纯托盘无需 WebView。
mod feed;
pub(crate) mod handoff;
pub(crate) mod health;
mod package;
use crate::{gitops::Res, lock, trial};
use feed::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as V};
use std::{
    fs,
    io::Write,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{AppHandle, Manager, State};

pub const CHANNEL: &str = if crate::places::OFFICIAL {
    "stable"
} else if crate::places::ACTIVE {
    "preview"
} else {
    "dev"
};
#[cfg(not(test))]
pub const VERSION: &str = env!("VC_DISPLAY_VERSION");
#[cfg(test)]
pub const VERSION: &str = "1.0.0-dev.1";
pub fn public_key() -> Option<String> {
    package::key().map(|k| package::hex(&k))
}
const PREFS: &str = "软件更新.json";
fn now() -> u64 {
    crate::safety::now() / 1000
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    #[default]
    Notify,
    Auto,
    Manual,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Pending {
    id: String,
    version: String,
    mode: Mode,
    after: u64,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    mode: Mode,
    checked: u64,
    next: u64,
    failures: u8,
    failure: Option<Failure>,
    result: Option<Outcome>,
    notified: Option<String>,
    skipped: Option<String>,
    pending: Option<Pending>,
    cancelled: Option<String>,
    download_error: Option<String>,
    transition: Option<handoff::Transition>,
}
impl Stored {
    fn candidate(&self) -> Option<&Candidate> {
        if let Some(Outcome::Available(c)) = &self.result {
            Some(c)
        } else {
            None
        }
    }
    fn due(&self, ts: u64) -> bool {
        self.mode != Mode::Manual && (ts >= self.next || self.next > ts.saturating_add(86400))
    }
    fn record(&mut self, ts: u64, result: Result<Outcome, Failure>) -> bool {
        match result {
            Ok(out) => {
                self.checked = ts;
                self.next = ts + 86400;
                self.failures = 0;
                self.failure = None;
                self.result = Some(out);
                if let Some(c) = self.candidate() {
                    let id = Some(c.version.clone());
                    if self.notified != id && self.skipped != id && self.mode != Mode::Manual {
                        self.notified = id;
                        return true;
                    }
                }
            }
            Err(why) => {
                self.failures = self.failures.saturating_add(1);
                self.failure = Some(why);
                let delay = match why {
                    Failure::Limited(t) => t,
                    _ => 300u64 << self.failures.saturating_sub(1).min(7),
                };
                self.next = ts + delay;
            }
        }
        false
    }
}
fn normal(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.file_attributes() & 0x400 == 0)
}
fn save(dir: &Path, new: &Stored) -> Res<()> {
    let _pin = crate::vault::Tree::new(dir)?;
    let dst = dir.join(PREFS);
    let tmp = dir.join(format!("{}.part", uuid::Uuid::new_v4()));
    let err = "无法保存更新设置，请检查目录权限和磁盘空间。";
    if !normal(dir) || (dst.symlink_metadata().is_ok() && !normal(&dst)) {
        return Err(err.into());
    }
    let mut f = fs::File::create_new(&tmp).map_err(|_| err)?;
    let data = serde_json::to_vec_pretty(new).map_err(|_| err)?;
    f.write_all(&data)
        .and_then(|_| f.sync_all())
        .map_err(|_| err)?;
    drop(f);
    fs::rename(tmp, dst).map_err(|_| err.into())
}
fn load(dir: &Path) -> Option<Stored> {
    let file = dir.join(PREFS);
    let m = match file.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Stored::default()),
        result => result.ok()?,
    };
    if !normal(&file) || m.len() > 65536 {
        return None;
    }
    let raw = fs::read(file).ok()?;
    let value: V = serde_json::from_slice(&raw).ok()?;
    value.get("mode")?;
    let mut s: Stored = serde_json::from_slice(&raw).ok()?;
    // 更新后不能沿用旧客户端的候选版本。
    if s.candidate().is_some_and(|c| package::eligible(c).is_err()) {
        s.result = None;
        s.next = 0;
        s.download_error = None;
    }
    if s.pending.as_ref().is_some_and(|p| {
        p.mode != s.mode
            || s.skipped.as_ref() == Some(&p.version)
            || s.candidate().is_none_or(|c| c.version != p.version)
            || uuid::Uuid::parse_str(&p.id).is_err()
    }) {
        s.pending = None;
    }
    Some(s)
}

struct StateData {
    stored: Stored,
    read_only: bool,
    error: Option<String>,
    checking: bool,
    downloading: Option<u8>,
    installing: bool,
    waiting: Option<String>,
    epoch: u64,
    last_request: u64,
}
pub struct Service {
    dir: PathBuf,
    data: Mutex<StateData>,
}
impl Service {
    pub fn open(dir: PathBuf) -> Arc<Self> {
        let stored = load(&dir);
        let read_only = stored.is_none();
        Arc::new(Self {
            dir,
            data: Mutex::new(StateData {
                stored: stored.unwrap_or_else(|| Stored {
                    mode: Mode::Manual,
                    ..Default::default()
                }),
                read_only,
                checking: false,
                downloading: None,
                installing: false,
                waiting: None,
                epoch: 0,
                last_request: 0,
                error: read_only.then(|| "更新设置无法读取。已暂停自动检查，原文件保留。".into()),
            }),
        })
    }
    pub fn status(&self) -> V {
        let d = lock(&self.data);
        json!({"version":VERSION,"channel":CHANNEL,"state":d.stored,"checking":d.checking,
               "readOnly":d.read_only,"error":d.error,"installable":package::key().is_some(),
               "progress":d.downloading,"installing":d.installing,"waiting":d.waiting,"official":format!("{REPO}/releases")})
    }
    pub fn busy(&self) -> bool {
        let d = lock(&self.data);
        d.checking || d.downloading.is_some() || d.installing
    }
    pub fn installing(&self) -> bool {
        lock(&self.data).installing
    }
    fn change(&self, change: impl FnOnce(&mut Stored) -> Res<()>) -> Res<()> {
        let mut d = lock(&self.data);
        if d.installing {
            return Err("正在交接，请稍候。".into());
        }
        if d.read_only {
            return Err("更新设置损坏，已保留原文件。".into());
        }
        let mut next = d.stored.clone();
        change(&mut next)?;
        save(&self.dir, &next)?;
        d.epoch += 1;
        d.stored = next;
        d.waiting = None;
        d.error = None;
        Ok(())
    }
    fn start(self: &Arc<Self>, h: &AppHandle, manual: bool) -> Res<()> {
        let epoch = {
            let mut d = lock(&self.data);
            let ts = now();
            if d.installing
                || d.checking
                || d.downloading.is_some()
                || d.stored.pending.is_some()
                || (!manual && !d.stored.due(ts))
            {
                return Ok(());
            }
            if let Some(Failure::Limited(_)) = d.stored.failure {
                if d.stored.next > ts && d.stored.next <= ts + 86400 {
                    return Err("GitHub 暂时限制了检查频率，请稍后重试。".into());
                }
            }
            if d.last_request <= ts && ts - d.last_request < 3 {
                return Err("刚刚已检查，请稍后再试。".into());
            }
            d.last_request = ts;
            d.checking = true;
            d.epoch
        };
        let service = self.clone();
        let handle = h.clone();
        std::thread::spawn(move || {
            let result = check().and_then(|out| {
                if let Outcome::Available(c) = &out {
                    if package::key().is_some() {
                        package::check_signature(c)?;
                    }
                }
                Ok(out)
            });
            let mut d = lock(&service.data);
            d.checking = false;
            let mut notify = false;
            if d.epoch == epoch {
                if result.is_ok() {
                    d.stored.download_error = None;
                    d.stored.transition = None;
                }
                notify = d.stored.record(now(), result);
                if !d.read_only {
                    d.error = save(&service.dir, &d.stored).err();
                    if d.error.is_some() {
                        notify = false
                    }
                }
            }
            let auto = d.epoch == epoch
                && d.stored.mode == Mode::Auto
                && d.stored.failure.is_none()
                && d.error.is_none()
                && package::key().is_some();
            drop(d);
            refresh(&handle, notify);
            if auto {
                let _ = service.download(&handle, None);
            }
        });
        Ok(())
    }
    fn download(self: &Arc<Self>, h: &AppHandle, requested: Option<&str>) -> Res<()> {
        let (candidate, epoch) = {
            let mut d = lock(&self.data);
            if d.installing || d.downloading.is_some() || d.stored.pending.is_some() {
                return Ok(());
            }
            if d.read_only || d.checking || package::key().is_none() || d.stored.failure.is_some() {
                return Err("当前无法下载，请先检查更新。".into());
            }
            let c = d.stored.candidate().cloned().ok_or("请先检查更新。")?;
            package::eligible(&c)?;
            if d.stored.skipped.as_ref() == Some(&c.version) {
                return Err("请先取消跳过本版。".into());
            }
            if let Some(v) = requested {
                if v != c.version {
                    return Err("候选版本已变化，请重新检查。".into());
                }
            } else if d.stored.mode != Mode::Auto || d.stored.cancelled.as_ref() == Some(&c.version)
            {
                return Ok(());
            }
            d.downloading = Some(0);
            d.stored.download_error = None;
            d.epoch += 1;
            (c, d.epoch)
        };
        let service = self.clone();
        let handle = h.clone();
        std::thread::spawn(move || {
            let result = package::stage(&service.dir, &candidate, &mut |n| {
                #[cfg(feature = "lab")]
                if n < candidate.size
                    && crate::lab::fixtures()
                    && std::env::var_os("VC_LAB_SLOW").is_some()
                {
                    std::thread::sleep(Duration::from_millis(35))
                }
                let mut d = lock(&service.data);
                if d.epoch != epoch {
                    return Err("已取消下载".into());
                }
                let pct = ((n * 100) / candidate.size) as u8;
                if d.downloading != Some(pct) {
                    d.downloading = Some(pct);
                    drop(d);
                    refresh(&handle, false);
                }
                Ok(())
            });
            let mut d = lock(&service.data);
            d.downloading = None;
            if d.epoch == epoch {
                let mut next = d.stored.clone();
                match result {
                    Ok(id) => {
                        next.pending = Some(Pending {
                            id: id.to_string(),
                            version: candidate.version,
                            mode: next.mode,
                            after: 0,
                        });
                        next.cancelled = None;
                        next.transition = None;
                    }
                    Err(e) => next.download_error = Some(e),
                }
                match save(&service.dir, &next) {
                    Ok(()) => {
                        d.stored = next;
                        d.error = None
                    }
                    Err(e) => d.error = Some(e),
                }
            }
            drop(d);
            refresh(&handle, false);
            service.arm(&handle);
        });
        refresh(h, false);
        Ok(())
    }
    pub fn schedule(self: &Arc<Self>, h: &AppHandle) {
        self.arm(h);
        let service = self.clone();
        let handle = h.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(30));
            loop {
                let _ = service.start(&handle, false);
                std::thread::sleep(Duration::from_secs(60));
            }
        });
    }
}
fn refresh(h: &AppHandle, notify: bool) {
    if let Some(w) = h.get_webview_window("main") {
        let _ = w.eval(if notify {
            "window.dispatchEvent(new Event('canvas-update-notice'))"
        } else {
            "window.dispatchEvent(new Event('canvas-update-change'))"
        });
    }
    if notify {
        if let Some(tray) = h.tray_by_id("canvas") {
            let _ = tray.set_tooltip(Some("版本画布 · 有新版本可用，请查看软件更新"));
        }
    }
}
#[tauri::command(async)]
pub fn software_update(h: AppHandle, service: State<'_, Arc<Service>>, request: V) -> Res<V> {
    match request["action"].as_str().unwrap_or_default() {
        "status" => (),
        "check" => service.start(&h, true)?,
        "install" => service.inner().install(
            &h,
            request["version"].as_str().ok_or("请核对目标版本")?,
            request["manual"] == true,
        )?,
        "wait" => service.waiting(&h, request["reason"].as_str().unwrap_or_default()),
        "mode" => {
            service.change(|s| {
                s.mode = serde_json::from_value(request["mode"].clone())
                    .map_err(|_| "请选择有效的更新方式")?;
                s.pending = None;
                s.cancelled = None;
                s.download_error = None;
                Ok(())
            })?;
            if request["mode"] == "auto" {
                let _ = service.inner().download(&h, None);
            }
        }
        "download" => service
            .inner()
            .download(&h, Some(request["version"].as_str().ok_or("缺少版本")?))?,
        "cancel" => service.change(|s| {
            s.cancelled = s.candidate().map(|c| c.version.clone());
            s.pending = None;
            s.download_error = None;
            Ok(())
        })?,
        "later" => service.change(|s| {
            let p = s.pending.as_mut().ok_or("没有待安装的版本")?;
            p.after = now() + 3600;
            Ok(())
        })?,
        "skip" => service.change(|s| {
            let c = s.candidate().ok_or("候选版本已变化，请重新检查")?;
            if c.version != request["version"] {
                return Err("候选版本已变化，请重新检查".into());
            }
            s.skipped = if request["undo"] == true {
                None
            } else {
                Some(c.version.clone())
            };
            s.pending = None;
            s.download_error = None;
            Ok(())
        })?,
        "releases" => {
            use std::os::windows::process::CommandExt;
            std::process::Command::new("explorer.exe")
                .arg(format!("{REPO}/releases"))
                .creation_flags(0x08000000)
                .spawn()
                .map_err(|_| "无法打开官方发布页")?;
        }
        _ => return Err("未知更新操作".into()),
    }
    Ok(service.status())
}

pub fn from_home() -> Arc<Service> {
    Service::open(trial::executable_dir().join(trial::DATA))
}
#[cfg(test)]
#[path = "../../.code/update_tests.rs"]
mod tests;
