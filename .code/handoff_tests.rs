use super::*;
use crate::{gitops::tests::Dir, ledger::Ledger, library::Library, protection::Center};

fn init() -> Dir {
    let dir = Dir::plain();
    let data = dir.0.join(trial::DATA);
    let root = dir.0.join(trial::ZONE);
    fs::create_dir(&data).unwrap();
    fs::create_dir(&root).unwrap();
    trial::bootstrap(&root).unwrap();
    Ledger::open(root, &data.join(DBS[0].0)).unwrap();
    Library::open(&dir.0).unwrap().start_studio().unwrap();
    Center::open(&dir.0).unwrap();
    dir
}
#[test]
fn 交接快照点验三个库批注工作树和配置() {
    let dir = init();
    let backup = dir.0.join("核对");
    fs::create_dir(&backup).unwrap();
    fs::write(dir.0.join("设置.json"), "{}").unwrap();
    let expected = snapshot(&dir.0, &backup).unwrap();
    assert_eq!(inspect(&dir.0).unwrap(), expected);
    let library = dir.0.join(trial::DATA).join(DBS[1].0);
    let db = Connection::open(&library).unwrap();
    db.execute("INSERT INTO review VALUES('one','example','{}')", [])
        .unwrap();
    drop(db);
    assert_ne!(inspect(&dir.0).unwrap(), expected);
    assert!(backup.join(DBS[1].0).exists());
    restore(&dir.0, &backup).unwrap();
    assert_eq!(inspect(&dir.0).unwrap(), expected);
    assert!(backup.join("失败现场").join(DBS[1].0).exists());
    let repo = dir.0.join(trial::ZONE).join(trial::SEED);
    gitops::must(&repo, &["branch", "试-Codex-更新期间"], None).unwrap();
    assert_ne!(inspect(&dir.0).unwrap(), expected);
}
#[test]
fn 活动任务未落实写入扫描和坏设置均会挡住交接() {
    let dir = init();
    let home = &dir.0;
    let data = home.join(trial::DATA);
    let db = Connection::open(data.join(DBS[0].0)).unwrap();
    db.execute(
        "INSERT INTO tasks VALUES('t','p','{\"state\":\"run\"}')",
        [],
    )
    .unwrap();
    assert!(inspect(home).is_err());
    db.execute("UPDATE tasks SET record='{\"state\":\"done\"}'", [])
        .unwrap();
    db.execute(
        "INSERT INTO operations (request,state) VALUES ('x','pending')",
        [],
    )
    .unwrap();
    assert!(inspect(home).is_err());
    db.execute("UPDATE operations SET state='complete'", [])
        .unwrap();
    drop(db);
    assert!(inspect(home).is_ok());
    let lib = Connection::open(data.join(DBS[1].0)).unwrap();
    lib.execute(
        "INSERT OR REPLACE INTO kv VALUES('scan','{\"state\":\"running\"}')",
        [],
    )
    .unwrap();
    assert!(inspect(home).is_err());
    lib.execute("UPDATE kv SET v='{\"state\":\"idle\"}' WHERE k='scan'", [])
        .unwrap();
    drop(lib);
    assert!(inspect(home).is_ok());
    fs::write(home.join("设置.json"), "{").unwrap();
    assert!(inspect(home).is_err());
}
