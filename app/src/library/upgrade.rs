//! 仅在隔离试用包的旧索引上保留升级前快照。失败时不建新表，不改旧行。
use super::*;
use rusqlite::backup::{Backup, StepResult};
use std::{
    fs::{File, OpenOptions},
    io::{Error, ErrorKind, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, MoveFileExW, BY_HANDLE_FILE_INFORMATION,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE, MOVEFILE_WRITE_THROUGH,
};

const SNAP: &str = "项目库-升级前-1.9.sqlite3";

pub(super) fn prepare(library: &Library) -> Res<()> {
    snapshot(library).map_err(|e| format!("项目库升级已暂停，未新增工作台表。{e}"))
}

// 保持目录句柄直至发布完成，禁止在检查和写入之间替换为目录联接。
fn pin(path: &Path, dir: bool) -> R<File> {
    let f = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: f 仍持有句柄，info 为有效的可写结构。
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0
        || info.dwFileAttributes & (0x400 | 0x1000 | 0x40000 | 0x400000 | 0x100000) != 0
        || (info.dwFileAttributes & 0x10 != 0) != dir
        || (!dir && info.nNumberOfLinks != 1)
    {
        return Err("索引或目录经过链接、离线或无法核实".into());
    }
    Ok(f)
}

fn exists(path: &Path) -> R<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn snapshot(l: &Library) -> R<()> {
    let added: u32 = l.db.query_row(
        "SELECT count(*) FROM sqlite_schema
         WHERE type='table' AND name IN ('review','local_choices')",
        [],
        |row| row.get(0),
    )?;
    if added == 2 {
        return Ok(());
    }
    let populated: bool = l.db.query_row(
        "SELECT EXISTS(SELECT 1 FROM kv) OR EXISTS(SELECT 1 FROM locations)
         OR EXISTS(SELECT 1 FROM queue) OR EXISTS(SELECT 1 FROM pending)
         OR EXISTS(SELECT 1 FROM edits) OR EXISTS(SELECT 1 FROM guidance)
         OR EXISTS(SELECT 1 FROM logs)",
        [],
        |row| row.get(0),
    )?;
    if !populated {
        return Ok(());
    }

    let data = l.root.parent().ok_or("找不到试用数据")?.join(crate::trial::DATA);
    let mut _pins = Vec::new();
    for p in data
        .ancestors()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .skip(1)
    {
        _pins.push(pin(p, true)?);
    }
    let _index = pin(&data.join("项目库.sqlite3"), false)?;
    let dest = data.join(SNAP);
    for ext in ["-wal", "-shm", "-journal"] {
        if exists(&data.join(format!("{SNAP}{ext}")))? {
            return Err("旧快照存在附属文件，请核实原件".into());
        }
    }
    let mut copy = Connection::open_in_memory()?;
    // SQLite 在线备份包含尚未检查点落盘的 WAL 数据。遇锁立即返回，避免卡住启动。
    if !matches!(Backup::new(&l.db, &mut copy)?.step(-1)?, StepResult::Done) {
        return Err("旧索引忙，请稍后重试".into());
    }
    let check: String = copy.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err("升级前索引检查失败".into());
    }
    let bytes = copy.serialize("main")?;
    let verify = || -> R<()> {
        let _file = pin(&dest, false)?;
        let saved = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&dest)?;
        if saved.metadata()?.len() == bytes.len() as u64 {
            let mut old = Vec::new();
            saved.take(bytes.len() as u64 + 1).read_to_end(&mut old)?;
            if old.as_slice() == &*bytes {
                return Ok(());
            }
        }
        Err("已有同名快照与当前索引不同，未覆盖".into())
    };
    if exists(&dest)? {
        // 上次快照已发布但尚未执行建表时退出，只复用完全一致的快照。
        return verify();
    }

    let temp = data.join(format!("升级前索引-{}.part", uuid::Uuid::new_v4()));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&temp)?;
    f.write_all(&bytes)?;
    f.sync_all()?;
    drop(f);
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    // SAFETY: 同一已固定目录内的两个宽字符串以 NUL 结尾。未传 REPLACE_EXISTING。
    if unsafe {
        MoveFileExW(
            wide(&temp).as_ptr(),
            wide(&dest).as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(Error::last_os_error().into());
    }
    verify()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::tests::Dir;
    fn setup() -> (Dir, Library, PathBuf) {
        let t = Dir::plain();
        let data = t.0.join(crate::trial::DATA);
        fs::create_dir(&data).unwrap();
        let l = Library::open(&t.0).unwrap();
        (t, l, data.join(SNAP))
    }
    fn old(l: &Library) {
        l.put("watch", &json!(true)).unwrap();
        l.db.execute("INSERT INTO locations VALUES('试验区','旧索引')", [])
            .unwrap();
    }
    fn check(db: &Connection) {
        let values:(String,String,i64)=db.query_row(
            "SELECT (SELECT v FROM kv WHERE k='watch'), (SELECT item FROM locations WHERE dir='试验区'),
             (SELECT count(*) FROM sqlite_schema WHERE name IN ('review','local_choices'))",[],
            |row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).unwrap();
        assert_eq!(values, ("true".to_string(), "旧索引".to_string(), 0));
    }
    #[test]
    fn 空库和已升级的库都不生成快照() {
        let (_t, l, p) = setup();
        l.start_studio().unwrap();
        assert!(!p.exists());
        l.put("watch", &json!(true)).unwrap();
        l.start_studio().unwrap();
        assert!(!p.exists());
    }
    #[test]
    fn 保留旧设置和索引且发布后中断可以续启() {
        let (t, l, p) = setup();
        old(&l);
        prepare(&l).unwrap();
        let bytes = fs::read(&p).unwrap();
        drop(l);
        let l = Library::open(&t.0).unwrap();
        l.start_studio().unwrap();
        assert_eq!(l.get("watch"), Some(json!(true)));
        l.put("watch", &json!(false)).unwrap();
        l.start_studio().unwrap();
        assert_eq!(fs::read(&p).unwrap(), bytes);
        let copy =
            Connection::open_with_flags(p, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        check(&copy);
    }
    #[test]
    fn 同名残件挂起升级且旧表不动() {
        let (_t, l, p) = setup();
        old(&l);
        fs::write(&p, "保留原有残件").unwrap();
        assert!(l.start_studio().is_err());
        assert_eq!(fs::read_to_string(p).unwrap(), "保留原有残件");
        check(&l.db);
        let (t, l, p) = setup();
        old(&l);
        prepare(&l).unwrap();
        fs::hard_link(&p, t.0.join("同名快照别名")).unwrap();
        assert!(l.start_studio().is_err());
        check(&l.db);
    }
}
