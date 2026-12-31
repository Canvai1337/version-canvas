use super::*;

#[test]
fn 独立编号不等于版本_显式版本和备份可核对() {
    for name in ["项目-1", "项目-12", "项目-2025", "作品2", "作品3.5", "目录v", "Dev1"] {
        assert_eq!(family(name), name.to_lowercase());
    }
    for name in ["手册_v2", "手册V2.1", "手册 版本3", "手册-副本", "手册 备份-01"] {
        assert_eq!(family(name), "手册");
    }
    assert_ne!(family("手册-1_副本"), family("手册-2_副本"));
}

#[test]
fn 同名目录很多时仍为其他系列保留核对位置_超出本页明确标记() {
    let mut dirs = BTreeMap::new();
    for i in 0..30 {
        let title = if i < 28 { "图册" } else { "资料" };
        dirs.insert(format!("位置{i}/{title}"), json!({"name":title, "files":[]}));
    }
    let catalog = Catalog::build(dirs, vec![], vec![]);
    assert_eq!(catalog.suggestions.len(), 300);
    assert!(catalog.truncated);
    let mut pairs = BTreeSet::new();
    for item in &catalog.suggestions {
        let a = txt(item, "left");
        let b = txt(item, "right");
        assert_ne!(a, b);
        assert!(pairs.insert(pair(a, b)));
    }
    assert!(catalog.suggestions.iter().any(|s| catalog.projects[txt(s, "left")]["name"] == "资料"));
}
