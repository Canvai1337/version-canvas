//! 把一个还没用过 Git 的文件夹加进来：先数清楚里面有什么，再写好“哪些不存”，最后才开始用 Git。
//! 只会新建 .git 和 .gitignore，不移动、不改、不删里面的任何文件。

use crate::gitops::{must, Res};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// 单个文件超过这个大小就不存
pub(crate) const BIG_ONE: u64 = 20 * 1024 * 1024;
/// 工具自动生成、随时能重新生成的文件夹
pub(crate) const TOOLS: &[&str] = &["node_modules", ".venv", "venv", "__pycache__", ".tmp", ".cache", ".pytest_cache"];

/// 类别：代号、名字、后缀
pub(crate) const KINDS: &[(&str, &str, &str)] = &[
    ("text", "稿子、文档和代码", "md txt json jsonl yaml yml toml ini cfg conf csv tsv srt ass vtt lrc html htm css scss less js mjs cjs ts tsx jsx vue svelte py pyi ipynb rs go java kt c h cpp hpp cs lua rb php sh bash ps1 psm1 bat cmd sql xml svg glsl frag vert wgsl tex rst log lock gitignore gitattributes docx xlsx pptx pdf"),
    ("image", "图片", "png jpg jpeg webp gif bmp tif tiff psd clip kra xcf ai exr hdr tga ico heic avif aseprite ase"),
    ("video", "视频", "mp4 mov mkv avi webm m4v flv wmv mxf"),
    ("audio", "声音", "wav mp3 flac aac m4a ogg opus wma aif aiff mid"),
    ("model", "3D 和动画工程", "blend blend1 fbx obj mtl glb gltf stl usd usdz abc ply vrm vrma pmx moc3 cmo3 can3 max ma mb c4d"),
    ("pack", "压缩包、程序和 AI 模型", "zip rar 7z gz tar xz exe dll msi iso bin pt pth onnx safetensors ckpt gguf pyd so lib pdb node whl dmg woff woff2 ttf otf pak db sqlite sqlite3 npy npz"),
    ("other", "其他", ""),
];

#[derive(Serialize)]
pub struct Kind {
    key: &'static str,
    name: &'static str,
    pub files: usize,
    pub size: u64,
    /// 建议存不存
    pub on: bool,
}

#[derive(Serialize)]
pub struct Preview {
    path: String,
    name: String,
    /// 已经在用 Git，直接加进列表就行
    pub already: bool,
    pub kinds: Vec<Kind>,
    /// 太大、不会存的单个文件：路径、大小、类别
    pub big: Vec<(String, u64, &'static str)>,
    /// 里面单独的 Git 项目
    pub nested: Vec<String>,
    /// 指向别处的快捷文件夹
    pub links: Vec<String>,
    /// 没能打开的文件夹数量
    unread: usize,
    has_ignore: bool,
}

#[derive(Default)]
struct Found {
    files: Vec<(String, u64, &'static str)>,
    nested: Vec<String>,
    links: Vec<String>,
    unread: usize,
}

fn ext(rel: &str) -> String {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

pub(crate) fn kind_of(rel: &str) -> &'static str {
    let e = ext(rel);
    if e.is_empty() {
        return "text"; // LICENSE、Makefile 这类没有后缀的
    }
    KINDS.iter().find(|k| k.2.split(' ').any(|x| x == e)).map_or("other", |k| k.0)
}

fn walk(root: &Path) -> Found {
    let mut f = Found::default();
    let mut todo = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            f.unread += 1;
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let r = format!("{rel}{name}");
            let Ok(t) = e.file_type() else { continue };
            if t.is_symlink() {
                f.links.push(r);
            } else if t.is_dir() {
                if TOOLS.contains(&name.as_str()) {
                    continue;
                }
                if e.path().join(".git").exists() {
                    f.nested.push(r);
                } else {
                    todo.push((e.path(), r + "/"));
                }
            } else if name != ".env" && !name.starts_with(".env.") {
                let k = kind_of(&r);
                f.files.push((r, e.metadata().map_or(0, |m| m.len()), k));
            }
        }
    }
    f.nested.sort();
    f.links.sort();
    f
}

/// 检查这个文件夹能不能加。返回整理好的路径，和它是不是已经在用 Git
pub(crate) fn check(path: &str) -> Res<(PathBuf, bool)> {
    let raw = PathBuf::from(path.trim().trim_matches('"'));
    if !raw.is_absolute() {
        return Err("请填写完整的项目文件夹路径。".into());
    }
    let full = std::fs::canonicalize(&raw).map_err(|_| "没找到这个文件夹，看看位置有没有写错。".to_string())?;
    let s = full.to_string_lossy().into_owned();
    if s.starts_with(r"\\?\UNC\") {
        return Err("这是网络上的位置，只能加自己电脑里的文件夹。".into());
    }
    let p = PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s));
    if !p.is_dir() {
        return Err("这是一个文件，要选文件夹。".into());
    }
    let low = |x: &Path| PathBuf::from(x.to_string_lossy().to_lowercase());
    let env = |k: &str| std::env::var(k).ok().map(|v| low(Path::new(&v)));
    let me = low(&p);
    let system = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"].iter().filter_map(|k| env(k)).any(|d| me.starts_with(d));
    if p.parent().is_none() || system || env("USERPROFILE").is_some_and(|h| h.starts_with(&me)) {
        return Err("这个范围太大，或者是系统的文件夹，不能整个拿来存档。选具体的项目文件夹。".into());
    }
    if p.join(".git").is_file() && !crate::gitops::linked_root(&p) {
        return Err("工作树的 Git 位置无效，请先检查 .git 文件。".into());
    }
    if p.join(".git").exists() {
        return Ok((p, true));
    }
    if let Some(a) = p.ancestors().skip(1).find(|a| a.join(".git").exists()) {
        return Err(format!("它已经在「{}」这个项目里面了，到那个项目里存就行。", a.display()));
    }
    Ok((p, false))
}

pub fn preview(path: &str) -> Res<Preview> {
    let (p, already) = check(path)?;
    let f = if already { Found::default() } else { walk(&p) };
    let kinds = KINDS
        .iter()
        .map(|(key, name, _)| {
            let of: Vec<u64> = f.files.iter().filter(|x| x.2 == *key && x.1 <= BIG_ONE).map(|x| x.1).collect();
            let (files, size) = (of.len(), of.iter().sum::<u64>());
            let on = match *key {
                "text" => true,
                "image" => files <= 300 && size <= 100 << 20,
                "other" => files <= 300 && size <= 20 << 20,
                _ => false,
            };
            Kind { key, name, files, size, on }
        })
        .collect();
    let mut big: Vec<_> = f.files.into_iter().filter(|x| x.1 > BIG_ONE).collect();
    big.sort_by_key(|x| std::cmp::Reverse(x.1));
    Ok(Preview {
        name: p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        has_ignore: p.join(".gitignore").exists(),
        path: p.to_string_lossy().into_owned(),
        already,
        kinds,
        big,
        nested: f.nested,
        links: f.links,
        unread: f.unread,
    })
}

/// 把一个具体位置写成 .gitignore 认得的样子
fn exact(rel: &str) -> String {
    let mut s = String::from("/");
    for c in rel.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '\\') {
            s.push('\\');
        }
        s.push(c);
    }
    if s.ends_with(' ') {
        s.insert(s.len() - 1, '\\');
    }
    s
}

fn rules(f: &Found, on: &[String]) -> String {
    let is_on = |k: &str| on.iter().any(|o| o == k);
    let mut s = String::from("# ---- 版本画布写的：下面这些不存档。想存哪一类，删掉对应的行 ----\n\n# 工具自动生成的\n");
    let mut part = |title: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            s += &format!("\n# {title}\n{}\n", lines.join("\n"));
        }
    };
    let tools = TOOLS.iter().map(|t| format!("{t}/")).collect::<Vec<_>>().join("\n");
    part("可能有密钥", vec![".env".into(), ".env.*".into()]);
    for (key, name, exts) in KINDS.iter().filter(|k| !is_on(k.0)) {
        let mut e: Vec<String> = match *key {
            "other" => f.files.iter().filter(|x| x.2 == "other").map(|x| ext(&x.0)).collect(),
            _ => exts.split(' ').map(Into::into).collect(),
        };
        e.sort();
        e.dedup();
        let mut lines: Vec<String> = e.into_iter().map(|e| format!("*.{}", &exact(&e)[1..])).collect();
        if *key == "text" {
            lines.extend(f.files.iter().filter(|(p, _, k)| *k == "text" && ext(p).is_empty()).map(|(p, _, _)| exact(p)));
            lines.retain(|l| l != "*.gitignore"); // 这份清单自己要存
        }
        part(name, lines);
    }
    part("单个文件太大", f.files.iter().filter(|x| x.1 > BIG_ONE && is_on(x.2)).map(|x| exact(&x.0)).collect());
    part("里面有单独的 Git 项目，到那个项目里存", f.nested.iter().map(|n| exact(n) + "/").collect());
    part("指向别处的快捷文件夹", f.links.iter().map(|n| exact(n)).collect());
    s.replacen("# 工具自动生成的\n", &format!("# 工具自动生成的\n{tools}\n"), 1)
}

/// 开始用 Git。on 是要存的类别
pub fn start(path: &str, on: &[String]) -> Res<PathBuf> {
    let (p, already) = check(path)?;
    if already {
        return Ok(p);
    }
    let text = rules(&walk(&p), on);
    let file = p.join(".gitignore");
    let old = match std::fs::read(&file) {
        Ok(b) => Some(b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("读不了原来的 .gitignore，没有动手。（{e}）")),
    };
    // 原来有清单就接在后面，一行都不动
    let mut all = old.clone().unwrap_or_default();
    if !all.is_empty() {
        all.extend_from_slice(if all.ends_with(b"\n") { b"\n" } else { b"\n\n" });
    }
    all.extend_from_slice(text.as_bytes());
    let undo = || {
        let _ = match &old {
            Some(b) => std::fs::write(&file, b),
            None => std::fs::remove_file(&file),
        };
    };
    if let Err(e) = std::fs::write(&file, all) {
        undo();
        return Err(format!("这个文件夹写不进东西，没有动手。（{e}）"));
    }
    if let Err(e) = must(&p, &["init", "-q", "-b", "main"], None) {
        undo();
        return Err(e);
    }
    // 文件原样存、原样取，不让 Git 改换行；路径很长也能存
    for (k, v) in [("core.autocrlf", "false"), ("core.longpaths", "true")] {
        must(&p, &["config", k, v], None)?;
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::{changes, commit, read_repo, tests::Dir};
    use std::fs;

    fn on(k: &[&str]) -> Vec<String> { k.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn 加文件夹_只存该存的() {
        let t = Dir::plain();
        t.w("稿子/第一章.md", "正文"); t.w("成片/a.MP4", "视频"); t.w("图/小.png", "图"); t.w("node_modules/x/i.js", "x");
        t.w(".env", "KEY=1"); t.w("怪/[1] 大 #.json", ""); t.w("LICENSE", "x"); t.w("原来的/子项目/a.md", "x"); t.w("x.怪后缀", "x");
        fs::File::create(t.0.join("怪/[1] 大 #.json")).unwrap().set_len(BIG_ONE + 1).unwrap();
        must(&t.0.join("原来的/子项目"), &["init", "-q"], None).unwrap();
        t.w(".gitignore", "草稿/"); t.w("草稿/b.md", "x");
        let path = t.0.to_string_lossy().into_owned();
        let p = preview(&path).unwrap();
        let g = |k: &str| p.kinds.iter().find(|x| x.key == k).unwrap();
        assert!(!p.already && g("text").on && g("image").on && !g("video").on && g("video").files == 1 && g("other").files == 1);
        assert_eq!((p.big.len(), p.nested.as_slice()), (1, &["原来的/子项目".to_string()][..]));
        assert!(!t.0.join(".git").exists()); // 只看不动

        let r = start(&path, &on(&["text"])).unwrap();
        must(&r, &["config", "user.name", "测试"], None).unwrap();
        must(&r, &["config", "user.email", "t@example.com"], None).unwrap();
        let mut c: Vec<String> = changes(&r).unwrap().into_iter().map(|c| c.path).collect();
        c.sort();
        assert_eq!(c, [".gitignore", "LICENSE", "稿子/第一章.md"]);
        assert!(t.r(".gitignore").unwrap().starts_with("草稿/\n"));
        let repo = read_repo(&r);
        commit(&r, &c, "第一版", &repo.refs).unwrap();
        let repo = read_repo(&r);
        assert_eq!((repo.commits.len(), t.r("成片/a.MP4").unwrap().as_str()), (1, "视频"));
        assert!(preview(&path).unwrap().already);
        let rules = t.r(".gitignore").unwrap();
        start(&path, &on(&[])).unwrap(); // 已经在用 Git 的，再加一次也不改
        assert_eq!(t.r(".gitignore").unwrap(), rules);
    }

    #[test]
    fn 加文件夹_不该加的拒绝() {
        for bad in ["C:\\", "C:\\Windows\\System32", "第四期", "Z:\\没有这个\\文件夹"] {
            assert!(preview(bad).is_err(), "{bad}");
            assert!(start(bad, &[]).is_err(), "{bad}");
        }
        assert!(preview(&std::env::var("USERPROFILE").unwrap()).is_err());
        let t = Dir::new();
        t.w("里面/a.md", "1");
        assert!(preview(&t.0.join("里面").to_string_lossy()).err().unwrap().contains("已经在"));
        assert!(start(&t.0.join("里面").to_string_lossy(), &[]).is_err());
        assert!(!t.0.join("里面/.gitignore").exists());
    }

    #[test]
    fn 不选文档也排除无后缀文件() {
        let t=Dir::plain();t.w("Makefile","x");t.w("子目录/LICENSE","y");t.w("a.png","image");
        let p=start(t.0.to_str().unwrap(), &on(&["image"])).unwrap();
        let files: Vec<_>=changes(&p).unwrap().into_iter().map(|c|c.path).collect();
        assert_eq!(files,[".gitignore","a.png"]);
    }
}
