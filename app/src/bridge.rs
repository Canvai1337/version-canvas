//! 试用实例的本机入口。管道不监听 TCP，调用者只能使用账本公开动作。
use crate::{gitops::Res, ledger, lock, trial, App};
use serde_json::{json, Value as V};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{fs::OpenOptionsExt, io::{AsRawHandle, FromRawHandle}},
    path::PathBuf,
    sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE},
    Storage::FileSystem::*,
    System::{IO::CancelSynchronousIo, Pipes::*},
};

fn endpoint() -> PathBuf {
    trial::executable_dir().join(trial::DATA).join("后台编号")
}
fn name(id: &str) -> String {
    format!(
        r"\\.\pipe\version-canvas-g2-{}-{id}",
        crate::update::CHANNEL
    )
}
const MAX: usize = 128 * 1024;
fn receive(f: &mut File, max: usize) -> Res<Vec<u8>> {
    let mut size = [0; 4];
    f.read_exact(&mut size)
        .map_err(|_| "后台连接已中断，请先核对操作结果")?;
    let n = u32::from_le_bytes(size) as usize;
    if n > max {
        return Err("单次请求或结果过大，请分批使用。".into());
    }
    let mut v = vec![0; n];
    f.read_exact(&mut v).map_err(|_| "本机通信未完成")?;
    Ok(v)
}
fn send(f: &mut File, d: &[u8]) -> std::io::Result<()> {
    f.write_all(&(d.len() as u32).to_le_bytes())?;
    f.write_all(d)
}
fn client(q: V) -> Res<V> {
    client_with_attempts(q, 60)
}
fn client_with_attempts(q: V, retries: usize) -> Res<V> {
    let offline = "后台未连接，请先启动本目录的程序。";
    let home = trial::executable_dir();
    if !trial::matches_package(&home) {
        return Err(offline.into());
    }
    let id = std::fs::read_to_string(endpoint()).map_err(|_| offline)?;
    uuid::Uuid::parse_str(&id).map_err(|_| offline)?;
    let mut f = None;
    for _ in 0..retries {
        match OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
            .open(name(&id))
        {
            Ok(x) => {
                f = Some(x);
                break;
            }
            Err(e) if matches!(e.raw_os_error(), Some(2 | 231)) => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(_) => break,
        }
    }
    let mut f = f.ok_or(offline)?;
    let data = q.to_string();
    if data.len() > MAX {
        return Err("请求过大".into());
    }
    send(&mut f, data.as_bytes()).map_err(|_| offline)?;
    let v: V = serde_json::from_slice(&receive(&mut f, 8 * 1024 * 1024)?).map_err(|_| offline)?;
    if v.get("error").is_some() {
        return Ok(v);
    }
    Ok(v["result"].clone())
}
fn owner(cwd: &std::path::Path, paths: &[PathBuf]) -> Res<PathBuf> {
    let invalid = "未登记的工作树";
    if !cwd.is_absolute()
        || cwd
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(invalid.into());
    }
    let lower = |p: &std::path::Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let here = lower(cwd);
    let p = paths
        .iter()
        .filter(|p| here.starts_with(lower(p)))
        .max_by_key(|p| p.components().count())
        .ok_or(invalid)?;
    let _pin = crate::vault::Tree::new(cwd)?;
    // 不能把未获授权的嵌套仓库、Git 管理区或目录联接归给上层项目。
    for dir in cwd.ancestors().take_while(|d| lower(d) != lower(p)) {
        if dir
            .file_name()
            .is_none_or(|s| s.eq_ignore_ascii_case(".git"))
            || dir.join(".git").try_exists().unwrap_or(true)
        {
            return Err(invalid.into());
        }
    }
    Ok(p.clone())
}
fn hook(ai: &str, q: &V) -> Res<V> {
    let get = |k: &str| q[k].as_str().unwrap_or_default();
    let path = std::path::Path::new(get("cwd"));
    let home = trial::executable_dir();
    if !trial::matches_package(&home) {
        return Err("程序标记不匹配".into());
    }
    crate::places::init(&home)?;
    let root = home.join(trial::ZONE);
    let known = if crate::places::ACTIVE {
        crate::places::workspaces::registered()
    } else {
        trial::known(&root)
    };
    let p = owner(path, &known)?;
    trial::validate(&root, &p)?;
    let event = get("hook_event_name");
    let sid = get("session_id");
    if sid.is_empty() {
        return Err("缺少会话标识".into());
    }
    let turn = get("turn_id");
    let source = ledger::hash(&format!("{ai}:{sid}:{turn}"));
    let request = if turn.is_empty() {
        uuid::Uuid::new_v4()
    } else {
        let grant = if crate::places::ACTIVE {
            crate::places::workspaces::grant(&p)?
        } else {
            String::new()
        };
        let key = ledger::hash(&format!("{}:{grant}:{source}:{event}", p.display()));
        uuid::Uuid::parse_str(&key[..32]).map_err(|_| "回调标识无效")?
    };
    let mut r = json!({"path":p,"ai":ai,"turn":source,"hook":true,"requestId":request.to_string()});
    match event {
        "UserPromptSubmit" => {
            r["action"] = json!("start");
            r["title"] = json!(format!("{ai} · 本机任务"));
            if turn.is_empty() {
                r["turn"] = V::Null
            }
        }
        "Stop" | "Interrupt" | "StopFailure" => {
            if turn.is_empty() {
                r["turn"] = V::Null
            }
            r["action"] = json!("finish");
            r["state"] = json!(match event {
                "Stop" => "ask",
                "Interrupt" => "stop",
                _ => "error",
            });
        }
        _ => return Err("不记录此类事件".into()),
    }
    r["session"] = json!(ledger::hash(sid));
    // 不传递用户输入、工具输出、配置或原始记录。
    Ok(r)
}
fn deliver(ai: &str, input: &V) -> Res<V> {
    let q = hook(ai, input)?;
    match client_with_attempts(q.clone(), 4) {
        Ok(reply) if reply.get("error").is_none() || reply.get("code").is_some() => Ok(reply),
        _ => {
            ledger::offline::enqueue(&q)?;
            Ok(json!({"offline":true}))
        }
    }
}
pub fn command(arg: &str) -> i32 {
    let run = || -> Res<V> {
        let mut data = Vec::new();
        std::io::stdin()
            .take(MAX as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| "无法读取请求")?;
        if data.len() > MAX {
            return Err("请求过长".into());
        }
        let q: V = serde_json::from_slice(data.strip_prefix(&[239, 187, 191]).unwrap_or(&data))
            .map_err(|_| "请输入 UTF-8 JSON 对象。")?;
        match arg {
            "--control" => client(q),
            "--hook-codex" => deliver("Codex", &q),
            "--hook-claude" => deliver("Claude Code", &q),
            _ => Err("未知参数".into()),
        }
    };
    let result = run();
    if arg.starts_with("--hook-") {
        return 0;
    }
    match result {
        Ok(v) if v.get("error").is_some() && v["ok"] == false => {
            println!("{v}");
            1
        }
        Ok(v) => {
            println!("{}", json!({"ok":true,"result":v}));
            0
        }
        Err(e) => {
            println!("{}", json!({"ok":false,"error":e}));
            1
        }
    }
}
pub fn probe() -> Res<()> {
    let status = client(json!({"action":"runtimeIdentity"}))?;
    if status["version"] != crate::update::VERSION || status["pid"] != std::process::id() {
        return Err("本机接口未通过自检。".into());
    }
    Ok(())
}
#[cfg(test)]
#[path = "../../.code/pipe_tests.rs"]
mod pipe_tests;

// 零容量通道让监听线程在退出读写区间前，等到计时线程确认已撤销本次计时。
// 取消范围只有当前同步管道 I/O。账本、Git、备份和等待下一个连接均在区间外。
struct Transport(SyncSender<Option<Instant>>);
impl Transport {
    fn timed<T>(&self, limit: Duration, io: impl FnOnce() -> Res<T>) -> Res<T> {
        let end = Instant::now() + limit;
        self.0.send(Some(end)).map_err(|_| "本机通信计时不可用")?;
        let result = io();
        self.0.send(None).map_err(|_| "本机通信计时已停止")?;
        if Instant::now() >= end {
            return Err("本机客户端通信超时".into());
        }
        result
    }
    fn request(&self, f: &mut File) -> Res<Vec<u8>> {
        self.timed(Duration::from_millis(1000), || receive(f, MAX))
    }
    fn reply(&self, f: &mut File, data: &[u8]) -> Res<()> {
        self.timed(Duration::from_millis(1500), || {
            send(f, data).map_err(|_| "本机回执未送达")?;
            // 普通 File::flush 不会等待管道对端读完，立刻断开可能截断回执。
            // SAFETY: 唯一监听线程持有 f，句柄在同步排空前不会释放。
            if unsafe { FlushFileBuffers(f.as_raw_handle()) } == 0 {
                return Err("本机回执未读完".into());
            }
            Ok(())
        })
    }
}
fn listen(work: impl FnOnce(Transport) + Send + 'static) -> Res<()> {
    let (arm, timer) = sync_channel(0);
    let server = std::thread::Builder::new().name("canvas-ipc".into())
        .spawn(move || work(Transport(arm))).map_err(|_| "无法启动本机通信")?;
    std::thread::Builder::new().name("canvas-ipc-timeout".into()).spawn(move || {
        while let Ok(Some(end)) = timer.recv() {
            let mut wait = end.saturating_duration_since(Instant::now());
            loop {
                match timer.recv_timeout(wait) {
                    Ok(None) => break,
                    Err(RecvTimeoutError::Timeout) => {
                        // SAFETY: JoinHandle 在整个等待期间存活。监听线程在收到撤销确认
                        // 前无法执行下一步。读写间隙可能无待取消的 I/O，稍后再核对。
                        unsafe { CancelSynchronousIo(server.as_raw_handle()); }
                        wait = Duration::from_millis(20);
                    }
                    _ => return,
                }
            }
        }
    }).map_err(|_| "无法启动本机通信计时")?;
    Ok(())
}
fn create_pipe(id: &str) -> Res<File> {
    let pipe: Vec<u16> = name(id).encode_utf16().chain([0]).collect();
    // SAFETY: Windows 复制参数；文件对象拥有唯一管道句柄。默认令牌 DACL，拒绝网络客户。
    let h = unsafe {
        CreateNamedPipeW(
            pipe.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS | PIPE_TYPE_BYTE | PIPE_WAIT,
            1,
            65536,
            65536,
            1000,
            std::ptr::null(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err("无法建立本机接口。".into());
    }
    Ok(unsafe { File::from_raw_handle(h) })
}
// 单个客户端只有一组请求和回执。收到完整请求前绝不执行；回执中断也不重复执行。
fn exchange(f: &mut File, timer: &Transport, process: impl FnOnce(V) -> Res<V>) {
    // SAFETY: 监听线程独占管道文件，连接和断开均使用该文件的同步句柄。
    let connected = unsafe { ConnectNamedPipe(f.as_raw_handle(), std::ptr::null_mut()) } != 0
        || std::io::Error::last_os_error().raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32);
    if connected {
        if let Ok(input) = timer.request(f) {
            let reply = serde_json::from_slice::<V>(&input)
                .map_err(|_| "请求无效".to_string())
                .and_then(process)
                .unwrap_or_else(|error| json!({"error":error}));
            let _ = timer.reply(f, reply.to_string().as_bytes());
        }
    }
    // 复用唯一监听句柄，避免重建同名管道时与尚未关句柄的客户端竞争。
    unsafe { DisconnectNamedPipe(f.as_raw_handle()); }
}

pub fn start(app: App, ready: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Res<()> {
    let id = uuid::Uuid::new_v4().to_string();
    let mut f = create_pipe(&id)?;
    std::fs::write(endpoint(), id).map_err(|_| "应用数据目录无法写入")?;
    listen(move |timer| loop {
        exchange(&mut f, &timer, |q| {
            if q["action"]=="runtimeIdentity"{
                return Ok(json!({"result":{"version":crate::update::VERSION,"pid":std::process::id(),"channel":crate::update::CHANNEL}}))
            }
            if !ready.load(std::sync::atomic::Ordering::Acquire){
                return Ok(json!({"ok":false,"error":"程序正在交接，请稍后重试。"}))
            }
            if crate::library::studio::handles(q["action"].as_str().unwrap_or_default()) {
                return Ok(crate::library::studio::control(&app, &q));
            }
            if crate::protection::handles(q["action"].as_str().unwrap_or_default()) {
                return Ok(match crate::protection::call(&app, &q, false) {
                    Ok(v) => json!({"result":v}),
                    Err(e) => json!({"ok":false,"code":"PROTECTION","error":e}),
                });
            }
            if crate::library::handles(q["action"].as_str().unwrap_or_default()) {
                let mut lib = lock(app.library.as_ref().ok_or("项目库未接入")?);
                return Ok(match lib.call(&q, false) {
                    Ok(v) => json!({"result":v}),
                    Err(e) => json!({"ok":false,"code":"LIBRARY","error":e}),
                });
            }
            let _op = lock(&app.op);
            let book = lock(app.book.as_ref().unwrap());
            Ok(match book.call(&q, false) {
                Ok(v) => json!({"result":v}),
                Err(e) => book.failure(&q, &e),
            })
        });
    })
}
