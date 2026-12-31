use super::*;
use serde_json::json;

fn release(v: &str, channel: &str) -> V {
    let tag = format!("v{v}");
    let stem = format!("version-canvas-g2-{channel}-{tag}-windows-x64");
    let assets = ["zip", "json"].map(|ext| {
        let name = format!("{stem}.{ext}");
        json!({"name": name, "size":321, "state":"uploaded",
          "browser_download_url":format!("{REPO}/releases/download/{tag}/{name}")})
    });
    json!({"tag_name":tag, "draft":false, "prerelease":channel=="dev",
           "published_at":"2026-12-29T00:00:00Z","body":"<script>never()</script>",
           "html_url":format!("{REPO}/releases/tag/{tag}"),"assets":assets})
}
fn pick(list: V) -> Result<Outcome, Failure> {
    decode(&serde_json::to_vec(&list).unwrap(), "stable", "1.0.0")
}
#[test]
fn 首个公开包只供手动下载且不误装旧版() {
    let mut initial = release("0.1.0", "stable");
    initial["assets"].as_array_mut().unwrap().truncate(1);
    let mut old = release("1.6.3", "stable");
    old["assets"][0]["name"] = json!("version-canvas-v1.6.3-windows-x64.zip");
    let check = |rows: V| decode(&serde_json::to_vec(&rows).unwrap(), "stable", "0.1.0");
    assert!(matches!(check(json!([initial, old])), Ok(Outcome::NoPackage)));
    let Ok(Outcome::Available(next)) =
        check(json!([old, release("0.1.1", "stable"), initial]))
    else {
        panic!()
    };
    assert_eq!(next.version, "0.1.1");
}
#[test]
fn 旧高版无新代标识不能回流且旧试用不可跨渠道() {
    let mut legacy = release("1.6.3", "stable");
    legacy["assets"][0]["name"] = json!("version-canvas-v1.6.3-windows-x64.zip");
    legacy["assets"].as_array_mut().unwrap().truncate(1);
    let dev = release("1.0.0-dev.2", "dev");
    let stable = release("1.0.1", "stable");
    assert!(matches!(pick(json!([legacy, dev])), Ok(Outcome::NoPackage)));
    for versions in [json!([stable]), json!([release("2.0.2", "trial")])] {
        assert!(matches!(
            decode(
                &serde_json::to_vec(&versions).unwrap(),
                "dev",
                "1.0.0-dev.1"
            ),
            Ok(Outcome::NoPackage)
        ));
    }
}
#[test]
fn 乱序按数字判断并且同版低版不更新() {
    let same = release("1.0.0", "stable");
    let low = release("0.9.1", "stable");
    assert!(matches!(pick(json!([same, low])), Ok(Outcome::Latest)));
    let Ok(Outcome::Available(c)) = pick(json!([
        release("1.0.2", "stable"),
        release("1.0.10", "stable"),
        same
    ])) else {
        panic!()
    };
    assert_eq!(c.version, "1.0.10");
    assert!(matches!(
        pick(json!([release("1.0.1", "stable")])),
        Ok(Outcome::Available(_))
    ));
    assert!(matches!(pick(json!([])), Ok(Outcome::Empty)));
}
#[test]
fn 错项目架构草稿预发布缺包和歧义均不能入队() {
    let good = release("1.0.1", "stable");
    let mut bad = vec![];
    for (key, value) in [
        ("draft", json!(true)),
        ("prerelease", json!(true)),
        ("html_url", json!("https://github.com/other")),
        ("tag_name", json!("v1.2.")),
    ] {
        let mut r = good.clone();
        r[key] = value;
        bad.push(r);
    }
    for (key, value) in [
        ("size", json!(0)),
        (
            "name",
            json!("version-canvas-g2-stable-v1.0.1-windows-arm64.zip"),
        ),
        ("browser_download_url", json!("http://github.com/fake")),
        ("state", json!("new")),
    ] {
        let mut r = good.clone();
        r["assets"][0][key] = value;
        bad.push(r);
    }
    let mut double = good.clone();
    double["assets"]
        .as_array_mut()
        .unwrap()
        .push(good["assets"][0].clone());
    bad.push(double);
    let mut missing = good.clone();
    missing["assets"].as_array_mut().unwrap().pop();
    bad.push(missing);
    for r in bad {
        assert!(!matches!(pick(json!([r])), Ok(Outcome::Available(_))))
    }
    assert!(!matches!(
        pick(json!([good, good])),
        Ok(Outcome::Available(_))
    ));
}
#[test]
fn 断网超时限流不伪报已是最新() {
    for reason in [Failure::Offline, Failure::Timeout, Failure::Limited(600)] {
        let mut state = Stored::default();
        state.record(10_000, Err(reason));
        assert_eq!(state.checked, 0);
        assert!(!state.due(10_001));
        assert!(state.due(10_000 + 86400));
        assert_eq!(state.failure, Some(reason));
    }
    assert!(pick(json!({"message":"rate limited"})).is_err());
    assert!(matches!(
        http_status(429, Some(721)),
        Err(Failure::Limited(721))
    ));
}
#[test]
fn 偏好跨启手动不定时仅通知只提醒一次() {
    let mut state = Stored::default();
    assert_eq!(state.mode, Mode::Notify);
    let resp = || pick(json!([release("1.0.1", "stable")]));
    assert!(state.record(100, resp()));
    assert!(!state.due(101));
    let mut state: Stored = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert!(!state.record(101, resp()));
    state.mode = Mode::Manual;
    assert!(!state.due(200000));
    state.mode = Mode::Auto;
    assert!(state.due(200000));
}
