use super::*;
use crate::gitops::tests::Dir;

fn environment() -> (Dir, Library) {
    let t = Dir::plain();
    fs::create_dir(t.0.join(crate::trial::DATA)).unwrap();
    samples::create(&t.0.join(samples::LIB)).unwrap();
    let l = Library::open(&t.0).unwrap();
    (t, l)
}
fn run(l: &mut Library) -> V {
    let roots = l.roots();
    l.call(&json!({"action":"discover","roots":roots}), false)
        .unwrap();
    while l.step().unwrap() {}
    l.call(&json!({"action":"library"}), false).unwrap()
}
fn find<'a>(c: &'a V, name: &str) -> &'a V {
    list(&c["projects"]).find(|v| v["name"] == name).unwrap()
}
fn files(dir: &Path, root: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, root, out)
        } else {
            out.insert(p.strip_prefix(root).unwrap().to_owned(), fs::read(&p).unwrap());
        }
    }
}
#[test]
fn 同仓只列两个根与独立嵌套项目且原件字节不变() {
    let (_t, mut l) = environment();
    let mut original = BTreeMap::new();
    files(&l.root, &l.root, &mut original);
    let data = run(&mut l);
    let p = find(&data, "松林手记");
    assert_eq!(names(&p["locations"]).len(), 2);
    assert_eq!(p["count"], 4);
    let git_detail = l
        .call(&json!({"action":"detail","project":p["id"]}), false)
        .unwrap();
    assert!(git_detail["locations"].to_string().contains("试-Codex-松林检索"));
    assert_eq!(p["git"], true);
    assert_eq!(find(&data, "临摹工具")["git"], true);
    assert_eq!(list(&data["projects"]).filter(|p| p["name"] == "方案").count(), 2);
    assert_eq!(data["shared"].as_array().unwrap().len(), 1);
    let hint = l
        .call(
            &json!({"action":"assetUsage","digest":data["shared"][0]["digest"]}),
            false,
        )
        .unwrap();
    assert_eq!(hint["items"][0]["projects"].as_array().unwrap().len(), 2);
    let details = l
        .call(
            &json!({"action":"detail","project":find(&data,"风铃少女")["id"]}),
            false,
        )
        .unwrap();
    assert!(list(&details["history"]).any(|f| f["level"] == "C" && f["name"] == "角色.moc3"));
    assert_eq!(run(&mut l)["projects"], data["projects"]);
    let mut current = BTreeMap::new();
    files(&l.root, &l.root, &mut current);
    assert_eq!(original, current);
}
#[test]
fn 断点恢复和取消不破坏已发布索引() {
    let (t, mut l) = environment();
    let data = run(&mut l);
    let q = json!({"action":"discover","roots":l.roots()});
    l.call(&q, true).unwrap();
    assert!(l.step().unwrap());
    let pos = l.state()["visited"].clone();
    drop(l);
    let mut l = Library::open(&t.0).unwrap();
    assert_eq!(l.state()["state"], "paused");
    assert_eq!(l.state()["visited"], pos);
    l.call(&json!({"action":"resumeScan"}), true).unwrap();
    l.call(&json!({"action":"pauseScan"}), true).unwrap();
    l.call(&json!({"action":"cancelScan"}), true).unwrap();
    let old = l.call(&json!({"action":"library"}), false).unwrap();
    assert_eq!(data["projects"], old["projects"]);
    l.call(&q, true).unwrap();
    while l.step().unwrap() {}
    assert_eq!(l.state()["state"], "done");
}
#[test]
fn 手工归组拆分和忽略跨重启不覆盖() {
    let (t, mut l) = environment();
    let c = run(&mut l);
    let a = &find(&c, "岛屿来信")["id"];
    let b = &find(&c, "岛屿来信_导出")["id"];
    let q = json!({"action":"organize","op":"merge","project":a,"other":b});
    assert!(l.call(&q, false).is_err());
    let merged = l.call(&q, true).unwrap();
    assert_eq!(find(&merged, "岛屿来信")["id"], *a);
    let a1 = json!({"action":"organize","op":"rename","project":a,"name":"海岛计划"});
    l.call(&a1, true).unwrap();
    let suggestion =
        json!({"action":"suggest","project":a,"note":"材料尚需确认","requestId":"suggestion-one"});
    l.call(&suggestion, false).unwrap();
    l.call(&suggestion, false).unwrap();
    drop(l);
    let mut l = Library::open(&t.0).unwrap();
    let c = run(&mut l);
    assert_eq!(find(&c, "海岛计划")["locations"].as_array().unwrap().len(), 2);
    assert_eq!(c["notes"].as_array().unwrap().len(), 1);
    assert_eq!(c["notes"][0]["source"], "suggestion");
    let split = l
        .call(
            &json!({"action":"organize","op":"split","location":"下载区/岛屿来信_导出","project":a}),
            true,
        )
        .unwrap();
    let child = &find(&split, "岛屿来信_导出")["id"];
    let hide = json!({"action":"organize","op":"ignore","project":child});
    l.call(&hide, true).unwrap();
    let rescan = run(&mut l);
    let hidden = find(&rescan, "岛屿来信_导出");
    assert_eq!(hidden["ignored"], true);
    assert_eq!(hidden["locked"], true);
    let restore = l
        .call(&json!({"action":"organize","op":"restore","project":child}), true)
        .unwrap();
    assert_eq!(find(&restore, "岛屿来信_导出")["ignored"], false);
}
#[test]
fn 拒绝越界并保留部分扫描前的跨盘关系() {
    let (_t, mut l) = environment();
    for root in ["..", "工作盘/../下载区", r"C:\", "不存在", ""] {
        assert!(l
            .call(&json!({"action":"discover","roots":[root]}), false)
            .is_err());
    }
    let c = run(&mut l);
    let id = &find(&c, "松林手记")["id"];
    l.call(&json!({"action":"discover","roots":["旧档盘"]}), false)
        .unwrap();
    while l.step().unwrap() {}
    let small = l.call(&json!({"action":"detail","project":id}), false).unwrap();
    assert_eq!(small["locations"].as_array().unwrap().len(), 2);
    assert_eq!(small["project"]["level"], "C");
    assert_eq!(find(&run(&mut l), "松林手记")["level"], "A");
    let h = l
        .call(&json!({"action":"watchLibrary","roots":["工作盘"]}), true)
        .unwrap();
    assert_eq!(h["watched"], json!(["工作盘"]));
    l.next = Instant::now();
    l.tick();
    assert_eq!(l.state()["selected"], json!(["工作盘"]));
}
#[test]
fn 模拟跨位置和文件失联不误删历史() {
    let (_t, mut l) = environment();
    let c = run(&mut l);
    let p = find(&c, "南岸展厅");
    // 只在这次临时样本目录内测试已知文件改名。
    let dir = l.root.join("工作盘/南岸展厅");
    fs::rename(dir.join("南岸展厅_初稿.skp"), dir.join("展厅_另存.skp")).unwrap();
    let new = run(&mut l);
    assert_eq!(find(&new, "南岸展厅")["hasMissingRefs"], true);
    let detail = l
        .call(&json!({"action":"detail","project":p["id"]}), true)
        .unwrap();
    assert!(list(&detail["history"]).any(|f| f["name"] == "南岸展厅_初稿.skp" && f["missing"] == true));
    assert!(list(&detail["history"]).any(|f| f["name"] == "展厅_另存.skp" && f["missing"] == false));
    fs::rename(&dir, l.root.join("旧档盘/新展厅")).unwrap();
    let new = run(&mut l);
    assert_eq!(find(&new, "南岸展厅")["missing"], true);
}
#[test]
fn 百项目隔离扫描与重扫() {
    let d = Dir::plain();
    fs::create_dir(d.0.join(crate::trial::DATA)).unwrap();
    for n in 0..120 {
        let dir = d.0.join(samples::LIB).join(format!("卷{}/案例{:03}组", n % 3, n));
        fs::create_dir_all(&dir).unwrap();
        for i in 0..8 {
            fs::write(dir.join(format!("草稿-v{i}.md")), format!("第{n}项的第{i}份")).unwrap()
        }
    }
    let mut l = Library::open(&d.0).unwrap();
    let t = Instant::now();
    let first = run(&mut l);
    let a = t.elapsed();
    let t = Instant::now();
    let second = run(&mut l);
    let b = t.elapsed();
    assert_eq!(first["projects"].as_array().unwrap().len(), 120);
    assert_eq!(first["projects"], second["projects"]);
    assert_eq!(first["scan"]["visited"], 123);
    println!("120 个模拟项目 / 960 文件，首次 {a:?}，复扫 {b:?}，不含 UI 与节流等待");
}
