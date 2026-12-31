use super::*;
use crate::gitops::tests::Dir;

fn sample() -> (Dir, PathBuf, Registry) {
    let dir = Dir::plain();
    let home = dir.0.join("位置回归");
    fs::create_dir_all(home.join(trial::DATA)).unwrap();
    let path = home.join(ORIGINALS).join("第一册");
    fs::create_dir_all(&path).unwrap();
    let mut original = Registry::default();
    original.add(&home, &path, false, false).unwrap();
    let _catalog = crate::library::Library::open(&home).unwrap();
    (dir, home, original)
}
fn db(home: &Path) -> Connection {
    Connection::open(home.join(trial::DATA).join("项目库.sqlite3")).unwrap()
}
fn save(home: &Path, r: &Registry) {
    db(home).execute("INSERT INTO kv VALUES('scopeRecovery', ?)", [serde_json::to_string(r).unwrap()]).unwrap();
}

#[test]
fn 全新空库可以启动_已登记清单丢失仅确认后新建_旧授权不随位置恢复() {
    let (_dir, home, mut original) = sample();
    let file = home.join(trial::DATA).join(LIST);
    verify(&home, &read(&home).unwrap()).unwrap();
    original.grants.insert("test".into(), "prior".into());
    original.scopes[0].git = true;
    original.history.push(Legacy {
        source: home.join(ORIGINALS).join("旧版"), version: "1.6.3".into(),
        fingerprint: "demo".into(), settings: Some(Settings::default()), imported: 1,
    });
    save(&home, &original);
    assert!(verify(&home, &read(&home).unwrap()).is_err());
    let preview = plan(&home).unwrap();
    assert!(!file.exists());
    assert_eq!(preview.rows[0]["online"], true);
    assert_eq!(restore(&home, &preview).unwrap(), None);
    let restored = read(&home).unwrap();
    assert_eq!(restored.scopes[0].identity, original.scopes[0].identity);
    assert!(!restored.scopes[0].git);
    assert!(restored.grants.is_empty() && restored.bindings.is_empty());
    assert!(restored.history[0].settings.is_none());
    assert!(restore(&home, &preview).is_err());
    assert!(plan(&home).is_err());
}

#[test]
fn 旧索引缺清单时不能用同名新目录猜回位置() {
    let (_dir, home, r) = sample();
    db(&home).execute("INSERT INTO locations VALUES('第一册','{}')", []).unwrap();
    assert!(verify(&home, &Registry::default()).is_err());
    assert!(plan(&home).err().unwrap().contains("没有足够"));
    assert!(!home.join(trial::DATA).join(LIST).exists());
    persist(&home, &r).unwrap();
    verify(&home, &read(&home).unwrap()).unwrap();
}

#[test]
fn 原目录在核对后换成同名新目录则拒绝_离线恢复仍保留原身份() {
    let (_dir, home, original) = sample();
    save(&home, &original);
    let old = &original.scopes[0].path;
    let file = home.join(trial::DATA).join(LIST);
    fs::write(&file, b"bad-json").unwrap();
    let preview = plan(&home).unwrap();
    fs::rename(old, old.with_file_name("保留的第一册")).unwrap();
    fs::create_dir(old).unwrap();
    assert!(restore(&home, &preview).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"bad-json");
    let other = plan(&home).unwrap();
    assert_eq!(other.rows[0]["online"], false);
    let backup = restore(&home, &other).unwrap().unwrap();
    assert_eq!(fs::read(home.join(trial::DATA).join(backup)).unwrap(), b"bad-json");
    assert!(read(&home).unwrap().resolve("第一册").is_err());
}

#[test]
fn 有效格式但位置被替换的清单也需要核对() {
    let (_dir, home, mut r) = sample();
    save(&home, &r);
    r.scopes[0].path = home.join(ORIGINALS).join("另一册");
    persist(&home, &r).unwrap();
    assert!(verify(&home, &read(&home).unwrap()).is_err());
    let preview = plan(&home).unwrap();
    assert_ne!(preview.rows[0]["path"], json!(r.scopes[0].path));
    let file = home.join(trial::DATA).join(LIST);
    fs::write(&file, b"more").unwrap();
    assert_eq!(restore(&home, &preview).unwrap_err(), CHANGED);
    assert_eq!(fs::read(&file).unwrap(), b"more");
}
