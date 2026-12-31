//! 看得更清楚：一个文件的历史、小旗、合并前预览、把旧版单独放出来看。

use crate::gitops::*;
use serde::Serialize;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// 一个文件的某一版
#[derive(Serialize)]
pub struct Version {
    h: String,
    d: String,
    s: String,
    /// 那时候的位置，文件可能改过名
    f: String,
    k: String,
    /// 来自自动备份点
    auto: bool,
}

/// 一个文件改过的每一版，新的在前。改过名也接得上
pub fn story(repo: &Path, file: &str) -> Res<Vec<Version>> {
    inside(file)?;
    let mut out = vec![];
    let t = tips(repo);
    if !t.head_sha.is_empty() || !t.branches.is_empty() {
        let mut args = vec!["log", "-n", "400", "--follow", "--name-status", "--format=%x1e%H%x1f%cI%x1f%s%x1f", "--branches"];
        if !t.head_sha.is_empty() {
            args.push("HEAD");
        }
        args.extend(["--", file]);
        for rec in String::from_utf8_lossy(&must(repo, &args, None)?.out).split('\x1e').skip(1) {
            let v: Vec<&str> = rec.splitn(4, '\x1f').collect();
            let Some(l) = v.get(3).and_then(|x| x.lines().find(|l| l.contains('\t'))) else { continue };
            out.push(Version {
                h: v[0].into(), d: v[1].into(), s: v[2].into(),
                k: l[..1].into(), f: l.rsplit('\t').next().unwrap_or(file).into(), auto: false,
            });
        }
    }
    // 备份点里只挑这个文件确实和前后不一样的
    if !t.points.is_empty() {
        let ask: String = t.points.iter().rev().map(|p| format!("{0}:{file}\n{0}^:{file}\n", p.1)).collect();
        let got = must(repo, &["cat-file", "--batch-check=%(objectname)"], Some(ask.into_bytes()))?;
        let got = String::from_utf8_lossy(&got.out).into_owned();
        let ids: Vec<&str> = got.lines().map(|l| if l.ends_with(" missing") { "" } else { l }).collect();
        let list: String = t.points.iter().rev().map(|p| p.1.clone() + "\n").collect();
        let log = must(repo, &["log", "--no-walk=unsorted", "--stdin", "--format=%H%x1f%cI%x1f%s"], Some(list.into_bytes()))?;
        let log = String::from_utf8_lossy(&log.out).into_owned();
        let mut last = "";
        for (l, id) in log.lines().zip(ids.chunks(2)) {
            let v: Vec<&str> = l.splitn(3, '\x1f').collect();
            if v.len() == 3 && id.len() == 2 && !id[0].is_empty() && id[0] != id[1] && id[0] != last {
                last = id[0];
                out.push(Version { h: v[0].into(), d: v[1].into(), s: v[2].into(), f: file.into(), k: "M".into(), auto: true });
            }
        }
        out.sort_by(|a, b| when(&b.d).cmp(&when(&a.d)));
    }
    Ok(out)
}

/// 2026-12-22T10:00:00+08:00 换算成能比先后的秒数
pub(crate) fn when(s: &str) -> i64 {
    let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    let (mut y, m, d) = (n(0, 4), n(5, 7), n(8, 10));
    y -= (m <= 2) as i64;
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * ((m + 9) % 12) + 2) / 5 + d;
    let zone = if s.len() >= 25 { (n(20, 22) * 60 + n(23, 25)) * if &s[19..20] == "-" { -1 } else { 1 } } else { 0 };
    days * 86400 + n(11, 13) * 3600 + n(14, 16) * 60 + n(17, 19) - zone * 60
}

/// 找文件用的清单：现在有的，和以前有、后来删掉的
#[derive(Serialize)]
pub struct Files {
    now: Vec<String>,
    gone: Vec<String>,
}

pub fn files(repo: &Path) -> Res<Files> {
    let mut now = split0(&must(repo, &["ls-files", "-z"], None)?.out);
    now.extend(untracked(repo)?.into_iter().filter(|f| !f.ends_with('/')));
    now.retain(|f| repo.join(f).exists());
    now.sort();
    now.dedup();
    let have: HashSet<&String> = now.iter().collect();
    let t = checked_tips(repo)?;
    let mut gone: Vec<_> = status_entries(repo)?.into_iter()
        .filter(|(k,f)| k.contains('D') && !have.contains(f)).map(|(_,f)|f).collect();
    let mut seen: HashSet<_> = gone.iter().cloned().collect();
    if !t.head_sha.is_empty() {
        let o = must(repo, &["log", "--no-renames", "--diff-filter=D", "--name-only", "--format=", "-z", "HEAD"], None)?;
        gone.extend(split0(&o.out).into_iter().map(|f| f.trim_start_matches('\n').to_string())
            .filter(|f| !f.is_empty() && !have.contains(f) && seen.insert(f.clone())).take(20_000));
    }
    Ok(Files { now, gone })
}

/* ---------- 小旗：用 Git 的标签存，别的工具和 AI 也看得到 ---------- */

pub fn flag(repo: &Path, rev: &str, name: &str) -> Res<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join("-");
    if name.is_empty() {
        return Err("给小旗写个名字。".into());
    }
    let full = format!("refs/tags/{name}");
    if name.starts_with('-') || run(repo, &["check-ref-format", &full], None)?.code != 0 {
        return Err("这个名字里有 Git 不认的符号，换成普通的中文、字母、数字或短横线。".into());
    }
    if tips(repo).flags.iter().any(|(n, _)| n.to_lowercase() == name.to_lowercase()) {
        return Err(format!("已经有一面叫“{name}”的小旗了，换个名字。"));
    }
    must(repo, &["update-ref", &full, &sha(repo, rev)?, ""], None)?;
    Ok(format!("插好了：{name}"))
}

pub fn unflag(repo: &Path, name: &str) -> Res<String> {
    let full = format!("refs/tags/{name}");
    match line(repo, &["cat-file", "-t", &full]).as_str() {
        "commit" => {}
        "" => return Err("没找到这面小旗。".into()),
        _ => return Err("这个标记是别的工具做的，里面可能还写了说明，这里不拿掉。".into()),
    }
    must(repo, &["update-ref", "-d", &full, &line(repo, &["rev-parse", &full])], None)?;
    Ok("小旗拿掉了，那次存档还在".into())
}

/* ---------- 合并前先看一眼 ---------- */

#[derive(Serialize, Default)]
pub struct Plan {
    /// 会带进来的存档，新的在前
    commits: Vec<String>,
    count: usize,
    /// 合完后目标线上会变的文件
    files: Vec<(String, String)>,
    n: usize,
    /// 比较用：目标线现在的样子，和试合出来的样子
    base: String,
    tree: String,
    /// 两边撞上的文件
    clash: Vec<String>,
    /// 改了老文件还没存的数量，不为 0 时不能合
    dirty: usize,
    already: bool,
}

pub fn plan(repo: &Path, source: &str, target: &str) -> Res<Plan> {
    let (s, t) = (branch_ref(repo, source)?, branch_ref(repo, target)?);
    let mut p = Plan { base: line(repo, &["rev-parse", &t]), ..Default::default() };
    p.dirty = status_entries(repo)?.iter().filter(|(k, _)| k != "??").count();
    let range = format!("{t}..{s}");
    p.count = line(repo, &["rev-list", "--count", &range]).parse().unwrap_or(0);
    p.already = p.count == 0;
    if p.already {
        return Ok(p);
    }
    p.commits = line(repo, &["log", "-n", "50", "--format=%s", &range]).lines().map(Into::into).collect();
    let trial = run(repo, &["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", &t, &s], None)?;
    let mut parts = split0(&trial.out).into_iter();
    match trial.code {
        0 => p.tree = parts.next().unwrap_or_default(),
        1 => {
            parts.next();
            p.clash = parts.collect();
            p.clash.dedup();
            return Ok(p);
        }
        _ => return Err(friendly(&trial.err)),
    }
    let d = must(repo, &["diff-tree", "-r", "--no-renames", "--name-status", &t, &p.tree], None)?;
    p.files = String::from_utf8_lossy(&d.out).lines().filter_map(|l| l.split_once('\t')).map(|(k, f)| (k.into(), f.into())).collect();
    p.n = p.files.len();
    p.files.truncate(500);
    Ok(p)
}

/* ---------- 把一版单独放出来看 ---------- */

/// 放到临时文件夹里，不动现在的项目。已经放过就直接用
pub fn peek(repo: &Path, rev: &str) -> Res<PathBuf> {
    let id = sha(repo, rev)?;
    let name = repo.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let home = std::env::temp_dir().join("版本画布-旧版预览");
    let to = home.join(format!("{name}_{}", &id[..8]));
    if to.is_dir() {
        return Ok(to);
    }
    let part = home.join(format!("{name}_{}_{}_没放完", &id[..8], std::process::id()));
    std::fs::create_dir_all(&part).map_err(|e| format!("临时文件夹写不进东西。（{e}）"))?;
    let index = git_dir(repo).join(format!("canvas-peek-{}", std::process::id()));
    let env: [(&str, &OsStr); 1] = [("GIT_INDEX_FILE", index.as_os_str())];
    let prefix = format!("--prefix={}/", part.to_string_lossy().replace('\\', "/"));
    let go = |args: &[&str]| -> Res<()> {
        let o = run_with(repo, args, None, &env)?;
        if o.code == 0 { Ok(()) } else { Err(friendly(&o.err)) }
    };
    let done = go(&["read-tree", &id]).and_then(|_| go(&["-c", "core.longpaths=true", "checkout-index", "-a", "-q", &prefix]));
    let _ = std::fs::remove_file(&index);
    let done = done.and_then(|_| std::fs::rename(&part, &to).map_err(|e| format!("没能放好。（{e}）")));
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&part);
    }
    done.map(|_| to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::tests::Dir;
    use crate::safety::snapshot;
    use std::fs;

    #[test]
    fn 文件历史() {
        let t = Dir::new();
        let long = "很多行\n".repeat(30);
        t.w("稿.md", &long); let c1 = t.save("一");
        t.w("别的.md", "x"); t.save("无关");
        fs::rename(t.0.join("稿.md"), t.0.join("新 稿.md")).unwrap();
        assert_eq!(files(&t.0).unwrap().gone, ["稿.md"]);
        must(&t.0,&["add","-A"],None).unwrap();
        assert_eq!(files(&t.0).unwrap().gone, ["稿.md"]);
        t.save("改名");
        t.w("新 稿.md", &(long.clone() + "没存")); t.w("别的.md", "y"); snapshot(&t.0, "自动备份", None).unwrap();
        t.w("别的.md", "z"); snapshot(&t.0, "自动备份", None).unwrap(); // 这份里稿子没变，不重复列
        let v = story(&t.0, "新 稿.md").unwrap();
        let got: Vec<_> = v.iter().map(|x| (x.s.as_str(), x.f.as_str(), x.auto)).collect();
        assert_eq!(got.iter().filter(|x| x.2).count(), 1);
        assert_eq!(got.iter().filter(|x| !x.2).copied().collect::<Vec<_>>(), [("改名", "新 稿.md", false), ("一", "稿.md", false)]);
        assert_eq!(v.last().unwrap().h, c1);
        fs::remove_file(t.0.join("别的.md")).unwrap(); t.save("删");
        let f = files(&t.0).unwrap();
        assert_eq!((f.now, f.gone), (vec!["新 稿.md".to_string()], vec!["别的.md".to_string(), "稿.md".to_string()]));
        assert_eq!(when("2026-12-22T10:00:00+08:00"), when("2026-12-22T02:00:00+00:00"));
        assert_eq!(when("2027-01-01T00:00:00+08:00") - when("2026-12-31T23:59:59+08:00"), 1);
        assert_eq!(when("2024-03-01T00:00:00Z") - when("2024-02-28T00:00:00Z"), 2 * 86400);
    }

    #[test]
    fn 小旗() {
        let t = Dir::new();
        t.w("a.md", "1"); let c = t.save("一"); let seen = read_repo(&t.0).seen;
        flag(&t.0, &c, "第 12 版 交付").unwrap();
        let r = read_repo(&t.0);
        assert_eq!((r.flags.clone(), r.seen != seen, r.refs == t.refs()), (vec![("第-12-版-交付".to_string(), c.clone())], true, true));
        assert!(flag(&t.0, &c, "第 12 版 交付").is_err() && flag(&t.0, &c, "a..b").is_err() && flag(&t.0, &c, " ").is_err());
        must(&t.0, &["tag", "-a", "v1", "-m", "说明"], None).unwrap();
        assert!(read_repo(&t.0).flags.contains(&("v1".into(), c.clone())));
        assert!(unflag(&t.0, "v1").is_err());
        unflag(&t.0, "第-12-版-交付").unwrap();
        assert_eq!((read_repo(&t.0).flags.len(), read_repo(&t.0).commits.len()), (1, 1));
    }

    #[test]
    fn 合并前预览() {
        let t = Dir::new();
        t.w("a.md", "1"); let c = t.save("一");
        create_branch(&t.0, "x", &c, &t.refs()).unwrap();
        t.w("a.md", "支线"); t.w("新.md", "n"); t.save("支线改动");
        let refs = t.refs();
        let p = plan(&t.0, "x", "main").unwrap();
        assert_eq!((p.count, p.n, p.clash.len(), p.already, p.commits.clone()), (1, 2, 0, false, vec!["支线改动".to_string()]));
        let d = String::from_utf8(diff(&t.0, "a.md", &p.tree, &p.base).unwrap()).unwrap();
        assert!(d.contains("-1") && d.contains("+支线"), "{d}");
        assert_eq!(blob(&t.0, "新.md", &p.tree, false).unwrap(), b"n");
        assert!(blob(&t.0, "新.md", &p.base, false).unwrap().is_empty());
        switch(&t.0, "main", &t.refs()).unwrap();
        t.w("a.md", "主线"); t.save("主线改动");
        let p = plan(&t.0, "x", "main").unwrap();
        assert_eq!((p.clash, p.files.len()), (vec!["a.md".to_string()], 0));
        assert!(plan(&t.0, "main", "main").unwrap().already);
        assert_ne!(refs, t.refs());
        assert!(!busy(&t.0) && t.r("a.md").unwrap() == "主线");
    }

    #[test]
    fn 旧版放出来看() {
        let t = Dir::new();
        t.w("文 件夹/a.md", "旧"); let c = t.save("一");
        t.w("文 件夹/a.md", "新"); t.save("二"); t.w("文 件夹/a.md", "没存");
        let index = fs::read(t.0.join(".git/index")).unwrap();
        let d = peek(&t.0, &c).unwrap();
        assert_eq!(fs::read_to_string(d.join("文 件夹/a.md")).unwrap(), "旧");
        assert_eq!((t.r("文 件夹/a.md").unwrap().as_str(), fs::read(t.0.join(".git/index")).unwrap() == index), ("没存", true));
        fs::write(d.join("我写的.txt"), "x").unwrap();
        assert!(peek(&t.0, &c).unwrap().join("我写的.txt").exists()); // 再看一次不会重来
        fs::remove_dir_all(d).unwrap();
    }
}
