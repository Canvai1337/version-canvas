use super::*;
use crate::gitops::tests::Dir;
use std::fs;
fn init() -> Dir {
    let t = Dir::plain();
    fs::create_dir(t.0.join(trial::DATA)).unwrap();
    t
}
#[test]
fn 运行中撤销自动备份会暂停旧策略() {
    let t = init();
    let mut cfg = Config::open(&t.0);
    cfg.change(&t.0, |s| {
        s.auto.insert("mock".into());
    })
    .unwrap();
    assert_eq!(cfg.automatic(&t.0).auto.len(), 1);
    fs::write(t.0.join("设置.json"), r#"{"auto":[]}"#).unwrap();
    assert!(cfg.automatic(&t.0).auto.is_empty());
    assert!(cfg.warning.is_some());
}
#[test]
fn 损坏或被占用的设置保留原件() {
    use std::os::windows::fs::OpenOptionsExt;
    let t = init();
    let p = t.0.join("设置.json");
    for data in [
        b"".as_slice(),
        b"{",
        b"[]",
        br#"{"auto": "bad"}"#,
        &[0xff, 0xfe, 0x01],
    ] {
        fs::write(&p, data).unwrap();
        let mut config = Config::open(&t.0);
        assert!(config.warning.is_some());
        assert!(config.change(&t.0, |s| s.dir = "覆盖".into()).is_err());
        assert_eq!(fs::read(&p).unwrap(), data);
    }
    fs::write(&p, "{}").unwrap();
    let _blocked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&p)
        .unwrap();
    assert!(Config::open(&t.0).warning.is_some());
}
#[test]
fn 保留离线位置复制时间新字段和并发修改() {
    let t = init();
    let p = t.0.join("设置.json");
    let text="\u{feff}{\"auto\":[\"offline\"],\"future\":true,\"copied\":{\"x\":13},\"dir\":\"offline\"}";
    fs::write(&p, text).unwrap();
    let mut cfg = Config::open(&t.0);
    assert!(cfg.current.auto.is_empty());
    cfg.change(&t.0, |s| {
        s.auto.insert("new".into());
    })
    .unwrap();
    let actual = read(&p).unwrap().0;
    assert_eq!(
        actual,
        json!({"auto":["new","offline"],"future":true,"copied":{"x":13},"dir":"offline"})
    );
    let prior = fs::read_dir(t.0.join(trial::DATA).join("设置历史"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(fs::read_to_string(prior).unwrap(), text);
    fs::write(&p, "{}").unwrap();
    assert!(cfg.change(&t.0, |s| s.auto.clear()).is_err());
    assert_eq!(fs::read_to_string(&p).unwrap(), "{}");
    assert!(cfg.current.auto.contains("new"));
    assert!(cfg.automatic(&t.0).auto.is_empty());
}
#[test]
fn 不复用旧残片也不跟随硬链接() {
    let t = init();
    let p = t.0.join("设置.json");
    fs::write(t.0.join("设置.json.new"), "仍需核查").unwrap();
    Config::open(&t.0)
        .change(&t.0, |s| s.dir = "new".into())
        .unwrap();
    fs::hard_link(&p, t.0.join("外部引用")).unwrap();
    assert!(Config::open(&t.0).warning.is_some());
    assert_eq!(
        fs::read_to_string(t.0.join("设置.json.new")).unwrap(),
        "仍需核查"
    );
}
