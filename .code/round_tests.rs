//! 使用练习仓和隔离账本，覆盖同一任务跨轮、同一会话多项任务和历史调用格式。
use super::*;
use crate::gitops::tests::Dir;

fn exercise(body: impl FnOnce(&dyn Fn(V, bool) -> Res<V>)) {
    let dir = Dir::plain();
    let root = dir.0.join("回报测试");
    std::fs::create_dir(&root).unwrap();
    let p = trial::bootstrap(&root).unwrap();
    let book = Ledger::open(root, &dir.0.join("task.sqlite3")).unwrap();
    body(&|mut q: V, ui| {
        q["path"] = json!(p);
        q["requestId"] = json!(uid());
        book.call(&q, ui)
    });
}

#[test]
fn 有编号的等待状态不被无编号开工覆盖_重放不改变轮序() {
    exercise(|send| {
        let first = json!({"action":"start","ai":"Dot","session":"s","turn":"a","title":"初次"});
        let id = send(first.clone(), false).unwrap()["task"].clone();
        let read = || send(json!({"action":"task","task":id}), false).unwrap();
        send(json!({"action":"finish","task":id,"state":"ask"}), false).unwrap();
        assert!(send(json!({"action":"start","session":"s","ai":"Dot","title":"迟到"}), false).is_err());
        assert_eq!(read()["state"], "ask");
        assert!(send(json!({"action":"finish","session":"s","ai":"Dot","state":"done"}), false).is_err());
        send(json!({"action":"start","session":"s","turn":"b","ai":"Dot","title":"继续"}), false).unwrap();
        let current = read();
        assert_eq!(current["round"], 2);
        assert_eq!(send(first, false).unwrap()["existing"], true);
        for (ui, round) in [(true, 1), (false, 2)] {
            let old = json!({"action":"finish","task":id,"state":"done","round":round});
            assert!(send(old, ui).unwrap_err().contains("STALE_TURN"));
        }
        assert_eq!(read(), current);
        send(json!({"action":"finish","task":id,"turn":"b","state":"ask"}), false).unwrap();
        send(json!({"action":"finish","task":id,"round":2,"state":"stop"}), true).unwrap();
        assert_eq!(read()["state"], "stop");
    });
}

#[test]
fn 同一会话多份无轮次任务需要明确任务号() {
    exercise(|send| {
        let mut ids = vec![];
        for name in ["甲.md", "乙.md"] {
            let q = json!({"action":"start","session":"s","ai":"Codex","files":[name],"title":"分项"});
            ids.push(send(q, false).unwrap()["task"].clone());
        }
        let finish = json!({"action":"finish","session":"s","ai":"Codex","state":"ask"});
        assert!(send(finish.clone(), false).unwrap_err().contains("STALE_TURN"));
        for id in &ids {
            let t = send(json!({"action":"task","task":id}), false).unwrap();
            assert_eq!(t["state"], "run");
        }
        send(json!({"action":"finish","task":ids[0],"state":"stop"}), false).unwrap();
        assert_eq!(send(finish, false).unwrap()["task"], ids[1]);
    });
}
