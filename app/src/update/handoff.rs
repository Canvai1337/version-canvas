//! 旧进程冻结写入 → 独立交接进程等旧程序退出 → 候选进程自检后才开放业务。
//! 三者之间只传本次标识、摘要和检查结果，路径均由所在目录自行推导。
use super::*;
use crate::{vault, App};
use std::{
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, Read},
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Instant,
};
use uuid::Uuid;
use windows_sys::Win32::{
    Storage::FileSystem::{
        MoveFileExW, FILE_FLAG_OPEN_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING,
        MOVEFILE_WRITE_THROUGH,
    },
    System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
};

const EXE: &str = if crate::places::PUBLIC {
    "version-canvas.exe"
} else {
    "版本画布开发版.exe"
};
const HELPER: &str = "交接助手.exe";
const BACKUP: &str = "升级前";
const GATE: &str = "交接锁";
const BUSY: &str = "等当前操作结束后再安装。";
const IO: &str = "文件被占用、磁盘空间不足或目录不可写。请稍后重试。";
const INVALID: &str = "安装目标或签名已变化，请重新检查。";
const FAILED: &str = "新版未通过启动检查。";
const BLOCKED: &str = "上次交接未完成，数据和程序已保留。请核对升级前快照。";

#[derive(Serialize, Deserialize, Clone, Debug)]
pub(super) struct Transition {
    id: String,
    from: String,
    to: String,
    phase: String,
    reason: String,
}
#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct Ticket {
    id: String,
    pid: u32,
    pub tray: bool,
    from: String,
    to: String,
    old_hash: String,
    new_hash: String,
    facts: health::Facts,
}
fn stage_id(s: &str) -> Res<String> {
    let v = Uuid::parse_str(s).map_err(|_| INVALID)?.to_string();
    if s != v {
        return Err(INVALID.into());
    }
    Ok(v)
}
fn stage(home: &Path, id: &str) -> Res<PathBuf> {
    Ok(home
        .join(trial::DATA)
        .join(package::STAGES)
        .join(stage_id(id)?))
}
fn hash(path: &Path) -> Res<String> {
    let mut f = vault::file(path)?;
    let mut hash = sha2::Sha256::default();
    use sha2::Digest;
    let mut buf = vec![0; 128 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|_| IO)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n])
    }
    Ok(package::hex(&hash.finalize()))
}
fn clone_file(from: &Path, to: &Path) -> Res<String> {
    let mut src = vault::file(from)?;
    let mut dst = File::create_new(to).map_err(|_| IO)?;
    io::copy(&mut src, &mut dst)
        .and_then(|_| dst.sync_all())
        .map_err(|_| IO)?;
    drop(dst);
    let digest = hash(from)?;
    if hash(to)? != digest {
        return Err(INVALID.into());
    }
    Ok(digest)
}
fn replace(temp: &Path, target: &Path) -> Res<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (from, to) = (wide(temp), wide(target));
    // SAFETY: 两个字符串均为有效 UTF-16 且以 NUL 结尾。只在同卷替换批准的程序文件。
    if unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        Err(IO.into())
    } else {
        Ok(())
    }
}
fn gate(home: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(home.join(trial::DATA).join(GATE))
}
fn file_json<T: serde::Serialize>(file: &Path, v: &T) -> Res<()> {
    let mut f = File::create_new(file).map_err(|_| IO)?;
    serde_json::to_writer(&mut f, v).map_err(|_| IO)?;
    f.sync_all().map_err(|_| IO.into())
}
fn read_json<T: serde::de::DeserializeOwned>(p: &Path) -> Res<T> {
    serde_json::from_reader(vault::file(p)?.take(512 * 1024)).map_err(|_| INVALID.into())
}
fn state(home: &Path) -> Res<Stored> {
    load(&home.join(trial::DATA)).ok_or_else(|| INVALID.into())
}
fn mark(home: &Path, t: &Ticket, phase: &str, why: &str) -> Res<()> {
    let dir = home.join(trial::DATA);
    let mut s = state(home)?;
    s.transition = Some(Transition {
        id: t.id.clone(),
        from: t.from.clone(),
        to: t.to.clone(),
        phase: phase.into(),
        reason: why.into(),
    });
    if phase != "switching" {
        s.pending = None;
        s.cancelled = Some(t.to.clone());
        if phase == "success" {
            s.result = None;
            s.failure = None;
            s.next = now() + 86400;
        }
    }
    save(&dir, &s)
}
fn payload(home: &Path, expected: &Pending) -> Res<package::Manifest> {
    let data = state(home)?;
    let p = data.pending.as_ref().ok_or(INVALID)?;
    let c = data.candidate().ok_or(INVALID)?;
    if p.id != expected.id
        || p.version != expected.version
        || p.mode != data.mode
        || p.mode != expected.mode
        || data.skipped.as_ref() == Some(&c.version)
        || data.cancelled.as_ref() == Some(&c.version)
        || data.failure.is_some()
    {
        return Err(INVALID.into());
    }
    let dir = stage(home, &p.id)?;
    let _pin = vault::Tree::new(&dir)?;
    let mut proof = vec![];
    vault::file(&dir.join(package::PROOF))?
        .take(32769)
        .read_to_end(&mut proof)
        .map_err(|_| INVALID)?;
    let signed = package::verify(&proof, c, &package::key().ok_or(INVALID)?)?;
    let file = dir.join(package::PAYLOAD);
    let _valid = package::digest_file(&file, signed.exe_size, &signed.exe_sha256)?;
    let v = semver::Version::parse(&p.version).map_err(|_| INVALID)?;
    let pe = crate::one::version(&file).ok_or(INVALID)?;
    if [v.major, v.minor, v.patch] != [pe[0] as u64, pe[1] as u64, pe[2] as u64] {
        return Err(INVALID.into());
    }
    Ok(signed)
}
fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(exe.parent().unwrap())
        .creation_flags(0x08000000);
    cmd
}
fn spawn(exe: &Path, arg: &str, t: &Ticket) -> Res<Child> {
    let mut child = command(exe)
        .arg(arg)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| IO)?;
    let input = child.stdin.as_mut().ok_or(FAILED)?;
    writeln!(input, "{}", serde_json::to_string(t).map_err(|_| IO)?)
        .and_then(|_| input.flush())
        .map_err(|_| FAILED)?;
    Ok(child)
}
fn receive(child: &mut Child, word: &str, seconds: u64) -> Res<()> {
    let output = child.stdout.take().ok_or(FAILED)?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(output.take(1024)).read_line(&mut line);
        let _ = tx.send(line);
    });
    if rx
        .recv_timeout(Duration::from_secs(seconds))
        .is_ok_and(|s| s.trim() == word)
    {
        Ok(())
    } else {
        Err(FAILED.into())
    }
}
fn reply(word: &str) -> Res<()> {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{word}")
        .and_then(|_| stdout.flush())
        .map_err(|_| FAILED.into())
}
fn ticket() -> Res<Ticket> {
    let mut line = String::new();
    io::stdin()
        .lock()
        .take(512 * 1024)
        .read_line(&mut line)
        .map_err(|_| INVALID)?;
    let t: Ticket = serde_json::from_str(&line).map_err(|_| INVALID)?;
    stage_id(&t.id)?;
    Ok(t)
}
fn current_exe() -> Res<PathBuf> {
    std::env::current_exe().map_err(|_| INVALID.into())
}

impl Service {
    pub(super) fn waiting(&self, h: &AppHandle, reason: &str) {
        let mut d = lock(&self.data);
        if d.stored.pending.is_none() || d.installing {
            return;
        }
        let msg = match reason {
            "draft" => "有未提交的输入，保存或放弃后再安装。",
            "review" => "正在审片，退出对比页后再安装。",
            "activity" => "请先完成进行中的任务或扫描。",
            "using" => "等你暂时不用画布时再安装。",
            _ => BUSY,
        };
        if d.waiting.as_deref() != Some(msg) {
            d.waiting = Some(msg.into());
            drop(d);
            refresh(h, false);
        }
    }
    pub(super) fn arm(self: &Arc<Self>, h: &AppHandle) {
        let Some(p) = lock(&self.data).stored.pending.clone() else {
            return;
        };
        if package::key().is_none() {
            return;
        }
        let service = self.clone();
        let handle = h.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(15));
            let d = lock(&service.data);
            let Some(current) = &d.stored.pending else {
                break;
            };
            if p.id != current.id || d.installing {
                break;
            }
            if now() < current.after {
                continue;
            }
            drop(d);
            if let Some(w) = handle.get_webview_window("main") {
                let _ = w.eval("window.dispatchEvent(new Event('canvas-try-update'))");
            } else {
                let _ = service.install(&handle, &p.version, false);
            }
        });
    }
    pub(super) fn install(&self, h: &AppHandle, version: &str, explicit: bool) -> Res<()> {
        let p = {
            let mut d = lock(&self.data);
            let Some(p) = d.stored.pending.clone() else {
                return Err("没有待安装的版本。".into());
            };
            if p.version != version
                || d.read_only
                || d.checking
                || d.downloading.is_some()
                || d.installing
                || !explicit && p.after > now()
            {
                return Err(BUSY.into());
            }
            d.installing = true;
            d.waiting = None;
            p
        };
        let result = prepare(h, &p);
        if let Err(reason) = result {
            let mut d = lock(&self.data);
            d.installing = false;
            if reason == BUSY || reason == "请等待活动任务、存档或扫描完成。" {
                d.waiting = Some(reason.clone());
            } else {
                d.stored.pending = None;
                d.stored.cancelled = Some(version.to_string());
                d.stored.download_error = Some(reason.clone());
                d.error = save(&self.dir, &d.stored).err();
            }
            drop(d);
            refresh(h, false);
            return Err(reason);
        }
        Ok(())
    }
}
fn prepare(h: &AppHandle, p: &Pending) -> Res<()> {
    let app = h.state::<App>();
    let (Ok(op), Ok(work), Ok(library), Ok(book), Ok(protect), Ok(set)) = (
        app.op.try_lock(),
        app.work.try_lock(),
        app.library.as_ref().unwrap().try_lock(),
        app.book.as_ref().unwrap().try_lock(),
        app.protection.as_ref().unwrap().try_lock(),
        app.set.try_lock(),
    ) else {
        return Err(BUSY.into());
    };
    let home = trial::executable_dir();
    let exe = home.join(EXE);
    if exe != current_exe()? {
        return Err("本程序已改名。请保留原程序名后重试。".into());
    }
    let stage = stage(&home, &p.id)?;
    let _pin = vault::Tree::new(&stage)?;
    health::idle(&home.join(trial::DATA))?;
    let signed = payload(&home, p)?;
    let old = fs::metadata(&exe).map_err(|_| IO)?.len();
    package::space(vault::free(&home)?, old.saturating_mul(3), signed.exe_size)?;
    let backup = stage.join(BACKUP);
    fs::create_dir(&backup).map_err(|_| IO)?;
    let facts = health::snapshot(&home, &backup)?;
    let old_hash = clone_file(&exe, &backup.join(EXE))?;
    let helper = stage.join(HELPER);
    let _held = vault::file(&exe)?;
    if clone_file(&exe, &helper)? != old_hash {
        return Err(INVALID.into());
    }
    let _helper = vault::file(&helper)?;
    let t = Ticket {
        id: p.id.clone(),
        pid: std::process::id(),
        tray: h
            .get_webview_window("main")
            .is_none_or(|w| !cfg!(feature = "lab") && !w.is_visible().unwrap_or(false)),
        from: VERSION.into(),
        to: p.version.clone(),
        old_hash,
        new_hash: signed.exe_sha256,
        facts,
    };
    file_json(&backup.join("验收.json"), &t)?;
    let mut child = spawn(&helper, "--apply-update", &t)?;
    receive(&mut child, "ready", 20)?;
    mark(&home, &t, "switching", "")?;
    let mut input = child.stdin.take().ok_or(FAILED)?;
    writeln!(input, "go")
        .and_then(|_| input.flush())
        .map_err(|_| FAILED)?;
    // 所有业务锁持有到进程退出。后台、WebView 和本机接口均不能在快照后再写。
    std::mem::forget((op, work, library, book, protect, set));
    h.exit(0);
    Ok(())
}

fn go() -> Res<()> {
    let mut word = String::new();
    io::stdin()
        .lock()
        .take(16)
        .read_line(&mut word)
        .map_err(|_| FAILED)?;
    if word.trim() != "go" {
        return Err(FAILED.into());
    }
    Ok(())
}
fn launch_old(home: &Path, t: &Ticket) -> Res<()> {
    let exe = home.join(EXE);
    let _held = vault::file(&exe)?;
    if hash(&exe)? != t.old_hash {
        return Err(BLOCKED.into());
    }
    let mut old = command(&exe);
    if t.tray {
        old.arg("--tray");
    }
    old.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| IO)?;
    Ok(())
}
fn rollback(home: &Path, t: &Ticket) -> Res<()> {
    let folder = stage(home, &t.id)?;
    let backup = folder.join(BACKUP);
    let exe = home.join(EXE);
    let digest = hash(&exe)?;
    if digest != t.old_hash {
        if digest != t.new_hash {
            return Err(BLOCKED.into());
        }
        if health::inspect(home).ok().as_ref() != Some(&t.facts) {
            health::restore(home, &backup)?;
            if health::inspect(home)? != t.facts {
                return Err(BLOCKED.into());
            }
        }
        let tmp = folder.join("回退.bin");
        if clone_file(&backup.join(EXE), &tmp)? != t.old_hash {
            return Err(BLOCKED.into());
        }
        replace(&tmp, &exe)?;
        if hash(&exe)? != t.old_hash {
            return Err(BLOCKED.into());
        }
    }
    Ok(())
}
fn apply(home: &Path, t: &Ticket) -> Res<()> {
    let dir = stage(home, &t.id)?;
    let exe = home.join(EXE);
    let stored = state(home)?;
    let p = stored.pending.ok_or(INVALID)?;
    if p.id != t.id
        || p.version != t.to
        || hash(&exe)? != t.old_hash
        || stored
            .transition
            .is_none_or(|j| j.phase != "switching" || j.id != p.id)
    {
        return Err(INVALID.into());
    }
    let m = payload(home, &p)?;
    if m.exe_sha256 != t.new_hash || health::inspect(home)? != t.facts {
        return Err(INVALID.into());
    }
    let tmp = dir.join("安装.bin");
    if clone_file(&dir.join(package::PAYLOAD), &tmp)? != t.new_hash {
        return Err(INVALID.into());
    }
    replace(&tmp, &exe)?;
    let held = package::digest_file(&exe, m.exe_size, &t.new_hash)?;
    #[cfg(feature = "lab")]
    if std::env::var("VC_LAB_FAIL").as_deref() == Ok("interrupted") {
        return Err("模拟在替换后中断。".into());
    }
    let mut child = spawn(&exe, "--check-update", t)?;
    drop(held);
    let result = receive(&mut child, "healthy", 60);
    if result.is_err() {
        drop(child.stdin.take());
        let start = Instant::now();
        while child.try_wait().map_err(|_| BLOCKED)?.is_none() {
            if start.elapsed() > Duration::from_secs(10) {
                return Err(BLOCKED.into());
            }
            std::thread::sleep(Duration::from_millis(100))
        }
        return Err(FAILED.into());
    }
    mark(home, t, "success", "")?;
    let mut input = child.stdin.take().ok_or(FAILED)?;
    writeln!(input, "go")
        .and_then(|_| input.flush())
        .map_err(|_| FAILED)?;
    Ok(())
}
pub(crate) fn helper() -> Res<()> {
    let t = ticket()?;
    let exe = current_exe()?;
    let dir = exe.parent().ok_or(INVALID)?;
    let home = dir.ancestors().nth(3).ok_or(INVALID)?;
    let _pin = vault::Tree::new(dir)?;
    if exe != stage(home, &t.id)?.join(HELPER)
        || t.from != VERSION
        || hash(&exe)? != t.old_hash
        || hash(&home.join(EXE))? != t.old_hash
        || hash(&dir.join(BACKUP).join(EXE))? != t.old_hash
        || !trial::matches_package(home)
        || home.ancestors().any(|p| p.join(".git").exists())
    {
        return Err(INVALID.into());
    }
    #[cfg(feature = "lab")]
    crate::lab::require_sandbox(home)?;
    crate::places::init(home)?;
    let _gate = gate(home).map_err(|_| BUSY)?;
    let data = state(home)?;
    let p = data.pending.ok_or(INVALID)?;
    if t.id != p.id || t.to != p.version || payload(home, &p)?.exe_sha256 != t.new_hash {
        return Err(INVALID.into());
    }
    // SAFETY: 只取得父进程的同步等待权。此处不会要求终止进程或提升权限。
    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, t.pid) };
    if raw.is_null() {
        return Err(FAILED.into());
    }
    let owner = unsafe { File::from_raw_handle(raw) };
    reply("ready")?;
    go()?;
    if unsafe { WaitForSingleObject(owner.as_raw_handle(), 30000) } != 0 {
        return Err(BLOCKED.into());
    }
    let result = apply(home, &t);
    if let Err(reason) = result {
        #[cfg(feature = "lab")]
        if reason == "模拟在替换后中断。" {
            return Err(reason);
        }
        if reason == BLOCKED || rollback(home, &t).is_err() {
            let _ = mark(home, &t, "blocked", BLOCKED);
            return Err(BLOCKED.into());
        }
        mark(home, &t, "rollback", &reason)?;
        drop(_gate);
        launch_old(home, &t)?;
    }
    Ok(())
}
pub(crate) fn candidate() -> Res<Ticket> {
    let t = ticket()?;
    let home = trial::executable_dir();
    if t.to != VERSION
        || current_exe()? != home.join(EXE)
        || hash(&home.join(EXE))? != t.new_hash
        || gate(&home).is_ok()
    {
        return Err(INVALID.into());
    }
    let journal = state(&home)?.transition.ok_or(INVALID)?;
    if journal.phase != "switching" || journal.id != t.id || journal.to != VERSION {
        return Err(INVALID.into());
    }
    Ok(t)
}
pub(crate) fn healthy(h: &AppHandle, t: &Ticket) -> Res<()> {
    let home = trial::executable_dir();
    #[cfg(feature = "lab")]
    match std::env::var("VC_LAB_FAIL").as_deref() {
        Ok("migration") => {
            let db = rusqlite::Connection::open(home.join(trial::DATA).join("项目库.sqlite3"))
                .map_err(|_| FAILED)?;
            db.execute(
                "INSERT INTO review VALUES ('migration-failed','lab','{}')",
                [],
            )
            .map_err(|_| FAILED)?;
        }
        Ok("health") => return Err(FAILED.into()),
        _ => (),
    }
    if h.tray_by_id("canvas").is_none() || health::inspect(&home)? != t.facts {
        return Err(FAILED.into());
    }
    crate::bridge::probe()?;
    reply("healthy")?;
    go()?;
    let service = h.state::<Arc<Service>>();
    let fresh = state(&home)?;
    if fresh
        .transition
        .as_ref()
        .is_none_or(|j| j.phase != "success" || j.id != t.id)
    {
        return Err(BLOCKED.into());
    }
    lock(&service.data).stored = fresh;
    Ok(())
}
// 交接进程持锁时，重复启动只退出。断电后按当前程序与快照核对，不自动重跑失败队列。
pub(crate) fn normal_start(home: &Path) -> Res<bool> {
    let _gate = match gate(home) {
        Ok(f) => f,
        Err(e) if e.raw_os_error() == Some(32) => return Ok(false),
        Err(_) => return Err(IO.into()),
    };
    let Some(s) = load(&home.join(trial::DATA)) else {
        return Ok(true);
    };
    let Some(j) = s.transition else {
        return Ok(true);
    };
    if j.phase == "blocked" {
        return Err(BLOCKED.into());
    }
    if j.phase != "switching" {
        return Ok(true);
    }
    let backup = stage(home, &j.id)?.join(BACKUP);
    let _pin = vault::Tree::new(&backup)?;
    let t: Ticket = read_json(&backup.join("验收.json"))?;
    if t.id != j.id || t.from != j.from || t.to != j.to {
        return Err(BLOCKED.into());
    }
    let exe = current_exe()?;
    if t.from == VERSION && hash(&exe)? == t.old_hash {
        mark(home, &t, "rollback", "上次安装被中断，已保留原版本。")?;
    } else if t.to == VERSION && hash(&exe)? == t.new_hash && health::inspect(home)? == t.facts {
        mark(
            home,
            &t,
            "recovered",
            "已找回上次更新，程序和数据核对通过。",
        )?;
    } else {
        return Err(BLOCKED.into());
    }
    Ok(true)
}
