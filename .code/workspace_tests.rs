use super::*;
use crate::gitops::tests::Dir;

#[test]
fn 同名仓库的任务与连接身份分离() {
    let t = Dir::plain();
    let mut rows = vec![];
    for area in ["北区", "南区"] {
        let path = t.0.join(area).join("工作台");
        fs::create_dir_all(&path).unwrap();
        gitops::must(&path, &["init", "--template=", "-b", "main"], None).unwrap();
        rows.push(check(&t.0, &format!("{area}/工作台")).unwrap());
    }
    assert_ne!(rows[0].id, rows[1].id);
    assert_ne!(label(&rows[0].path), label(&rows[1].path));
    assert!(verify_git(&rows).is_ok());
    fs::write(rows[0].common.join("config"), "[include]\npath=outside\n").unwrap();
    assert!(check(&t.0, "北区/工作台").is_err());
    assert_eq!(check(&t.0, "南区/工作台").unwrap(), rows[1]);
}
#[test]
fn 原仓和工作树可核对且反向指针破损后不能再沿用() {
    let dir = Dir::plain();
    let project = dir.0.join("原仓");
    let linked = dir.0.join("工作树");
    fs::create_dir(&project).unwrap();
    gitops::must(&project, &["init", "--template=", "-b", "main"], None).unwrap();
    gitops::must(
        &project,
        &[
            "-c",
            "user.name=Lab",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "首次提交",
        ],
        None,
    )
    .unwrap();
    gitops::must(
        &project,
        &[
            "worktree",
            "add",
            "-b",
            "试-Codex-联测",
            linked.to_str().unwrap(),
        ],
        None,
    )
    .unwrap();
    let a = check(&dir.0, "原仓").unwrap();
    let b = check(&dir.0, "工作树").unwrap();
    assert_eq!(a.common_id, b.common_id);
    assert_ne!(a.admin_id, b.admin_id);
    verify_git(&[a.clone(), b]).unwrap();
    fs::write(project.join(".git/worktrees/工作树/gitdir"), "wrong").unwrap();
    assert!(check(&dir.0, "工作树").is_err());
    assert_eq!(check(&dir.0, "原仓").unwrap(), a);
}
