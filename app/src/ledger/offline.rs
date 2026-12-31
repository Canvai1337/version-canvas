//! 离线只留下事件线索，不用事后目录状态补造任务、快照或自动存档资格。
use super::*;
use crate::vault;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    os::windows::ffi::OsStrExt,
};
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};

const PENDING: &str = "离线线索";
const DONE: &str = "已归入时间线";
const MAX_BATCH: usize = 256;
fn publish(from: &Path, to: &Path) -> Res<()> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    // SAFETY: 父目录句柄已固定，路径均由程序生成，不覆盖另一进程已写好的同号事件。
    if unsafe {
        MoveFileExW(
            wide(from).as_ptr(),
            wide(to).as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err("离线线索未完成写入".into());
    }
    Ok(())
}
pub(super) fn queued(q: &V) -> bool {
    Uuid::parse_str(strv(q, "requestId")).is_ok_and(|id| {
        trial::executable_dir()
            .join(trial::DATA)
            .join(PENDING)
            .join(format!("{id}.json"))
            .try_exists()
            .unwrap_or(true)
    })
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: Uuid,
    at: i64,
    agent: String,
    event: String,
    place: String,
    digest: String,
}
fn note(agent: &str, event: &str) -> Option<String> {
    if !matches!(agent, "Codex" | "Claude Code") {
        return None;
    }
    let what = match event {
        "start" => "开始",
        "ask" => "停止并等待确认",
        "stop" => "中断",
        "error" => "出错",
        _ => return None,
    };
    Some(format!(
        "{agent} 离线时{what}，仅保留时间线，未推断任务归属。"
    ))
}
pub fn enqueue(q: &V) -> Res<()> {
    let id = Uuid::parse_str(strv(q, "requestId")).map_err(|_| "回调编号无效")?;
    let path = Path::new(strv(q, "path"));
    let agent = strv(q, "ai");
    let event = if q["action"] == "start" {
        "start"
    } else {
        strv(q, "state")
    };
    note(agent, event).ok_or("未知回调")?;
    let home = trial::executable_dir();
    if !trial::matches_package(&home) {
        return Err("本机目录未登记".into());
    }
    trial::validate(&home.join(trial::ZONE), path)?;
    let data = home.join(trial::DATA);
    let mut pins = vault::Tree::new(&data)?;
    pins.descend(PENDING, true)?;
    let folder = data.join(PENDING);
    let dest = folder.join(format!("{id}.json"));
    if dest.symlink_metadata().is_ok() {
        return Ok(());
    }
    let entry = Entry {
        id,
        at: crate::safety::now() as i64,
        agent: agent.to_owned(),
        event: event.to_owned(),
        place: hash(&key(path)),
        digest: hash(&format!("false:{q}")),
    };
    let tmp = folder.join(format!("{}.part", uid()));
    let mut file = fs::File::create_new(&tmp).map_err(|_| "无法记录离线线索")?;
    let bytes = serde_json::to_vec(&entry).map_err(|_| "无法编码回调")?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| "无法保存离线线索")?;
    drop(file);
    publish(&tmp, &dest)
}
impl Ledger {
    fn import_note(&self, item: &Entry, known: &[PathBuf]) -> Result<()> {
        let request = hash(&item.id.to_string());
        let Some(summary) = note(&item.agent, &item.event) else {
            return Err("无效离线事件".into());
        };
        if ![&item.place, &item.digest]
            .iter()
            .all(|v| v.len() == 64 && v.bytes().all(|n| n.is_ascii_hexdigit()))
        {
            return Err("无效事件摘要".into());
        }
        let place = known
            .iter()
            .map(|p| key(p))
            .find(|k| hash(k) == item.place)
            .unwrap_or_default();
        let tx = self.db.unchecked_transaction()?;
        let inserted = self.db.execute(
            "INSERT OR IGNORE INTO receipts VALUES(?,?,?)",
            params![request, item.digest, "{\"offline\":true}"],
        )?;
        if inserted != 0 {
            self.db.execute(
                "INSERT INTO events(place,at,kind,summary,task) VALUES(?,?,'offline',?,'')",
                params![place, item.at / 1000, summary],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    /// 返回 false 时仍有未读记录。保留原文件，在下一次访问时重试。
    pub(crate) fn import_offline(&self) -> Result<bool> {
        let data = trial::executable_dir().join(trial::DATA);
        let folder = data.join(PENDING);
        if !folder.try_exists()? {
            return Ok(true);
        }
        let mut pins = vault::Tree::new(&folder)?;
        let mut entries = vec![];
        let mut complete = true;
        for (index, item) in fs::read_dir(&folder)?.enumerate() {
            let item = item?;
            if index >= MAX_BATCH * 4 {
                complete = false;
                break;
            }
            let path = item.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            if entries.len() >= MAX_BATCH {
                complete = false;
                break;
            }
            let Ok(input) = vault::file(&path) else {
                complete = false;
                continue;
            };
            if input.metadata()?.len() > 2048 {
                complete = false;
                continue;
            }
            let Ok(row) = serde_json::from_reader::<_, Entry>(input.take(2049)) else {
                complete = false;
                continue;
            };
            if path.file_stem().and_then(|s| s.to_str()) != Some(row.id.to_string().as_str()) {
                complete = false;
                continue;
            }
            entries.push((path, row))
        }
        if entries.is_empty() {
            return Ok(complete);
        }
        entries.sort_by_key(|(_, entry)| (entry.at, entry.event != "start"));
        pins.descend(DONE, true)?;
        let root = folder.join(DONE);
        let known = if crate::places::ACTIVE {
            crate::places::workspaces::registered()
        } else {
            trial::known(&self.root)
        };
        for (path, item) in entries {
            if self.import_note(&item, &known).is_ok() {
                publish(&path, &root.join(format!("{}-{}.json", item.id, uid())))?;
            } else {
                complete = false;
            }
        }
        Ok(complete)
    }
}
