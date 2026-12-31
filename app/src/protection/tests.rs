use super::*;
use crate::gitops::tests::Dir;
struct Lab {
    c: Center,
    l: Library,
    d: Dir,
}
impl Lab {
    fn new() -> Self {
        let d = Dir::plain();
        let data = d.0.join(crate::trial::DATA);
        fs::create_dir(&data).unwrap();
        samples::create(&d.0.join(samples::LIB)).unwrap();
        let mut l = Library::open(&d.0).unwrap();
        let roots = l.call(&json!({"action":"library"}), false).unwrap()["roots"].clone();
        l.call(&json!({"action":"discover","roots":roots}), false)
            .unwrap();
        l.complete_test_scan();
        let c = Center::open(&d.0).unwrap();
        Self { c, l, d }
    }
    fn send(&mut self, mut q: V) -> Res<V> {
        if q.get("requestId").is_none() {
            q["requestId"] = json!(uid())
        }
        self.c.call(&mut self.l, &q, true)
    }
    fn ui(&mut self, q: V) -> V {
        self.send(q).unwrap()
    }
    fn project(&mut self, name: &str) -> String {
        let s = self.ui(json!({"action":"protection"}));
        let id = list(&s["projects"]).find(|p| p["name"] == name).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        id
    }
    fn plan(&mut self, id: &str, policy: &str) -> V {
        self.ui(json!({"action":"planBackup","project":id,"policy":policy}))
    }
    fn save(&mut self, id: &str, plan: &V) -> V {
        self.ui(json!({"action":"backup","project":id,"ticket":plan["ticket"]}))
    }
    fn snapshot(&mut self, id: &str, mode: &str) -> V {
        let plan = self.plan(id, mode);
        self.save(id, &plan)["snapshot"].clone()
    }
}
#[test]
fn 工程跨目录去重与脱离源目录恢复() {
    let mut l = Lab::new();
    let id = l.project("岛屿来信");
    let arch = l.project("南岸展厅");
    let b = l.plan(&id, "B");
    let c = l.plan(&id, "C");
    assert_eq!(b["issues"], 0, "{}", b["files"]);
    assert!(total(&c, "count").unwrap() > total(&b, "count").unwrap());
    assert!(total(&b, "logical").unwrap() > 21 * M);
    let snap = l.save(&id, &b)["snapshot"].clone();
    let dup = l.plan(&id, "B");
    assert_eq!(dup["added"], 0);
    assert_eq!(l.save(&id, &dup)["snapshot"], snap);
    let a = l.plan(&arch, "C");
    assert!(total(&a, "added").unwrap() < total(&a, "logical").unwrap());
    let _ = l.save(&arch, &a);
    let receipt = l.ui(json!({"action":"verifyBackup","snapshot":snap}));
    assert_eq!(receipt["count"], b["count"]);
    let before = l.d.0.join(samples::LIB);
    let offline = l.d.0.join("测试原件离线");
    fs::rename(&before, &offline).unwrap();
    let restore = json!({"action":"restoreBackup","snapshot":snap,"requestId":uid()});
    let report = l.ui(restore.clone());
    assert_eq!(report, l.ui(restore));
    let out = PathBuf::from(text(&report, "path"));
    for f in included(&b) {
        let path = text(f, "path");
        assert_eq!(
            fs::read(offline.join(path)).unwrap(),
            fs::read(out.join(path)).unwrap()
        )
    }
    assert_ne!(
        report["path"],
        l.ui(json!({"action":"restoreBackup","snapshot":snap}))["path"]
    );
}

#[test]
fn 账本独立副本和带标签备份引用可重开() {
    let mut l = Lab::new();
    let root = l.d.0.join(trial::ZONE);
    fs::create_dir(&root).unwrap();
    let p = trial::bootstrap(&root).unwrap();
    let db = l.d.0.join(trial::DATA).join("项目.sqlite3");
    let book = crate::ledger::Ledger::open(root.clone(), &db).unwrap();
    book.check(&p).unwrap();
    gitops::must(&p, &["update-ref", "refs/canvas/auto/1", "HEAD"], None).unwrap();
    gitops::must(&p, &["update-ref", "refs/dot/backup/试用", "HEAD"], None).unwrap();
    let id = l.snapshot("canvas", "B");
    drop(book);
    fs::rename(&root, l.d.0.join("原仓离线")).unwrap();
    fs::rename(&db, l.d.0.join("旧库离线")).unwrap();
    let res = l.ui(json!({"action":"restoreBackup","snapshot":id}));
    let output = Path::new(text(&res, "path"));
    let dest = output.join("星屿便签");
    assert_eq!(gitops::line(&dest, &["rev-list", "--count", "HEAD"]), "2");
    for key in [
        "refs/tags/稳定起点",
        "refs/heads/试-Codex-周末清单",
        "refs/canvas/auto/1",
        "refs/dot/backup/试用",
    ] {
        assert_eq!(
            gitops::line(&dest, &["rev-parse", key]),
            gitops::line(&dest, &["rev-parse", "HEAD"])
        );
    }
    let restored = Connection::open_with_flags(
        output.join("档案/项目.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert_eq!(
        restored
            .query_row("SELECT count(*) FROM scans", [], |r| r.get::<_, u64>(0))
            .unwrap(),
        1
    );
}
#[test]
fn 缺件保留可用文件但不能把回读标成全部齐备() {
    let mut l = Lab::new();
    let id = l.project("风铃少女");
    let plan =
        l.c.call(
            &mut l.l,
            &json!({"action":"planBackup","project":id,"policy":"C"}),
            false,
        )
        .unwrap();
    assert_ne!(plan["issues"], 0);
    assert_eq!(plan["allowed"], false);
    assert_eq!(plan["canSavePartial"], true);
    let mut cmd = json!({"action":"backup","project":id,"ticket":plan["ticket"],"requestId":uid()});
    assert!(l.c.call(&mut l.l, &cmd, false).is_err());
    cmd["allowPartial"] = json!(true);
    let v = l.c.call(&mut l.l, &cmd, false).unwrap();
    let dest = l.ui(json!({"action":"restoreBackup","snapshot":v["snapshot"]}));
    assert_ne!(dest["issues"], 0);
    let view = l.ui(json!({"action":"protection","project":id}));
    assert_eq!(view["history"][0]["state"], "partial");
    assert!(!text(&view["history"][0], "restored").is_empty());
    assert_eq!(
        list(&view["projects"]).find(|p| p["id"] == id).unwrap()["state"],
        "partial"
    );
}
#[test]
fn 预算与旧清单禁止越权写入() {
    let mut l = Lab::new();
    let id = l.project("岛屿来信");
    let config =
        json!({"action":"configureBackup","project":id,"total":48*M,"limit":M,"reserve":2*M,"policy":"C"});
    assert!(l.c.call(&mut l.l, &config, false).is_err());
    l.ui(config);
    let refused = l.plan(&id, "C");
    assert_eq!(refused["allowed"], false);
    assert_eq!(vault::usage(&l.c.root).unwrap(), 0);
    let id = l.project("南岸展厅");
    let t = l.plan(&id, "B");
    fs::write(
        l.d.0
            .join(samples::LIB)
            .join("工作盘/南岸展厅/南岸展厅_方案二.skp"),
        "已变化",
    )
    .unwrap();
    assert!(l
        .send(json!({"action":"backup","project":id,"ticket":t["ticket"]}))
        .is_err());
    assert!(l.c.history("").unwrap().is_empty());
}
#[test]
fn 损坏与错盘阻止假恢复() {
    let mut l = Lab::new();
    let id = l.project("南岸展厅");
    let snap = l.snapshot(&id, "C");
    let body = l.c.manifest(snap.as_str().unwrap()).unwrap();
    let hash = text(included(&body).next().unwrap(), "hash");
    let target = l.c.root.join("objects").join(&hash[..2]).join(hash);
    fs::write(&target, "故障注入").unwrap();
    assert!(l.send(json!({"action":"restoreBackup","snapshot":snap})).is_err());
    assert!(!l.d.0.join(EXTRACT).exists());
    assert_eq!(l.c.history(&id).unwrap()[0]["state"], "damaged");
    fs::rename(&l.c.root, l.d.0.join("原模拟备份盘")).unwrap();
    fs::create_dir(&l.c.root).unwrap();
    vault::init(&l.c.root).unwrap();
    let center = l.ui(json!({"action":"protection"}));
    assert_eq!(center["online"], false);
    assert!(l
        .send(json!({"action":"planBackup","project":id,"policy":"B"}))
        .is_err());
}

#[test]
fn 清单可独立重建与恢复两个阶段() {
    let mut l = Lab::new();
    let id = l.project("南岸展厅");
    let path = "工作盘/南岸展厅/南岸展厅_方案二.skp";
    let original = l.d.0.join(samples::LIB).join(path);
    let first = fs::read(&original).unwrap();
    let a = l.snapshot(&id, "B");
    fs::write(&original, "后续工程样本").unwrap();
    let b = l.snapshot(&id, "B");
    assert_ne!(a, b);
    drop(l.c);
    // 把演练数据库作为失联资料保留，只用对象及清单重建目录索引。
    let data = l.d.0.join(crate::trial::DATA);
    fs::rename(data.join("保护记录.sqlite3"), data.join("旧记录-离线.sqlite3")).unwrap();
    fs::rename(l.d.0.join(samples::LIB), l.d.0.join("原始位置-离线")).unwrap();
    l.c = Center::open(&l.d.0).unwrap();
    let hist = l.c.history(&id).unwrap();
    assert_eq!(hist.len(), 2);
    assert_eq!(hist[0]["id"], b);
    let r1 = l.ui(json!({"action":"restoreBackup","snapshot":a}));
    let r2 = l.ui(json!({"action":"restoreBackup","snapshot":b}));
    assert_eq!(fs::read(Path::new(text(&r1, "path")).join(path)).unwrap(), first);
    assert_eq!(
        fs::read_to_string(Path::new(text(&r2, "path")).join(path)).unwrap(),
        "后续工程样本"
    );
}
#[test]
fn 拒绝跨界和清单篡改() {
    let mut l = Lab::new();
    let id = l.project("南岸展厅");
    let s = l.snapshot(&id, "B");
    let ident = s.as_str().unwrap();
    let p = l.c.root.join("manifests").join(format!("{ident}.json"));
    let mut raw: V = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
    raw["logical"] = json!(0);
    let changed = serde_json::to_vec(&raw).unwrap();
    let hash = sha(&changed);
    write_once(&l.c.root.join("manifests").join(format!("{hash}.json")), &changed).unwrap();
    assert!(l.c.manifest(&hash).is_err());
    fs::write(&p, &changed).unwrap();
    assert!(l.send(json!({"action":"restoreBackup","snapshot":s})).is_err());
    assert!(l
        .send(json!({"action":"restoreBackup","snapshot":"../x"}))
        .is_err());
    assert!(!l.d.0.join(EXTRACT).exists());
}
#[test]
fn 备份请求重放不创建多份且新预算撤销旧预览() {
    let mut l = Lab::new();
    let id = l.project("南岸展厅");
    let b = l.plan(&id, "B");
    let q = json!({"action":"backup","project":id,"ticket":b["ticket"],"requestId":uid()});
    let result = l.ui(q.clone());
    assert_eq!(l.ui(q.clone()), result);
    let mut changed = q;
    changed["ticket"] = json!("另一个票据");
    assert!(l.send(changed).is_err());
    let old = l.plan(&id, "C");
    l.ui(json!({"action":"configureBackup","project":id,"policy":"B","limit":M,"total":8*M,"reserve":M}));
    assert!(l
        .send(json!({"action":"backup","project":id,"ticket":old["ticket"]}))
        .is_err());
    assert_eq!(l.c.history(&id).unwrap().len(), 1);
}
