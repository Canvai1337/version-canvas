use super::*;
use crate::gitops::tests::Dir;
#[test]
fn 正式首次使用只创建本代空数据和系列标识() {
    let dir = Dir::plain();
    let exe = dir.0.join("version-canvas.exe");
    initialize_public(&dir.0, &exe).unwrap();
    let db = dir.0.join("本机数据");
    assert!(match_marker(&db.join("程序系列"), FAMILY));
    assert_eq!(fs::read_dir(&db).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    fs::write(db.join("一个已有设置"), "保持").unwrap();
    initialize_public(&dir.0, &exe).unwrap();
    assert_eq!(fs::read_to_string(db.join("一个已有设置")).unwrap(), "保持");
    fs::write(db.join("程序系列"), "other").unwrap();
    assert!(initialize_public(&dir.0, &exe).is_err());
    assert_eq!(fs::read_to_string(db.join("程序系列")).unwrap(), "other");
}
#[test]
fn 不直接接管旧软件目录试用标记或不明配置() {
    for file in [
        "隔离试用.txt",
        "版本画布.exe",
        "扫描目录.txt",
        "设置.json",
        "独立工作树",
        "本机备份库",
        "本机数据",
    ] {
        let dir = Dir::plain();
        let exe = dir.0.join("version-canvas.exe");
        fs::write(dir.0.join(file), "原内容").unwrap();
        assert!(initialize_public(&dir.0, &exe).is_err(), "{file}");
        assert_eq!(fs::read_to_string(dir.0.join(file)).unwrap(), "原内容");
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }
    let dir = Dir::plain();
    assert!(initialize_public(&dir.0, &dir.0.join("old.exe")).is_err());
}
