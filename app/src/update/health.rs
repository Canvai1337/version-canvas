//! 启动前后比对关键记录与 Git 引用。只保存摘要，原数据库各做一份 SQLite 一致性快照。
use super::*;
use crate::{gitops, protection, vault};
use rusqlite::{
    backup::{Backup, StepResult},
    types::ValueRef,
    Connection, OpenFlags,
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs::File, io::Read, time::Instant};

const DBS: [(&str, &[&str]); 3] = [
    (
        "项目.sqlite3",
        &[
            "project",
            "events",
            "tasks",
            "operations",
            "decisions",
            "receipts",
            "tickets",
            "issues",
            "cursors",
        ],
    ),
    (
        "项目库.sqlite3",
        &[
            "locations",
            "edits",
            "guidance",
            "review",
            "local_choices",
            "kv",
        ],
    ),
    (
        "保护记录.sqlite3",
        &["settings", "policies", "versions", "requests"],
    ),
];
const PREFILES: [&str; 2] = ["设置.json", "扫描目录.txt"];
const BAD: &str = "数据库或备份索引校验失败，已暂停安装。";
const BUSY: &str = "请等待活动任务、存档或扫描完成。";
const IO: &str = "无法保存交接快照，请检查文件占用及可用空间。";
pub(super) type Facts = BTreeMap<String, String>;
type ResultBox<T> = Result<T, Box<dyn std::error::Error>>;
fn database(dir: &Path, name: &str) -> ResultBox<Connection> {
    let pin = vault::pin_data(&dir.join(name))?;
    for ext in ["-wal", "-shm", "-journal"] {
        let f = dir.join(format!("{name}{ext}"));
        if f.symlink_metadata().is_ok() {
            vault::pin_data(&f)?;
        }
    }
    let conn = Connection::open_with_flags(dir.join(name), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.busy_timeout(Duration::from_millis(600))?;
    let check: String = conn.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    if check != "ok" {
        return Err(BAD.into());
    }
    drop(pin);
    Ok(conn)
}
pub(crate) fn idle(dir: &Path) -> Res<()> {
    let check = || -> ResultBox<bool> {
        let db = |i: usize| {
            Connection::open_with_flags(dir.join(DBS[i].0), OpenFlags::SQLITE_OPEN_READ_ONLY)
        };
        let tasks:bool=db(0)?.query_row("SELECT EXISTS (SELECT 1 FROM tasks WHERE json_extract(record,'$.state') IN ('run','ask')) OR EXISTS (SELECT 1 FROM operations WHERE state='pending')",[],|r|r.get(0))?;
        let scan:bool=db(1)?.query_row("SELECT EXISTS(SELECT 1 FROM kv WHERE k='scan' AND json_extract(v,'$.state')='running')",[],|r|r.get(0))?;
        Ok(!tasks && !scan)
    };
    if check().map_err(|_| BAD)? {
        Ok(())
    } else {
        Err(BUSY.into())
    }
}
fn table(db: &Connection, name: &str) -> ResultBox<String> {
    // name 仅来自静态 DBS 白名单。按行处理，避免整个账本同时进入内存。
    let mut stmt = db.prepare(&format!("SELECT * FROM {name} ORDER BY rowid"))?;
    let count = stmt.column_count();
    let mut rows = stmt.query([])?;
    let mut hash = Sha256::new();
    while let Some(row) = rows.next()? {
        for col in 0..count {
            match row.get_ref(col)? {
                ValueRef::Null => hash.update([0]),
                ValueRef::Integer(n) => {
                    hash.update([1]);
                    hash.update(n.to_le_bytes())
                }
                ValueRef::Real(n) => {
                    hash.update([2]);
                    hash.update(n.to_le_bytes())
                }
                cell @ (ValueRef::Blob(bytes) | ValueRef::Text(bytes)) => {
                    hash.update([if matches!(cell, ValueRef::Blob(_)) {
                        3
                    } else {
                        4
                    }]);
                    hash.update((bytes.len() as u64).to_le_bytes());
                    hash.update(bytes)
                }
            }
        }
    }
    Ok(package::hex(&hash.finalize()))
}
fn preferences(home: &Path, name: &str) -> Res<Option<Vec<u8>>> {
    let p = home.join(name);
    if matches!(p.symlink_metadata(),Err(ref e) if e.kind()==std::io::ErrorKind::NotFound) {
        return Ok(None);
    }
    let mut buf = vec![];
    vault::file(&p)?
        .take(4194305)
        .read_to_end(&mut buf)
        .map_err(|_| BAD)?;
    let text = std::str::from_utf8(&buf)
        .map_err(|_| BAD)?
        .trim_start_matches('\u{feff}');
    if buf.len() > 4194304
        || (name == "设置.json" && serde_json::from_str::<crate::Settings>(text).is_err())
    {
        return Err("本机设置损坏，已保留原文件并暂停安装。".into());
    }
    Ok(Some(buf))
}
fn registry(home: &Path) -> Res<Option<Vec<u8>>> {
    if !crate::places::ACTIVE {
        return Ok(None);
    }
    crate::places::consistent(home)?;
    let file = home.join(trial::DATA).join(crate::places::LIST);
    if matches!(file.symlink_metadata(),Err(ref e) if e.kind()==std::io::ErrorKind::NotFound) {
        return Ok(None);
    }
    let mut bytes = vec![];
    vault::file(&file)?
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD)?;
    if bytes.len() > 8 * 1024 * 1024
        || serde_json::from_slice::<crate::places::Registry>(&bytes).is_err()
    {
        return Err("无法核对项目范围，暂不安装。".into());
    }
    Ok(Some(bytes))
}
pub(super) fn inspect(home: &Path) -> Res<Facts> {
    let data = home.join(trial::DATA);
    let _dir = vault::Tree::new(&data)?;
    idle(&data)?;
    let mut facts = Facts::new();
    if let Some(bytes) = registry(home)? {
        facts.insert(
            crate::places::LIST.into(),
            package::hex(&Sha256::digest(&bytes)),
        );
    }
    for (name, tables) in DBS {
        let db = database(&data, name).map_err(|_| BAD)?;
        for t in tables {
            facts.insert(format!("{name}/{t}"), table(&db, t).map_err(|_| BAD)?);
        }
        if name == DBS[2].0 {
            let id: String = db
                .query_row("SELECT marker FROM settings", [], |row| row.get(0))
                .map_err(|_| BAD)?;
            vault::check(&home.join(protection::STORE), &id)?;
        }
    }
    for name in PREFILES {
        if let Some(bytes) = preferences(home, name)? {
            facts.insert(name.into(), package::hex(&Sha256::digest(bytes)));
        }
    }
    let root = home.join(trial::ZONE);
    let repos = trial::known(&root);
    if repos.is_empty() && !crate::places::ACTIVE {
        return Err("工作树离线，暂不安装。".into());
    }
    for path in repos {
        if gitops::busy(&path) {
            return Err(BUSY.into());
        }
        let mut digest = Sha256::new();
        for args in [
            &["rev-parse", "HEAD"][..],
            &["for-each-ref", "--format=%(refname) %(objectname)"],
            &["worktree", "list", "--porcelain", "-z"],
            &["ls-files", "--stage", "-z"],
        ] {
            digest.update(
                gitops::must(&path, args, None)
                    .map_err(|_| "无法核对工作树，请稍后重试。")?
                    .out,
            );
        }
        facts.insert(
            crate::ledger::hash(&path.to_string_lossy()),
            package::hex(&digest.finalize()),
        );
    }
    Ok(facts)
}
fn copy_db(source: &Connection, dst: &Path) -> ResultBox<()> {
    File::create_new(dst)?;
    let mut out = Connection::open(dst)?;
    {
        let backup = Backup::new(source, &mut out)?;
        let start = Instant::now();
        loop {
            if start.elapsed() > Duration::from_secs(45) {
                return Err(IO.into());
            }
            match backup.step(256)? {
                StepResult::Done => break,
                StepResult::More => continue,
                _ => std::thread::sleep(Duration::from_millis(30)),
            }
        }
    }
    out.execute_batch("PRAGMA journal_mode=DELETE;")?;
    let ok: String = out.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if ok != "ok" {
        return Err(BAD.into());
    }
    Ok(())
}
pub(super) fn snapshot(home: &Path, dst: &Path) -> Res<Facts> {
    let _pin = vault::Tree::new(dst)?;
    let data = home.join(trial::DATA);
    let facts = inspect(home)?;
    if let Some(bytes) = registry(home)? {
        if facts.get(crate::places::LIST) != Some(&package::hex(&Sha256::digest(&bytes))) {
            return Err("项目范围已变化，请重新检查。".into());
        }
        let mut output = File::create_new(dst.join(crate::places::LIST)).map_err(|_| IO)?;
        output
            .write_all(&bytes)
            .and_then(|_| output.sync_all())
            .map_err(|_| IO)?;
    }
    let mut total = 0u64;
    for (name, _) in DBS {
        let file = fs::metadata(data.join(name)).map_err(|_| BAD)?;
        let wal = fs::metadata(data.join(format!("{name}-wal"))).map_or(0, |m| m.len());
        total = total.saturating_add(file.len()).saturating_add(wal)
    }
    package::space(vault::free(dst)?, total, total)?;
    for (name, tables) in DBS {
        let db = database(&data, name).map_err(|_| BAD)?;
        copy_db(&db, &dst.join(name)).map_err(|_| IO)?;
        let check = database(dst, name).map_err(|_| BAD)?;
        for t in tables {
            if table(&check, t).map_err(|_| BAD)? != facts[&format!("{name}/{t}")] {
                return Err(BAD.into());
            }
        }
    }
    for name in PREFILES {
        if let Some(bytes) = preferences(home, name)? {
            let mut file = File::create_new(dst.join(name)).map_err(|_| IO)?;
            file.write_all(&bytes)
                .and_then(|_| file.sync_all())
                .map_err(|_| IO)?;
        }
    }
    Ok(facts)
}
pub(super) fn restore(home: &Path, backup: &Path) -> Res<()> {
    let _pin = vault::Tree::new(backup)?;
    let data = home.join(trial::DATA);
    let _dpin = vault::Tree::new(&data)?;
    let failed = backup.join("失败现场");
    fs::create_dir(&failed).map_err(|_| IO)?;
    let _old = vault::Tree::new(&failed)?;
    for (name, _) in DBS {
        database(backup, name).map_err(|_| BAD)?;
    }
    // 只处理本实例的三份数据库。保留失败阶段的主库和日志，不动项目及备份对象。
    for (name, _) in DBS {
        let src = backup.join(name);
        let temp = failed.join(format!("{name}.restore"));
        fs::copy(src, &temp).map_err(|_| IO)?;
        for ext in ["-wal", "-shm", "-journal", ""] {
            let file = format!("{name}{ext}");
            let from = data.join(&file);
            if from.symlink_metadata().is_ok() {
                vault::pin_data(&from)?;
                fs::rename(&from, failed.join(&file)).map_err(|_| IO)?;
            }
        }
        fs::rename(temp, data.join(name)).map_err(|_| IO)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../.code/handoff_tests.rs"]
mod tests;
