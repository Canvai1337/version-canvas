use super::*;
use crate::gitops::tests::Dir;
use std::fs;

#[test]
fn 文稿按实际读取上限和全文检查_不能用错误编码跳过敏感内容() {
    let root = Dir::plain();
    fs::create_dir(root.0.join("项目")).unwrap();
    let name = "项目/手稿.MD";
    let path = root.0.join(name);
    let healthy = "公开的测试文字\n".as_bytes();
    fs::write(&path, healthy).unwrap();
    assert!(read_capped(&root.0, name, 2).is_err());
    assert_eq!(read(&root.0, name).unwrap(), healthy);
    for body in [
        b"TEST_ONLY_NOT_A_SECRET".to_vec(),
        b"TEST_ONLY_NOT_A_SECRET\xff".to_vec(),
        b"not\0text".to_vec(),
        b"\xff\xfe".to_vec(),
    ] {
        fs::write(&path, &body).unwrap();
        let err = read(&root.0, name).unwrap_err().to_string();
        assert!(!err.contains("TEST_ONLY_NOT_A_SECRET"));
        assert_eq!(fs::read(&path).unwrap(), body);
    }
    fs::write(root.0.join("项目/手稿.png"), [0, 255, 127]).unwrap();
    assert_eq!(read(&root.0, "项目/手稿.png").unwrap(), [0, 255, 127]);
}
