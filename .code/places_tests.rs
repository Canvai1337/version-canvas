use super::*;
use crate::gitops::tests::Dir;
fn lab() -> (Dir, PathBuf, PathBuf) {
    let tmp = Dir::plain();
    let home = tmp.0.join("空白便携版");
    let project = home.join(ORIGINALS).join("含 空格").join("画稿");
    fs::create_dir_all(home.join(trial::DATA)).unwrap();
    fs::create_dir_all(&project).unwrap();
    (tmp, home, project)
}
#[test]
fn 导入先预览保留离线并且不继承写权限() {
    let (_tmp, home, p) = lab();
    let gone = p.with_file_name("离线项目");
    let legacy = home.join(ORIGINALS).join("旧版");
    fs::create_dir_all(&legacy).unwrap();
    let txt = format!(
        "\u{feff}# 旧目录\n{}\n{}\n{}\n",
        p.display(),
        p.display(),
        gone.display()
    );
    fs::write(legacy.join("扫描目录.txt"), &txt).unwrap();
    fs::write(
        legacy.join("设置.json"),
        json!({"auto":[p],"dir":"old","copied":{"project":123}}).to_string(),
    )
    .unwrap();
    let base = Registry::default();
    let plan = legacy_files(&home, &legacy, [1, 6, 3, 0], &base).unwrap();
    assert_eq!(plan.next.scopes.len(), 2);
    assert!(plan.next.scopes.iter().all(|s| !s.git));
    assert_eq!(
        plan.next
            .scopes
            .iter()
            .filter(|s| s.identity.is_none())
            .count(),
        1
    );
    assert_eq!(
        plan.next.history[0].settings.as_ref().unwrap().copied.len(),
        1
    );
    assert!(!home.join(trial::DATA).join(LIST).exists());
    assert_eq!(
        fs::read_to_string(legacy.join("扫描目录.txt")).unwrap(),
        txt
    );
    assert!(!p.join(".git").exists());
    for version in [[2, 0, 2, 0], [1, 0, 0, 0], [1, 6, 2, 0]] {
        assert!(legacy_files(&home, &legacy, version, &base).is_err())
    }
    persist(&home, &plan.next).unwrap();
    let stored = read(&home).unwrap();
    assert!(legacy_files(&home, &legacy, [1, 6, 3, 0], &stored).is_err());
    fs::write(legacy.join("设置.json"), "{").unwrap();
    assert!(legacy_files(&home, &legacy, [1, 6, 3, 0], &base).is_err());
    assert_eq!(fs::read(legacy.join("设置.json")).unwrap(), b"{");
}
#[test]
fn 目录同名不会串项目位置被替换后无法沿用原授权() {
    let (_tmp, home, one) = lab();
    let two = home.join(ORIGINALS).join("另一个/画稿");
    fs::create_dir_all(&two).unwrap();
    let mut registry = Registry::default();
    let a = registry.add(&home, &one, false, false).unwrap();
    let b = registry.add(&home, &two, false, false).unwrap();
    assert_ne!(a, b);
    assert!(registry.add(&home, &home, false, false).is_err());
    assert!(registry
        .add(
            &home,
            &home.join(ORIGINALS).join("../开发数据"),
            false,
            true
        )
        .is_err());
    assert!(registry.resolve(&format!("{a}/../{b}/文档.md")).is_err());
    assert_eq!(registry.resolve(&a).unwrap().0, one);
    fs::rename(&one, one.with_file_name("原位置")).unwrap();
    fs::create_dir(&one).unwrap();
    assert!(registry.resolve(&a).is_err());
    assert_eq!(registry.resolve(&b).unwrap().0, two);
}
#[test]
fn 损坏的新清单不按空白处理也不覆盖() {
    let (_tmp, home, _) = lab();
    let file = home.join(trial::DATA).join(LIST);
    fs::write(&file, b"{").unwrap();
    assert!(read(&home).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"{");
}
