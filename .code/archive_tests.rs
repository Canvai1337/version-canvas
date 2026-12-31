use super::*;
use crate::gitops::tests::Dir;

#[test]
fn 归档只读引用并保留带注释的标签() {
    let t = Dir::new();
    t.w("目录.md", "原记录");
    t.save("起点");
    gitops::must(&t.0, &["tag", "-a", "已确认", "-m", "保留说明"], None).unwrap();
    gitops::must(&t.0, &["branch", "试-Codex-新方向"], None).unwrap();
    gitops::must(&t.0, &["update-ref", "refs/canvas/auto/31", "HEAD"], None).unwrap();
    let (index, pack) = build(&t.0).unwrap();
    assert_eq!(index.refs.len(), 4);
    assert_ne!(
        index.refs["refs/tags/已确认"],
        index.refs["refs/heads/main"]
    );
    let dest = Dir::plain();
    fs::create_dir(dest.0.join("版本记录")).unwrap();
    fs::write(dest.0.join(PACK), pack).unwrap();
    fs::write(dest.0.join(META), serde_json::to_vec(&index).unwrap()).unwrap();
    restore(&dest.0, 0).unwrap();
    assert_eq!(refs(&dest.0.join("Git 仓库")).unwrap(), index.refs);
    assert!(restore(&dest.0, 0).is_err());
    assert!(fs::read_to_string(dest.0.join("Git 仓库/目录.md")).unwrap() == "原记录");
}
#[test]
fn 早期记录含敏感文件或疑似凭据不能归档() {
    let t = Dir::new();
    t.w("说明.md", "password=sample_non_credential");
    t.save("不应打包");
    t.w("说明.md", "公开内容");
    t.save("新的内容");
    assert!(build(&t.0).is_err());
    let second = Dir::new();
    second.w(".env", "教学占位");
    second.save("敏感文件名");
    assert!(build(&second.0).is_err());
}
#[test]
fn 工作树中出现链接或子仓模式时停止恢复() {
    for mode in ["120000", "160000"] {
        let mut tree = format!("{mode} name\0").into_bytes();
        tree.extend([0; 20]);
        assert!(check_tree(&tree).is_err());
    }
    assert!(!permitted("refs/remotes/origin/main", &"a".repeat(40)));
    assert!(!permitted("refs/heads/a\nb", &"a".repeat(40)));
    assert!(!permitted("refs/heads/main", "bad"));
}
