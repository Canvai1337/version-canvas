//! 只开一个，和自动换到新版。
//!
//! 只开一个：按程序所在的文件夹占一个位置（临时文件夹里一个独占打开的文件，程序退了系统自动放开）。
//! 放在别的文件夹里的试用版互不相干。后开的那个只负责叫前面的窗口出来，然后退掉。
//!
//! 换新版：程序文件变了，就把新的在后台开起来，等它读好项目说一声 ready，再让位（go），等它露面（here）才退。
//! 中间哪一步不成，都关掉新的，继续用现在这个。所以坏文件换不上来，也不会两个都没了。

use crate::gitops::Res;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::{c_void, OsStr};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tauri::WebviewWindow;

const ARG: &str = "--take-over";

#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateEventW(sec: *const c_void, manual: i32, on: i32, name: *const u16) -> isize;
    fn SetEvent(h: isize) -> i32;
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
}
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn AllowSetForegroundWindow(pid: u32) -> i32;
    fn GetWindowPlacement(w: isize, p: *mut Place) -> i32;
    fn SetWindowPlacement(w: isize, p: *const Place) -> i32;
    fn SetWindowPos(w: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn GetWindowThreadProcessId(w: isize, pid: *mut u32) -> u32;
    fn SetWindowsHookExW(kind: i32, f: unsafe extern "system" fn(i32, usize, isize) -> isize, module: isize, thread: u32) -> isize;
    fn UnhookWindowsHookEx(h: isize) -> i32;
    fn CallNextHookEx(h: isize, code: i32, a: usize, b: isize) -> isize;
}

/// 露面时拦住“激活”，免得抢走用户正在用的窗口。5 = 将要激活
unsafe extern "system" fn stay_back(code: i32, a: usize, b: isize) -> isize {
    if code == 5 { 1 } else { CallNextHookEx(0, code, a, b) }
}

/// Windows 的 WINDOWPLACEMENT：最大化、最小化时也记着平时的位置和大小
#[repr(C)]
#[derive(Default, Clone, Copy, Serialize, Deserialize)]
struct Place {
    len: u32,
    flags: u32,
    show: u32,
    min: [i32; 2],
    max: [i32; 2],
    normal: [i32; 4],
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// 一个文件夹一个记号
fn tag(dir: &Path) -> String {
    let h = dir.to_string_lossy().to_lowercase().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("version-canvas-g2-{h:016x}")
}

/* ---------- 占位置 ---------- */

enum Seat {
    Mine(File),
    Taken,
    /// 不能证明持有独占锁，拒绝启动写入者。
    Unknown,
}

fn sit(tag: &str) -> Seat {
    // 0xC0010000 = 读 + 写 + 删；0x04000000 = 关掉时自动删
    let f = OpenOptions::new().write(true).create(true).truncate(false).access_mode(0xC001_0000).share_mode(0).custom_flags(0x0400_0000)
        .open(std::env::temp_dir().join(format!("{tag}.lock")));
    match f {
        Ok(f) => Seat::Mine(f),
        Err(e) if matches!(e.raw_os_error(), Some(32 | 5 | 303)) => Seat::Taken,
        Err(_) => Seat::Unknown,
    }
}

fn sit_within(tag: &str, t: Duration) -> Seat {
    let end = Instant::now() + t;
    loop {
        match sit(tag) {
            Seat::Taken if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            s => return s,
        }
    }
}

type Stamp = (SystemTime, u64);

fn stamp(p: &Path) -> Option<Stamp> {
    let m = p.metadata().ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// 在后台等着接班的新版
struct Heir {
    child: Child,
    say: ChildStdin,
    hear: mpsc::Receiver<String>,
}

impl Heir {
    fn wait(&self, word: &str, t: Duration) -> bool {
        self.hear.recv_timeout(t).is_ok_and(|l| l == word)
    }
    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
struct New {
    /// 上次看到的样子；连着两次一样才算复制完了
    last: Option<Stamp>,
    /// 试过不行的，不再试
    bad: Option<Stamp>,
    heir: Option<Heir>,
}

pub struct One {
    exe: PathBuf,
    tag: String,
    born: Option<Stamp>,
    /// 自己是被旧版叫起来接班的
    pub heir: bool,
    seat: Mutex<Option<File>>,
    call: isize,
    answer: isize,
    leaving: AtomicBool,
    new: Mutex<New>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 旧版交过来的话
#[derive(Serialize, Deserialize)]
pub struct Note {
    /// 界面上的样子：哪个项目、看到哪里
    pub state: serde_json::Value,
    pub touched: HashMap<PathBuf, u64>,
    place: Place,
    max: bool,
    min: bool,
    focus: bool,
    hwnd: isize,
}

impl One {
    /// 已经有一个开着时：叫它出来，返回 None，这个就该退了
    pub fn start() -> Option<One> {
        let exe = std::env::current_exe().unwrap_or_default();
        let tag = tag(exe.parent().unwrap_or(Path::new("")));
        // SAFETY: 名字以 0 结尾；句柄用到程序退出
        let ev = |s: &str| unsafe { CreateEventW(std::ptr::null(), 0, 0, wide(format!("Local\\{tag}-{s}")).as_ptr()) };
        let (call, answer) = (ev("call"), ev("answer"));
        let heir = std::env::args().any(|a| a == ARG);
        let mut seat = None;
        if !heir {
            for left in (0..3).rev() {
                match sit(&tag) {
                    Seat::Mine(f) => { seat = Some(f); break }
                    Seat::Unknown => {
                        rfd::MessageDialog::new().set_title(crate::trial::TITLE)
                            .set_description("无法锁定本目录，请检查临时目录的空间与写入权限。").show();
                        return None
                    }
                    Seat::Taken if std::env::args().nth(1).as_deref()==Some("--tray") => return None,
                    Seat::Taken => unsafe {
                        // 只有刚被用户点开的程序能把窗口放到最前面，这里把这个资格让出去
                        AllowSetForegroundWindow(u32::MAX);
                        WaitForSingleObject(answer, 0);
                        SetEvent(call);
                        if WaitForSingleObject(answer, 4000) == 0 {
                            return None;
                        }
                    },
                }
                if left == 0 {
                    rfd::MessageDialog::new().set_title("版本画布").set_description("版本画布已经开着，但没有反应。等一会儿再点，或者在任务管理器里关掉它再开。").show();
                    return None;
                }
            }
        }
        Some(One { born: stamp(&exe), exe, tag, heir, seat: Mutex::new(seat), call, answer, leaving: AtomicBool::new(false), new: Default::default() })
    }

    /// 有人又点了一次图标，就把窗口叫到最前面。一直等着，放在单独的线程里
    pub fn listen(&self, app: &tauri::AppHandle) {
        self.listen_for(app, |handle| crate::trial::reveal(handle, crate::trial::Page::Home))
    }
    pub(crate) fn listen_for(&self, app: &tauri::AppHandle, reveal: fn(&tauri::AppHandle)) {
        loop {
            // SAFETY: 句柄一直有效
            unsafe { WaitForSingleObject(self.call, u32::MAX) };
            if self.leaving.load(Ordering::SeqCst) {
                unsafe { SetEvent(self.call) }; // 正在换新版，让新版去答应
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || reveal(&handle));
            unsafe { SetEvent(self.answer) };
        }
    }

    /* ---------- 旧版这边 ---------- */

    /// 程序文件是不是换成新的了，是就返回版本号。界面隔几秒问一次
    pub fn newer(&self) -> Res<Option<String>> {
        let mut n = lock(&self.new);
        let Some(s) = stamp(&self.exe) else { return Ok(None) };
        if Some(s) == self.born || Some(s) == n.bad {
            return Ok(None);
        }
        // 还在复制的：样子还会变，或者有人开着在写
        if n.last.replace(s) != Some(s) || OpenOptions::new().read(true).share_mode(1).open(&self.exe).is_err() {
            return Ok(None);
        }
        match version(&self.exe) {
            None => { n.bad = Some(s); Err("新版的文件是坏的，先继续用现在这版。".into()) }
            Some(v) if v < own() => { n.bad = Some(s); Ok(None) } // 换回了更旧的版本，旧的不会接班，等用户自己重开
            Some(v) => Ok(Some(format!("{}.{}.{}", v[0], v[1], v[2]))),
        }
    }

    /// 把新版在后台开起来，等它准备好
    pub fn prepare(&self) -> Res<()> {
        let mut n = lock(&self.new);
        if let Some(h) = n.heir.take() {
            h.stop();
        }
        let now = stamp(&self.exe);
        let sorry = |n: &mut New| { n.bad = now; "新版没能启动，先继续用现在这版。".to_string() };
        let Ok(mut child) = Command::new(&self.exe).arg(ARG).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn() else { return Err(sorry(&mut n)) };
        let (Some(say), Some(out)) = (child.stdin.take(), child.stdout.take()) else { return Err(sorry(&mut n)) };
        let (tx, hear) = mpsc::channel();
        std::thread::spawn(move || BufReader::new(out).lines().map_while(Result::ok).try_for_each(|l| tx.send(l)));
        let h = Heir { child, say, hear };
        // 新文件第一次开会被杀毒软件查一遍，多等一会儿
        if h.wait("ready", Duration::from_secs(40)) {
            n.heir = Some(h);
            Ok(())
        } else {
            h.stop();
            Err(sorry(&mut n))
        }
    }

    /// 用户又忙起来了，这次不换
    pub fn cancel(&self) {
        if let Some(h) = lock(&self.new).heir.take() {
            h.stop();
        }
    }

    /// 让位。成了就该退出
    pub fn hand_over(&self, w: &WebviewWindow, state: serde_json::Value, touched: HashMap<PathBuf, u64>) -> Res<()> {
        let mut n = lock(&self.new);
        let mut h = n.heir.take().ok_or("新版还没准备好")?;
        let hwnd = w.hwnd().map(|h| h.0 as isize).unwrap_or(0);
        let mut place = Place { len: size_of::<Place>() as u32, ..Default::default() };
        let focus = w.is_focused().unwrap_or(false);
        // SAFETY: place 的大小已填好
        unsafe {
            GetWindowPlacement(hwnd, &mut place);
            if focus {
                AllowSetForegroundWindow(h.child.id());
            }
        }
        // 最小化时，flags 里的 2 表示还原后是最大化
        let min = w.is_minimized().unwrap_or(false);
        let note = Note { state, touched, place, max: if min { place.flags & 2 != 0 } else { w.is_maximized().unwrap_or(false) }, min, focus, hwnd };
        let text = serde_json::to_string(&note).map_err(|e| e.to_string())?;
        self.leaving.store(true, Ordering::SeqCst);
        lock(&self.seat).take();
        if writeln!(h.say, "{text}").and_then(|_| h.say.flush()).is_ok() && h.wait("here", Duration::from_secs(20)) {
            return Ok(());
        }
        h.stop();
        n.bad = stamp(&self.exe);
        if let Seat::Mine(f) = sit_within(&self.tag, Duration::from_secs(3)) {
            *lock(&self.seat) = Some(f);
        }
        self.leaving.store(false, Ordering::SeqCst);
        Err("新版没能接上，先继续用现在这版。".into())
    }

    /* ---------- 新版这边 ---------- */

    /// 说一声准备好了，等旧版让位。返回 None 是旧版自己没了，照平常打开就行
    pub fn take_seat(&self) -> Option<Note> {
        println!("ready");
        let _ = std::io::stdout().flush();
        let mut l = String::new();
        let _ = std::io::stdin().read_line(&mut l);
        match sit_within(&self.tag, Duration::from_secs(5)) {
            Seat::Mine(f) => *lock(&self.seat) = Some(f),
            Seat::Taken => std::process::exit(1),
            Seat::Unknown => {}
        }
        serde_json::from_str(&l).ok()
    }

    /// 按旧窗口的样子露面
    pub fn appear(&self, w: &WebviewWindow, note: Option<&Note>) {
        let me = w.hwnd().map(|h| h.0 as isize).unwrap_or(0);
        let quiet = note.is_some_and(|n| !n.focus);
        // SAFETY: 只挂在自己的窗口线程上，下面用完就摘
        let hook = if quiet { unsafe { SetWindowsHookExW(5, stay_back, 0, GetWindowThreadProcessId(me, std::ptr::null_mut())) } } else { 0 };
        if let Some(n) = note {
            // SAFETY: place 是旧窗口给的完整一份；show 填 0，只放位置，不露面
            unsafe { SetWindowPlacement(me, &Place { show: 0, flags: 0, ..n.place }) };
            if n.max {
                let _ = w.maximize();
            }
            if n.min {
                let _ = w.minimize();
            }
        }
        let _ = w.show();
        match note {
            // 用户正在用别的软件：排到旧窗口后面，别跳到前面来。0x13 = 不挪、不改大小、不激活
            Some(n) if quiet => {
                let _ = w.is_visible(); // 等主线程把上面几步做完
                unsafe {
                    SetWindowPos(me, n.hwnd, 0, 0, 0, 0, 0x13);
                    UnhookWindowsHookEx(hook);
                }
            }
            _ => {
                let _ = w.set_focus();
                let _ = w.is_visible();
            }
        }
        println!("here");
        let _ = std::io::stdout().flush();
    }
}

pub fn own() -> [u16; 4] {
    let mut v = [0; 4];
    env!("CARGO_PKG_VERSION").split(['-', '+']).next().unwrap().split('.').zip(&mut v).for_each(|(s, x)| *x = s.parse().unwrap_or(0));
    v
}

/// 程序文件里写着的版本号；不是程序，或者没复制完整，就没有。
/// 不能问 Windows：路径和正在运行的旧版一样时，它答的是旧版的
pub(crate) fn version(f: &Path) -> Option<[u16; 4]> {
    let b = std::fs::read(f).ok()?;
    let u16_at = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize);
    let pe = u32_at(60)?;
    if !b.starts_with(b"MZ") || b.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let first = pe + 24 + u16_at(pe + 20)? as usize;
    for i in 0..u16_at(pe + 6)? as usize {
        let s = first + i * 40;
        if u32_at(s + 16)? + u32_at(s + 20)? > b.len() {
            return None;
        }
    }
    let find = |from: usize, what: &[u8]| b[from..].windows(what.len()).position(|w| w == what).map(|i| i + from);
    let name: Vec<u8> = "VS_VERSION_INFO".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let v = find(find(0, &name)?, &[0xBD, 0x04, 0xEF, 0xFE])?;
    Some([u16_at(v + 10)?, u16_at(v + 8)?, u16_at(v + 14)?, u16_at(v + 12)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 位置只能占一个() {
        let t = tag(Path::new(r"D:\测试\只给测试用"));
        assert_eq!(t, tag(Path::new(r"d:\测试\只给测试用")));
        assert_ne!(t, tag(Path::new(r"d:\测试\别处")));
        let Seat::Mine(a) = sit(&t) else { panic!("第一个该占到") };
        assert!(matches!(sit(&t), Seat::Taken));
        drop(a);
        let Seat::Mine(_b) = sit(&t) else { panic!("放开后该占到") };
        assert!(matches!(sit_within(&t, Duration::from_millis(120)), Seat::Taken));
    }

    #[test]
    fn 看程序版本() {
        assert!(version(Path::new(r"C:\Windows\System32\notepad.exe")).is_some_and(|v| v[0] >= 6));
        let d = crate::gitops::tests::Dir::new();
        std::fs::write(d.0.join("坏的.exe"), "不是程序").unwrap();
        assert!(version(&d.0.join("坏的.exe")).is_none() && version(&d.0.join("没有.exe")).is_none());
        let pad = std::fs::read(r"C:\Windows\System32\notepad.exe").unwrap();
        std::fs::write(d.0.join("半截.exe"), &pad[..pad.len() / 2]).unwrap();
        assert!(version(&d.0.join("半截.exe")).is_none());
        assert_eq!(size_of::<Place>(), 44);
    }

    #[test]
    fn 发现新版() {
        let d = crate::gitops::tests::Dir::new();
        let exe = d.0.join("版本画布.exe");
        std::fs::write(&exe, "旧的").unwrap();
        let o = One { born: stamp(&exe), exe: exe.clone(), tag: String::new(), heir: false, seat: Default::default(), call: 0, answer: 0, leaving: AtomicBool::new(false), new: Default::default() };
        assert_eq!(o.newer(), Ok(None));
        std::fs::write(&exe, "复制了一半").unwrap();
        assert_eq!(o.newer(), Ok(None)); // 头一次看见，先等等
        let w = OpenOptions::new().append(true).open(&exe).unwrap();
        assert_eq!(o.newer(), Ok(None)); // 还有人在写
        drop(w);
        assert!(o.newer().is_err()); // 坏的，说一次
        assert_eq!(o.newer(), Ok(None)); // 不反复说
        assert!(o.prepare().is_err());
        std::fs::copy(r"C:\Windows\System32\notepad.exe", &exe).unwrap();
        assert_eq!(o.newer(), Ok(None));
        assert!(o.newer().is_ok_and(|v| v.is_some()));
        std::fs::remove_file(&exe).unwrap();
        assert_eq!(o.newer(), Ok(None)); // 正在换，暂时没有
    }
}
