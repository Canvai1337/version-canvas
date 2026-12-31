//! 只编入 --features lab。隔离测试窗口不显示、不抢焦点，仅允许退出本次测试进程。
use crate::{gitops::Res, trial, update::Service, App};
use std::{fs, path::Path, sync::Arc, time::Duration};
use tauri::{AppHandle, Manager};
pub fn require_sandbox(home: &Path) -> Res<()> {
    // 只接受编译时指定的测试根目录，运行时不能通过环境变量放宽。
    let root = option_env!("VC_LAB_SANDBOX").map(Path::new);
    if !root.is_some_and(|r| {
        r.is_absolute() && r.parent().is_some() && home != r && home.starts_with(r)
    }) || !home.join("回归标记").is_file() {
        return Err("自动回归包只能运行在独立沙盒。".into());
    }
    Ok(())
}
pub fn watch(h: &AppHandle, app: App) {
    let h = h.clone();
    let home = trial::executable_dir();
    let id = std::process::id();
    let stop = home.join(format!("结束-{id}"));
    let _ = fs::write(home.join(format!("就绪-{id}")), crate::update::VERSION);
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(300));
        if stop.exists() && !h.state::<Arc<Service>>().busy() {
            if let (Ok(_op), Ok(_work), Ok(_lib), Ok(_book), Ok(_backup)) = (
                app.op.try_lock(),
                app.work.try_lock(),
                app.library.as_ref().unwrap().try_lock(),
                app.book.as_ref().unwrap().try_lock(),
                app.protection.as_ref().unwrap().try_lock(),
            ) {
                h.exit(0);
                break;
            }
        }
    });
}

pub fn fixtures() -> bool {
    std::env::var("VC_LAB_FIXTURES").as_deref() == Ok("1")
}
// 专用恢复页没有普通 App、管道、扫描或托盘，只接受本次回归的结束标记。
pub fn watch_recovery(h: &AppHandle) {
    let handle = h.clone();
    let home = trial::executable_dir();
    let pid = std::process::id();
    let _ = fs::write(home.join(format!("就绪-{pid}")), crate::update::VERSION);
    std::thread::spawn(move || {
        while !home.join(format!("结束-{pid}")).exists() {
            std::thread::sleep(Duration::from_millis(250));
        }
        handle.exit(0);
    });
}
pub fn asset(name: &str) -> Res<Box<dyn std::io::Read>> {
    use std::io::Write;
    let dir = trial::executable_dir().join("模拟发行");
    let _pin = crate::vault::Tree::new(&dir)?;
    let file = crate::vault::file(&dir.join(name))?;
    let mut log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("访问.log"))
        .map_err(|e| e.to_string())?;
    writeln!(log, "{name}").map_err(|e| e.to_string())?;
    Ok(Box::new(file))
}
pub fn feed() -> Res<Vec<u8>> {
    use std::io::Read;
    let mut bytes = vec![];
    asset("releases.json")?
        .take(4 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}
