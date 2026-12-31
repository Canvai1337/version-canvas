//! 关窗先立即隐藏。宽限期内直接唤回；仅在前端明确交回可恢复的浏览状态后释放 WebView。
use crate::{lock, update, App};
use serde_json::Value;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State, WebviewWindow};

#[derive(Default)]
struct Pending {
    generation: u64,
    deadline: Option<Instant>,
    hidden: bool,
    parked: bool,
    recall: Option<Value>,
    bounds: Option<(tauri::LogicalSize<f64>, tauri::PhysicalPosition<i32>, bool)>,
}
#[derive(Default)]
pub struct Lifetime {
    data: Mutex<Pending>,
    signal: Condvar,
}
fn grace() -> Duration {
    #[cfg(feature = "lab")]
    if std::env::var_os("VC_LAB_PARK").is_some() {
        return Duration::from_secs(3);
    }
    Duration::from_secs(60)
}
impl Pending {
    fn hide(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.hidden = true;
        self.deadline = Some(Instant::now() + grace());
    }
    fn show(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.deadline = None;
        self.hidden = false;
        self.parked = false;
    }
    fn valid(&self, id: u64) -> bool {
        self.hidden && !self.parked && self.generation == id && self.deadline.is_none()
    }
}
impl Lifetime {
    pub fn watch(self: &Arc<Self>, h: AppHandle) {
        let life = self.clone();
        std::thread::spawn(move || loop {
            let mut state = lock(&life.data);
            if let Some(deadline) = state.deadline {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if !remaining.is_zero() {
                    drop(life.signal.wait_timeout(state, remaining));
                    continue;
                }
                let id = state.generation;
                state.deadline = None;
                drop(state);
                if let Some(w) = h.get_webview_window("main") {
                    let _ = w.eval(format!(
                        "window.dispatchEvent(new CustomEvent('canvas-park',{{detail:{id}}}))"
                    ));
                }
            } else {
                drop(life.signal.wait(state));
            }
        });
    }
    pub fn hide(&self, window: &WebviewWindow) {
        if window.hide().is_err() {
            return;
        }
        let mut state = lock(&self.data);
        if let (Ok(size), Ok(pos), Ok(scale), Ok(maximized)) = (
            window.inner_size(),
            window.outer_position(),
            window.scale_factor(),
            window.is_maximized(),
        ) {
            if pos.x > -30000 && pos.y > -30000 && size.width > 0 && size.height > 0 {
                state.bounds = Some((size.to_logical(scale), pos, maximized))
            }
        }
        state.hide();
        drop(state);
        self.signal.notify_one();
    }
    pub fn show(&self) {
        lock(&self.data).show();
        self.signal.notify_one();
    }
    pub fn previous(&self) -> bool {
        lock(&self.data).recall.is_some()
    }
    pub fn restore_bounds(&self, window: &WebviewWindow) {
        if let Some((size, pos, max)) = lock(&self.data).bounds {
            let _ = window.set_size(size);
            // 只在上次屏幕仍连接时恢复窗口坐标。
            let present = window.available_monitors().is_ok_and(|displays| {
                displays.iter().any(|m| {
                    let start = m.position();
                    let end = m.size();
                    pos.x + 80 >= start.x
                        && pos.x + 80 < start.x + end.width as i32
                        && pos.y + 24 >= start.y
                        && pos.y + 24 < start.y + end.height as i32
                })
            });
            if present {
                let _ = window.set_position(pos);
            }
            if max {
                let _ = window.maximize();
            }
        }
    }
    pub fn parked(&self) -> bool {
        lock(&self.data).parked
    }
}

#[tauri::command]
pub fn recall_window(life: State<'_, Arc<Lifetime>>) -> Option<Value> {
    lock(&life.data).recall.take()
}
#[tauri::command(async)]
pub fn park_window(h: AppHandle, id: u64, state: Value) {
    if !state.is_object() || state.to_string().len() > 96 * 1024 {
        return;
    }
    let handle = h.clone();
    let _ = h.run_on_main_thread(move || {
        let life = handle.state::<Arc<Lifetime>>();
        if !lock(&life.data).valid(id) {
            return;
        }
        let Some(w) = handle.get_webview_window("main") else {
            return;
        };
        if w.is_visible().unwrap_or(true) {
            return;
        }
        let app = handle.state::<App>();
        let updates = handle.state::<Arc<update::Service>>();
        if updates.busy() || app.op.try_lock().is_err() || app.work.try_lock().is_err() {
            let mut pending = lock(&life.data);
            if pending.valid(id) {
                pending.deadline = Some(Instant::now() + Duration::from_secs(10));
                life.signal.notify_one();
            }
            return;
        }
        {
            let mut pending = lock(&life.data);
            if !pending.valid(id) {
                return;
            }
            pending.parked = true;
            pending.recall = Some(state);
        }
        if w.destroy().is_err() {
            let mut pending = lock(&life.data);
            pending.parked = false;
            pending.recall = None;
        }else{crate::library::stream::clear()}
    });
}
#[cfg(test)]
#[path = "../../.code/parking_tests.rs"]
mod tests;
