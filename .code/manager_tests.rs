//! 首页摘要只要当前建议。历史记录、普通备注和离线目录不能弄错待办归属。
use super::*;
use crate::gitops::tests::Dir;

#[test]
fn 首页与详情均保留百条以前未答复的建议_外部批查不附带正文() {
    let dir = Dir::plain();
    let root = dir.0.join("管理");
    std::fs::create_dir(&root).unwrap();
    let p = trial::bootstrap(&root).unwrap();
    let book = Ledger::open(root, &dir.0.join("test.sqlite3")).unwrap();
    let decision = |scope: &str, kind: &str, ui: bool| {
        book.call(&json!({"path":p, "requestId":uid(), "action":"decision", "scope":scope,
            "note":"模拟决定", "kind":kind}), ui).unwrap()["id"].clone()
    };
    decision("封面", "hold", false);
    let latest = decision("封面", "alternative", false);
    decision("标题", "continue", false);
    decision("标题", "hold", true);
    for _ in 0..101 {
        decision("封面", "note", true);
    }
    let q = json!({"action":"batch", "paths":[p, dir.0], "queue":true});
    let external = book.call(&q, false).unwrap();
    assert!(external["items"][0].get("decisions").is_none());
    let batch = book.call(&q, true).unwrap();
    assert!(batch["items"][1].get("decisions").is_none());
    assert_eq!(batch["items"][0]["decisions"].as_array().unwrap().len(), 1);
    assert_eq!(batch["items"][0]["decisions"][0]["id"], latest);
    let status = json!({"action":"status", "path":p});
    let full = book.call(&status, true).unwrap();
    assert_eq!(full["decisions"][100]["id"], latest);
    assert_eq!(full["decisions"][100]["pending"], true);
    assert_eq!(book.call(&status, false).unwrap()["decisions"].as_array().unwrap().len(), 100);
    decision("封面", "hold", true);
    assert_eq!(book.call(&q, true).unwrap()["items"][0]["decisions"], json!([]));
    assert_eq!(book.call(&status, true).unwrap()["decisions"].as_array().unwrap().len(), 100);
}
