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
fn 同名目录再多也不配对_明确版本只关联同父目录下的原名() {
    let mut dirs = BTreeMap::new();
    for i in 0..500 {
        dirs.insert(format!("位置{i}/图册"), json!({"name":"图册","files":[]}));
    }
    for (dir, name) in [("位置0","图册_副本"),("位置0","图册_v2"),("独立盘","图册_v3")] {
        dirs.insert(format!("{dir}/{name}"),json!({"name":name,"files":[]}));
    }
    let c = Catalog::build(dirs.clone(), vec![], vec![]);
    assert_eq!(c.projects.len(), 503);
    assert_eq!(c.suggestions.len(), 2);
    assert!(!c.truncated);
    let first = &c.suggestions[0];
    for v in &c.suggestions {
        assert_eq!(c.projects[txt(v,"left")]["locations"][0], "位置0/图册");
    }
    let edit = json!({"op":"dismiss","project":first["left"],"other":first["right"]});
    let pinned = Catalog::build(dirs, vec![edit], vec![]);
    assert!(!pinned.suggestions.iter().any(|v| v["id"]==first["id"]));
}
#[test]
fn 仓内同名子工程或跨类型文件夹不猜测归属() {
    let mut dirs = BTreeMap::new();
    dirs.insert("盘/主仓".into(), json!({"git":"盘/主仓/.git","gitMarker":true,"files":[],"name":"主仓"}));
    for (dir,name,kind) in [("盘/主仓","样本","软件"),("盘/主仓","样本_v2","软件"),("盘","图片","图片"),("盘","图片副本","软件")] {
        dirs.insert(format!("{dir}/{name}"),json!({"name":name,"kind":kind,"files":[{"role":"工程入口"}]}));
    }
    let c = Catalog::build(dirs,vec![],vec![]);
    assert_eq!(c.projects.len(),5);
    assert!(c.suggestions.is_empty());
}
