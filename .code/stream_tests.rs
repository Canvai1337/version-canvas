use super::*;
#[test]
fn 单段范围包含尾字节且每次读取有界() {
    assert_eq!(range("bytes=0-", u64::MAX), Some((0, MAX_BLOCK - 1)));
    assert_eq!(range("bytes=99-400", 100), Some((99, 99)));
    assert_eq!(range("bytes=-4", 100), Some((96, 99)));
    assert_eq!(range("bytes=0-2", 3), Some((0, 2)));
    for s in [
        "bytes=1-0",
        "bytes=100-",
        "bytes=-0",
        "bytes=--1",
        "bytes=10-12,20-40",
        "bytes=+1-",
        "items=0-",
        "bytes=-",
        "bytes=0-18446744073709551616",
    ] {
        assert!(range(s, 100).is_none(), "{s}")
    }
}
#[test]
fn 分段请求拒绝其他来源和无效凭据() {
    let request = |origin: &str| {
        Request::builder()
            .uri("http://canvas-stream.localhost/test")
            .header("Origin", origin)
            .body(vec![])
            .unwrap()
    };
    assert_eq!(serve(&request("http://untrusted.invalid")).status(), 403);
    assert_eq!(serve(&request("http://tauri.localhost")).status(), 404);
}
#[test]
fn 即使同名同长度也不能让旧地址访问另一个文件() {
    let tmp = crate::gitops::tests::Dir::plain();
    let path = tmp.0.join("样本.mp4");
    fs::write(&path, [1, 2, 3, 4, 5]).unwrap();
    let input = discovery::safe_file(&tmp.0, "样本.mp4").unwrap();
    let item = Source {
        token: "test".into(),
        root: tmp.0.clone(),
        file: "样本.mp4".into(),
        stamp: stamp(&input).unwrap(),
    };
    drop(input);
    let request = Request::builder()
        .uri("http://canvas-stream.localhost/test")
        .header("Range", "bytes=2-4")
        .body(vec![])
        .unwrap();
    assert_eq!(read_chunk(&request, &item).unwrap().body(), &[3, 4, 5]);
    fs::rename(&path, tmp.0.join("离线.mp4")).unwrap();
    assert!(read_chunk(&request, &item).is_err());
    fs::write(&path, [5, 4, 3, 2, 1]).unwrap();
    assert!(read_chunk(&request, &item).is_err())
}
use std::fs;
