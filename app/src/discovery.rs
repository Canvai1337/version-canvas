//! 只读发现。每一步只枚举一个目录，调用方保管待扫描的目录队列。
//! 常规发现只看元数据。仅读取长度受限的 Git 结构标志和 model3 清单，不调用 git、钩子或工程脚本。
use crate::{gitops, managed};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::windows::{
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::UNIX_EPOCH;
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_OFFLINE,
    FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_ATTRIBUTE_UNPINNED, FILE_FLAG_OPEN_REPARSE_POINT,
};

#[derive(Debug, Default)]
pub struct Step {
    pub children: Vec<String>,
    pub item: Option<Value>,
    pub skipped: usize,
    pub warnings: Vec<String>,
}

const RESTRICTED: u32 = FILE_ATTRIBUTE_REPARSE_POINT
    | FILE_ATTRIBUTE_OFFLINE
    | FILE_ATTRIBUTE_RECALL_ON_OPEN
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
    | FILE_ATTRIBUTE_UNPINNED;
const DENIED: &str = "范围外或排除项，不能访问";
const NOT_LOCAL: &str = "目录或文件不可读、已移动、离线或为链接";
const BAD_GIT: &str = "Git 标志不完整、关联越界或无法验证，未自动认作同仓";

// 相对路径不接受盘符、设备名、备用数据流、短文件名别名和 Win32 末尾折叠形式。
pub fn allowed(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || name.contains(['\\', '/', ':', '?', '*', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || gitops::path_issue(name).is_some()
        || managed::excluded(name)
    {
        return false;
    }
    let lower = name.to_lowercase();
    if lower.starts_with('.') && !matches!(lower.as_str(), ".worktrees" | ".github") {
        return false;
    }
    let short = lower.split('.').next().unwrap_or_default();
    if short.is_ascii()
        && short.len() <= 8
        && short
            .rsplit_once('~')
            .is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
    {
        return false;
    }
    if matches!(
        lower.as_str(),
        "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "appdata"
            | "system volume information"
            | "$recycle.bin"
            | "recycler"
            | "recycle.bin"
            | "回收站"
            | "temp"
            | "vendor"
            | "obj"
            | "__macosx"
            | "code cache"
            | "gpucache"
            | "cachestorage"
            | "webview"
            | "webview2"
            | "userdata"
            | "user data"
            | "试用数据" | "开发数据" | "本机数据" | "本机备份库" | "登记位置"
            | "恢复查看"
            | "版本画布备份"
            | "项目备份中心"
            | "缩略图缓存"
            | "预览缓存"
            | "临时文件"
            | "private"
            | "private keys"
            | "vault"
            | "wallet"
            | "login data"
            | "auth.json"
            | "keychain"
            | "privatekey"
    ) {
        return false;
    }
    ![
        "口令",
        "密码",
        "私钥",
        "密钥",
        "凭据",
        "私密",
        "隐私",
        "password",
        "passwd",
        "token.json",
        "api_key",
        "apikey",
        "api-key",
        "private_key",
        "access_key",
        "sessionstorage",
        "local storage",
    ]
    .iter()
    .any(|part| lower.contains(part))
}

// root 由主程序限定为隔离试验区。恢复队列时重新逐级检查，防止原目录已经被换成联接。
fn base(root: &Path) -> Result<PathBuf, String> {
    if !root.is_absolute()
        || !matches!(root.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
        || root
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(DENIED.into());
    }
    let mut dir = PathBuf::new();
    for comp in root.components() {
        dir.push(comp.as_os_str());
        if matches!(comp, Component::Normal(_)) {
            local(&dir, true)?;
        }
    }
    Ok(dir)
}
fn local(p: &Path, dir: bool) -> Result<(), String> {
    let m = fs::symlink_metadata(p).map_err(|_| NOT_LOCAL)?;
    if m.file_attributes() & RESTRICTED != 0 || !(if dir { m.is_dir() } else { m.is_file() }) {
        return Err(NOT_LOCAL.into());
    }
    Ok(())
}
// “独立工作树”也能是用户给关联树取的名字。仅允许登记区内带 .git 文件的同名目录，
// 不进入应用的工作树容器。Git 身份还需 git_marker 双向校验，内部树只走 places::resolve。
fn hidden_container(path: &Path, name: &str) -> bool {
    name == "独立工作树"
        && (path.parent().is_none_or(|p| {
            ["本机数据", "隔离试用.txt", "登记位置"].iter().any(|item| {
                p.join(item).try_exists().unwrap_or(true)
            })
        }) || local(&path.join(".git"), false).is_err())
}

pub(crate) fn checked(root: &Path, rel: &str, dir: bool) -> Result<PathBuf, String> {
    let (base_dir,rel)=crate::places::resolve(root,rel)?;
    let mut path = base(&base_dir)?;
    if dir && (rel.is_empty() || rel == ".") {
        return Ok(path);
    }
    let mut parts = rel.split('/').peekable();
    while let Some(part) = parts.next() {
        if !allowed(part) {
            return Err(DENIED.into());
        }
        path.push(part);
        local(&path, dir || parts.peek().is_some())?;
        if hidden_container(&path, part) {
            return Err(DENIED.into());
        }
    }
    Ok(path)
}

// 只有确需读取内容时才打开文件。多硬链接无法证明全部来源都在范围内，拒绝按内容读取。
fn single_file(p: &Path) -> Result<File, String> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(p)
        .map_err(|_| NOT_LOCAL)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: f 的只读句柄在整个同步调用期间有效，info 可写且大小与 Win32 定义一致。
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0
        || info.dwFileAttributes & RESTRICTED != 0
        || info.nNumberOfLinks != 1
    {
        return Err(NOT_LOCAL.into());
    }
    Ok(f)
}
pub fn safe_file(root: &Path, relative: &str) -> Result<File, String> {
    single_file(&checked(root, relative, false)?)
}

fn marker(p: &Path) -> Option<String> {
    local(p, false).ok()?;
    let mut s = String::new();
    single_file(p).ok()?.take(4097).read_to_string(&mut s).ok()?;
    if s.len() > 4096 {
        return None;
    }
    let value = s.trim_end_matches(['\r', '\n']);
    (!value.is_empty() && !value.chars().any(char::is_control)).then(|| value.to_owned())
}

fn head(dir: &Path) -> bool {
    marker(&dir.join("HEAD")).is_some_and(|line| {
        (matches!(line.len(), 40 | 64) && line.bytes().all(|b| b.is_ascii_hexdigit()))
            || line
                .strip_prefix("ref: refs/")
                .is_some_and(|s| !s.is_empty() && !s.contains(".."))
    })
}

fn valid_common(p: &Path) -> bool {
    local(p, true).is_ok()
        && head(p)
        && ["objects", "refs"]
            .iter()
            .all(|n| local(&p.join(n), true).is_ok())
        && fs::symlink_metadata(p.join("commondir")).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

fn forward(path: &Path) -> Option<String> {
    Some(path.to_str()?.replace('\\', "/"))
}

// 先在纯字符串层面解析，目录范围核实前不探测目标路径。这里只允许工作树布局要求的 .git。
fn pointer(root: &Path, from: &Path, target: &str) -> Option<String> {
    if crate::places::ACTIVE {
        let mut full=if Path::new(target).is_absolute(){PathBuf::new()}else{from.to_owned()};
        for component in Path::new(target).components(){
            match component{
                Component::CurDir=>(),
                Component::ParentDir=>if !full.pop(){return None},
                Component::Normal(p) if p!=".git"&&!allowed(p.to_str()?)=>return None,
                _=>full.push(component.as_os_str()),
            }
        }
        return crate::places::label_path(&full)
    }
    let target = target.replace('\\', "/");
    let mut parts = vec![];
    let rest = if Path::new(&target).is_absolute() {
        let base = forward(root)?;
        let base = base.strip_prefix("//?/").unwrap_or(&base).trim_end_matches('/');
        let target = target.strip_prefix("//?/").unwrap_or(&target);
        if !target.get(..base.len())?.eq_ignore_ascii_case(base) {
            return None;
        }
        target.get(base.len()..)?.strip_prefix('/')?
    } else {
        if target.starts_with('/') || target.contains(':') {
            return None;
        }
        parts.extend(
            from.strip_prefix(root)
                .ok()?
                .iter()
                .map(|s| s.to_str())
                .collect::<Option<Vec<_>>>()?,
        );
        &target
    };
    for part in rest.split('/') {
        match part {
            "." => continue,
            ".." => {
                parts.pop()?;
            }
            ".git" => parts.push(part),
            s if allowed(s) => parts.push(s),
            _ => return None,
        }
    }
    Some(parts.join("/"))
}
fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    }
}

fn selected(rel: &str, scopes: Option<&[String]>) -> bool {
    scopes.is_none_or(|items| {
        items
            .iter()
            .any(|top| allowed(top) && rel.split('/').next() == Some(top.as_str()))
    })
}

pub(crate) fn git_marker(
    root: &Path,
    work: &Path,
    rel: &str,
    directory: bool,
    scopes: Option<&[String]>,
) -> Option<(String, PathBuf)> {
    let dot = work.join(".git");
    let own = join(rel, ".git");
    if directory {
        return valid_common(&dot).then_some((own, dot));
    }
    let target = marker(&dot)?;
    let admin = pointer(root, work, target.strip_prefix("gitdir: ")?)?;
    let (common, id) = admin.rsplit_once("/worktrees/")?;
    if !allowed(id) {
        return None;
    }
    let parent = if common == ".git" {
        ""
    } else {
        common.strip_suffix("/.git")?
    };
    if !selected(parent, scopes) {
        return None;
    }
    let git = checked(root, parent, true).ok()?.join(".git");
    if !valid_common(&git) {
        return None;
    }
    let trees = git.join("worktrees");
    local(&trees, true).ok()?;
    let dir = trees.join(id);
    local(&dir, true).ok()?;
    if !head(&dir)
        || pointer(root, &dir, &marker(&dir.join("gitdir"))?)? != own
        || pointer(root, &dir, &marker(&dir.join("commondir"))?)? != common
    {
        return None;
    }
    Some((common.to_owned(), dir))
}

// 不运行被发现仓库的命令。仅显示已验证目录内的 HEAD 和普通松散引用。
fn branch_evidence(admin: &Path, common: &Path) -> Option<String> {
    let text = marker(&admin.join("HEAD"))?;
    if matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(format!("游离存档 · {}", &text[..8]));
    }
    let branch = text.strip_prefix("ref: refs/heads/")?;
    if branch.len() > 160 || !branch.split('/').all(allowed) {
        return None;
    }
    let mut p = common.join("refs");
    for d in ["heads"]
        .into_iter()
        .chain(branch.split('/').take(branch.matches('/').count()))
    {
        p.push(d);
        local(&p, true).ok()?;
    }
    let commit = marker(&p.join(branch.rsplit('/').next()?));
    let label = match commit {
        Some(h) if matches!(h.len(), 40 | 64) && h.bytes().all(|b| b.is_ascii_hexdigit()) => {
            format!(" · {}", &h[..8])
        }
        _ => " · 提交号未核实".to_owned(),
    };
    Some(format!("所在支线 · {branch}{label}"))
}

// 只为候选项提供线索。工程入口优先于预览与说明，同权重时才按文件数决定展示类型。
type Kind = (&'static str, &'static str, u8);
fn kind(name: &str) -> Option<Kind> {
    let low = name.to_lowercase();
    if matches!(
        low.as_str(),
        "cargo.toml"
            | "package.json"
            | "pyproject.toml"
            | "setup.py"
            | "go.mod"
            | "pom.xml"
            | "composer.json"
            | "build.gradle"
            | "build.gradle.kts"
            | "cmakelists.txt"
            | "makefile"
            | "pubspec.yaml"
            | "tauri.conf.json"
    ) {
        return Some(("软件", "工程入口", 100));
    }
    if low.ends_with(".model3.json") || low.ends_with(".vtube.json") || low.ends_with(".physics3.json") {
        return Some(("Live2D", "清单", 91));
    }
    if low.starts_with("~$") || low.starts_with('~') {
        return None;
    }
    let ext = low.rsplit_once('.').map(|(_, s)| s).unwrap_or_default();
    let found = match ext {
        "sln" | "slnx" | "csproj" | "vcxproj" | "code-workspace" | "uproject" | "godot" => {
            ("软件", "工程入口", 100)
        }
        "cmo3" | "can3" | "cmox" => ("Live2D", "工程", 96),
        "moc3" | "moc" => ("Live2D", "运行模型", 88),
        "skp" | "rvt" | "rfa" | "dwg" | "dxf" | "ifc" | "pln" | "pla" | "3dm" | "layout" | "dgn"
        | "lumion" | "tm" => ("建筑", "工程", 96),
        "skb" => ("建筑", "备份", 84),
        "blend" | "max" | "ma" | "mb" | "c4d" | "zpr" | "ztl" | "spp" | "hip" | "hiplc" => {
            ("三维", "工程", 94)
        }
        x if x.starts_with("blend") && x.len() > 5 && x[5..].bytes().all(|c| c.is_ascii_digit()) => {
            ("三维", "备份", 83)
        }
        "fbx" | "obj" | "glb" | "gltf" | "stl" | "vrm" | "vrma" | "usd" | "usda" | "usdc" | "usdz"
        | "pmx" | "abc" | "ply" => ("三维", "模型", 73),
        "drp" | "prproj" | "aep" | "aepx" | "veg" | "fcpxml" | "capcut" | "kdenlive" | "mlt" | "edl"
        | "otio" => ("视频", "工程", 95),
        "rpp" | "flp" | "aup" | "aup3" | "als" | "sesx" | "cpr" => ("音频", "工程", 92),
        "psd" | "psb" | "clip" | "kra" | "xcf" | "ai" | "aseprite" | "ase" | "afdesign" | "afphoto"
        | "cdr" | "fig" => ("图片", "工程", 81),
        "rs" | "c" | "cc" | "cpp" | "h" | "hpp" | "go" | "ts" | "tsx" | "cs" | "kt" | "java" | "jsx"
        | "vue" | "svelte" | "swift" | "dart" | "php" | "css" | "html" | "htm" => ("软件", "源码", 67),
        "py" | "ipynb" | "lua" | "js" | "mjs" | "cjs" | "ps1" | "psm1" | "bat" | "cmd" | "rb" | "sh"
        | "sql" | "ahk" => ("脚本", "源码", 66),
        "mp4" | "mov" | "avi" | "webm" | "mkv" | "mpg" | "mpeg" | "m4v" | "wmv" | "flv" | "mxf" | "mts" => {
            ("视频", "视频文件", 60)
        }
        "wav" | "mp3" | "flac" | "m4a" | "ogg" | "opus" | "wma" | "aac" | "aiff" | "mid" | "midi" => {
            ("音频", "声音文件", 55)
        }
        "png" | "jpg" | "jpeg" | "svg" | "bmp" | "gif" | "heic" | "webp" | "dng" | "cr2" | "nef" | "tif"
        | "tiff" | "hdr" | "exr" | "tga" | "avif" => ("图片", "图片文件", 45),
        "srt" | "ass" | "vtt" | "ssa" => ("视频", "字幕", 41),
        "ppt" | "pptx" | "pdf" | "doc" | "docx" | "odt" | "md" | "txt" | "csv" | "xls" | "xlsx" | "rst"
        | "rtf" | "tex" => ("文档", "文档", 30),
        "zip" | "7z" | "rar" if low.contains("live2d") => ("Live2D", "归档包", 68),
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" => ("其他", "归档包", 22),
        "json" if low == "draft_content.json" => ("视频", "工程", 95),
        "json" | "toml" | "yml" | "yaml" | "xml" | "tsv" | "jsonl" => ("其他", "清单", 12),
        _ if matches!(low.as_str(), "readme" | "license" | "changelog") => ("文档", "文档", 25),
        _ => return None,
    };
    Some(found)
}

fn version(name: &str, role: &str) -> String {
    let stem = name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name);
    let mut tags = vec![];
    let mut through = 0;
    for (i, c) in stem.char_indices() {
        if i < through {
            continue;
        }
        if tags.len() >= 3 {
            break;
        }
        let remaining = &stem[i..];
        if let Some(label) = [
            "尚未定稿",
            "未定稿",
            "非定稿",
            "非最终版",
            "非最终稿",
            "未交付",
            "待交付",
            "待确认",
            "已暂停",
            "已搁置",
            "最终版",
            "最终稿",
            "终版",
            "定稿",
            "旧版",
            "旧稿",
            "初稿",
            "草稿",
            "试验",
            "初版",
            "预览",
            "试读",
            "交付",
            "副本",
            "粗剪",
            "试作",
            "备份",
            "初审",
            "复审",
        ]
        .iter()
        .find(|label| remaining.starts_with(**label))
        {
            if !tags.iter().any(|s: &String| s.contains(label)) {
                tags.push((*label).to_owned());
            }
            through = i + label.len();
            continue;
        }
        if matches!(c, 'v' | 'V' | 'B' | 'b' | 'R' | 'r')
            && !stem[..i]
                .chars()
                .next_back()
                .is_some_and(|v| v.is_ascii_alphanumeric())
        {
            let number = &remaining[1..];
            let digits = number
                .bytes()
                .take_while(|d| d.is_ascii_digit() || *d == b'.')
                .count();
            let digits = number[..digits].trim_end_matches('.');
            if (1..=14).contains(&digits.len())
                && !digits.starts_with('.')
                && !digits.contains("..")
                && !number[digits.len()..].starts_with(|x: char| x.is_ascii_alphabetic())
            {
                tags.push(format!("{c}{digits}"));
            }
        }
        if let Some(prefix) = ["第", "方案", "版本"]
            .into_iter()
            .find(|p| remaining.starts_with(*p))
        {
            let tail = &remaining[prefix.len()..];
            let n: String = tail
                .chars()
                .take_while(|v| v.is_ascii_digit() || "零一二三四五六七八九十百甲乙丙丁ABC".contains(*v))
                .take(6)
                .collect();
            let suffix = tail[n.len()..].chars().next().filter(|v| "版稿审".contains(*v));
            if !n.is_empty() && (prefix != "第" || suffix.is_some()) {
                tags.push(format!(
                    "{prefix}{n}{}",
                    suffix.map(String::from).unwrap_or_default()
                ));
            }
        }
    }
    if role == "备份" && !tags.iter().any(|t| t == "备份") {
        tags.push("备份".into())
    }
    tags.join(" · ")
}

// 只核对同目录的运行模型引用。越界、不可读和语法无效都记为未核实，不能伪造为缺失。
fn missing_model(root: &Path, rel: &str, name: &str) -> Result<Option<String>, ()> {
    let p = checked(root, &join(rel, name), false).map_err(|_| ())?;
    let mut raw = Vec::new();
    const LIMIT: u64 = 128 * 1024;
    single_file(&p)
        .map_err(|_| ())?
        .take(LIMIT + 1)
        .read_to_end(&mut raw)
        .map_err(|_| ())?;
    if raw.len() as u64 > LIMIT {
        return Err(());
    }
    let json: Value =
        serde_json::from_slice(raw.strip_prefix(&[239, 187, 191]).unwrap_or(&raw)).map_err(|_| ())?;
    let target = json["FileReferences"]["Moc"].as_str().ok_or(())?;
    let target = target.strip_prefix("./").unwrap_or(target);
    if !allowed(target) || !target.to_ascii_lowercase().ends_with(".moc3") {
        return Err(());
    }
    let path = join(rel, target);
    let dir = checked(root, rel, true).map_err(|_| ())?;
    match fs::symlink_metadata(dir.join(target)) {
        Ok(m) if m.is_file() && m.file_attributes() & RESTRICTED == 0 => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Some(path)),
        _ => Err(()),
    }
}

#[cfg(test)]
pub fn step(root: &Path, relative: &str) -> Result<Step, String> {
    scan_one(root, relative, None)
}

pub fn step_scoped(root: &Path, relative: &str, scopes: &[String]) -> Result<Step, String> {
    scan_one(root, relative, Some(scopes))
}

fn scan_one(root: &Path, relative: &str, scopes: Option<&[String]>) -> Result<Step, String> {
    let rel = if relative == "." { "" } else { relative };
    if !selected(rel, scopes) {
        return Err(DENIED.into());
    }
    let dir = checked(root, rel, true)?;
    let rd = fs::read_dir(&dir).map_err(|_| NOT_LOCAL)?;
    let mut reasons = BTreeSet::<&str>::new();
    let mut scores = std::collections::BTreeMap::<&str, (u8, usize)>::new();
    let mut out = Step::default();
    let mut git = None;
    let mut branch = None;
    let mut git_seen = false;
    let mut missing = BTreeSet::new();
    let mut files = vec![];
    for entry in rd {
        let Ok(entry) = entry else {
            out.skipped += 1;
            reasons.insert(NOT_LOCAL);
            continue;
        };
        let Ok(name) = entry.file_name().into_string() else {
            out.skipped += 1;
            reasons.insert("遇到不可识别的文件名，已跳过");
            continue;
        };
        let is_git = name.eq_ignore_ascii_case(".git");
        if !is_git && !allowed(&name) {
            out.skipped += 1;
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            out.skipped += 1;
            reasons.insert(NOT_LOCAL);
            continue;
        };
        if meta.file_attributes() & RESTRICTED != 0 {
            out.skipped += 1;
            reasons.insert("发现链接、离线文件或云占位，未展开");
            continue;
        }
        if is_git {
            git_seen = true;
            if let Some((common, admin)) = git_marker(root, &dir, rel, meta.is_dir(), scopes) {
                let primary=common.strip_suffix("/.git").and_then(|folder|checked(root,folder,true).ok()).map(|p|p.join(".git"));
                branch = branch_evidence(&admin, primary.as_deref().unwrap_or(&admin));
                git = Some(common);
            }
            if git.is_none() {
                out.skipped += 1;
                reasons.insert(BAD_GIT);
            }
            continue;
        }
        if meta.is_dir() {
            if hidden_container(&entry.path(), &name) {
                out.skipped += 1;
                continue;
            }
            out.children.push(join(rel, &name));
            continue;
        }
        if !meta.is_file() {
            out.skipped += 1;
            continue;
        }
        let Some((category, role, weight)) = kind(&name) else {
            out.skipped += 1;
            continue;
        };
        if name.to_ascii_lowercase().ends_with(".model3.json") {
            match missing_model(root, rel, &name) {
                Ok(Some(path)) => {
                    missing.insert(path);
                }
                Ok(None) => {}
                Err(()) => {
                    reasons.insert("Live2D 清单不可读、过大、格式异常或模型不在本目录，未核实");
                }
            }
        }
        let count = scores.entry(category).or_default();
        count.0 = count.0.max(weight);
        count.1 += 1;
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or_default();
        files.push(
            json!({"path":join(rel,&name),"name":name,"size":meta.len(),"modified":modified,
            "kind":category,"role":role,"version":version(&name,role)}),
        );
    }
    out.warnings = reasons
        .into_iter()
        .map(|v| {
            if rel.is_empty() {
                v.to_owned()
            } else {
                format!("{rel} · {v}")
            }
        })
        .collect();
    out.children.sort();
    if git_seen || !files.is_empty() {
        files.sort_unstable_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        let mut evidence = vec![];
        if let Some(common) = &git {
            evidence.push(
                if *common == join(rel, ".git") {
                    "Git 主仓结构已核对"
                } else {
                    "Git 工作树双向链接已核对"
                }
                .to_owned(),
            );
            if let Some(hint) = branch {
                evidence.push(hint)
            }
        } else if git_seen {
            evidence.push(BAD_GIT.to_owned())
        }
        let primary = scores
            .iter()
            .max_by_key(|(_, score)| *score)
            .map(|(&k, _)| k)
            .unwrap_or("其他");
        for (category, (_, count)) in &scores {
            evidence.push(format!("{category}类文件 {count} 项"));
        }
        if !missing.is_empty() {
            evidence.push(format!("Live2D 清单所列同目录模型缺少 {} 项", missing.len()));
        }
        let label = dir.file_name().and_then(|v| v.to_str()).unwrap_or("根目录");
        out.item = Some(
            json!({"path":rel,"name":label,"kind":primary,"git":git,"gitMarker":git_seen,"files":files,"evidence":evidence,"missingRefs":missing}),
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::tests::Dir;

    #[test]
    fn 目录一次一步分类及历史线索() {
        let d = Dir::plain();
        let examples = [
            ("A", "Cargo.toml", "软件"),
            ("B", "仓管.PY", "脚本"),
            ("C", "快剪_最终版.mp4", "视频"),
            ("D", "会议楼_方案二.SKP", "建筑"),
            ("E", "风车_旧稿.blend1", "三维"),
            ("F", "小雨.cmo3", "Live2D"),
            ("G", "设计_v1.2.PSD", "图片"),
            ("H", "试读.wav", "音频"),
            ("I", "第三稿.docx", "文档"),
            ("J", "明天_B03_交付.7z", "其他"),
        ];
        for (folder, name, _) in examples {
            d.w(&join(folder, name), "sample")
        }
        d.w("A/src/main.rs", "fn main(){}");
        d.w("C/配音/样本.wav", "sample");
        d.w("F/预览.png", "sample");
        let first = step(&d.0, "").unwrap();
        assert!(first.item.is_none());
        assert_eq!(first.children.len(), examples.len());
        for (folder, name, k) in examples {
            let next = step(&d.0, folder).unwrap();
            let v = next.item.unwrap();
            assert_eq!(v["kind"], k);
            assert_eq!(v["path"], folder);
            let row = v["files"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["name"] == name)
                .unwrap();
            assert_eq!(row["path"], join(folder, name));
            assert_eq!(row["size"], 6);
            if ["C", "D", "E", "G", "I", "J"].contains(&folder) {
                assert!(!row["version"].as_str().unwrap().is_empty());
            }
            if folder == "A" {
                assert_eq!(next.children, ["A/src"])
            }
        }
        assert_eq!(version("设计_v1.2.PSD", "工程"), "v1.2");
        assert_eq!(version("导出_最终版.mp4", "视频文件"), "最终版");
        assert_eq!(version("明天_B03_交付.7z", "归档包"), "B03 · 交付");
        assert_eq!(version("live2d.psd", "工程"), "");
        assert_eq!(version("B03_尚未定稿.mov", "视频文件"), "B03 · 尚未定稿");
        assert_eq!(version("非最终版_未交付.docx", "文档"), "非最终版 · 未交付");
    }

    #[test]
    fn 不泄漏排除项且拒绝不安全路径() {
        let d = Dir::plain();
        for f in [
            "node_modules/丢弃/package.json",
            "windows/system32/x.txt",
            ".ssh/id_rsa",
            "密码仓/稿.md",
            "credentials.json",
            ".env",
            "AppData/Local/x.md",
            "私密/私事.md",
            "dist/index.html",
            "临时.log",
        ] {
            d.w(f, "not for discovery");
            assert!(safe_file(&d.0, f).is_err());
        }
        d.w("项目/a.md", "ok");
        let found = step(&d.0, "").unwrap();
        assert_eq!(found.children, ["项目"]);
        assert!(found.item.is_none());
        assert!(found.skipped >= 10);
        for invalid in [
            "../外部",
            "C:/",
            "C:项目",
            "./项目",
            "项目/..",
            "项目//空",
            "项目\\..\\项目",
            "项目/a.md:流",
            "项目/.git",
            "不见了",
            "项目/aux.txt",
        ] {
            assert!(step(&d.0, invalid).is_err());
            assert!(safe_file(&d.0, invalid).is_err());
        }
        assert!(safe_file(&d.0, "项目/a.md")
            .unwrap()
            .metadata()
            .unwrap()
            .is_file());
        assert!(safe_file(&d.0, "项目").is_err());
    }

    #[test]
    fn 工作树容器与其他安装的同名目录不能当作外部项目() {
        let d = Dir::plain();
        d.w("独立工作树/示例/稿.md", "内部稿");
        d.w("另一程序/本机数据/程序系列", "合成");
        d.w("另一程序/独立工作树/.git", "gitdir: 伪指针");
        d.w("另一程序/独立工作树/稿.md", "其他项目");
        assert_eq!(step(&d.0, "").unwrap().children, ["另一程序"]);
        assert!(step(&d.0, "另一程序").unwrap().children.is_empty());
        assert!(safe_file(&d.0, "独立工作树/示例/稿.md").is_err());
        assert!(safe_file(&d.0, "另一程序/独立工作树/稿.md").is_err());
    }

    #[test]
    fn 真仓嵌套工作树读取后引用和暂存区不变() {
        let d = Dir::plain();
        let main = d.0.join("正式");
        let nested = main.join("另一个项目");
        let tree = d.0.join("试验位置");
        d.w("正式/另一个项目/index.html", "ok");
        d.w("正式/guide.md", "ok");
        for (p, f) in [(&main, "guide.md"), (&nested, "index.html")] {
            gitops::must(p, &["init", "--template=", "-q", "-b", "main"], None).unwrap();
            gitops::must(p, &["add", "--", f], None).unwrap();
            gitops::must(
                p,
                &[
                    "-c",
                    "user.name=CanvasTest",
                    "-c",
                    "user.email=sample@example.invalid",
                    "-c",
                    "core.hooksPath=NUL",
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "-m",
                    "静态链接样本",
                ],
                None,
            )
            .unwrap();
        }
        gitops::must(
            &main,
            &[
                "-c",
                "core.hooksPath=NUL",
                "worktree",
                "add",
                "-q",
                "-b",
                "备用",
                "--",
                tree.to_str().unwrap(),
                "HEAD",
            ],
            None,
        )
        .unwrap();
        let index = fs::read(main.join(".git/index")).unwrap();
        let refs = gitops::line(&main, &["show-ref"]);
        let a = step(&d.0, "正式").unwrap();
        assert_eq!(a.item.unwrap()["git"], "正式/.git");
        assert_eq!(a.children, ["正式/另一个项目"]);
        assert_eq!(
            step(&d.0, "正式/另一个项目").unwrap().item.unwrap()["git"],
            "正式/另一个项目/.git"
        );
        assert_eq!(step(&d.0, "试验位置").unwrap().item.unwrap()["git"], "正式/.git");
        assert_eq!(index, fs::read(main.join(".git/index")).unwrap());
        assert_eq!(refs, gitops::line(&main, &["show-ref"]));
    }

    #[test]
    fn 静态双向验证拒绝失效和越界指针() {
        let d = Dir::plain();
        for f in [
            "源/.git/objects/占位",
            "源/.git/refs/占位",
            "源/.git/HEAD",
            "源/.git/worktrees/demo/HEAD",
        ] {
            d.w(f, "ref: refs/heads/main\n")
        }
        d.w("分身/.git", "gitdir: ../源/.git/worktrees/demo\n");
        d.w("源/.git/worktrees/demo/commondir", "../..\n");
        d.w("源/.git/worktrees/demo/gitdir", "../../../../分身/.git\n");
        assert_eq!(step(&d.0, "分身").unwrap().item.unwrap()["git"], "源/.git");
        d.w("源/.git/worktrees/demo/gitdir", "../../../../另一个/.git\n");
        assert!(step(&d.0, "分身").unwrap().item.unwrap()["git"].is_null());
        for target in [
            "../../外部/.git/worktrees/b",
            "//server/share/team/.git/worktrees/a",
            "\\\\?\\UNC\\host\\folder",
            "D:/private/.git/worktrees/sample",
        ] {
            d.w("分身/.git", &format!("gitdir: {target}"));
            let result = step(&d.0, "分身").unwrap();
            assert!(result.item.unwrap()["git"].is_null());
            assert_eq!(result.warnings, [format!("分身 · {BAD_GIT}")]);
        }
    }

    #[test]
    fn 工作树只在本轮授权的区域内追溯() {
        let d = Dir::plain();
        let one = vec!["旧档盘".to_owned()];
        let both = vec!["旧档盘".to_owned(), "工作盘".to_owned()];
        for f in [
            "工作盘/源/.git/objects/占位",
            "工作盘/源/.git/refs/占位",
            "工作盘/源/.git/HEAD",
            "工作盘/源/.git/worktrees/demo/HEAD",
        ] {
            d.w(f, "ref: refs/heads/main\n")
        }
        d.w(
            "旧档盘/分身/.git",
            "gitdir: ../../工作盘/源/.git/worktrees/demo\n",
        );
        d.w("工作盘/源/.git/worktrees/demo/commondir", "../..\n");
        d.w(
            "工作盘/源/.git/worktrees/demo/gitdir",
            "../../../../../旧档盘/分身/.git\n",
        );
        d.w("旧档盘2/其他.md", "另一个目录");
        for rel in ["旧档盘2", "工作盘/源", "旧档盘/../工作盘", ""] {
            assert!(step_scoped(&d.0, rel, &one).is_err());
        }
        assert!(step_scoped(&d.0, "旧档盘/分身", &one).unwrap().item.unwrap()["git"].is_null());
        let result = step_scoped(&d.0, "旧档盘/分身", &both).unwrap();
        assert_eq!(result.item.unwrap()["git"], "工作盘/源/.git");
        assert!(step_scoped(&d.0, "旧档盘/分身", &[]).is_err());
    }

    #[test]
    fn 同目录模型清单区分缺件和无法核实() {
        let d = Dir::plain();
        let manifest = |name: &str| json!({"FileReferences":{"Moc":name}}).to_string();
        d.w("模型/角色.model3.json", &manifest("角色.moc3"));
        d.w("模型/副本.model3.json", &manifest("./角色.moc3"));
        d.w("模型/不可读.model3.json", "{坏");
        d.w("模型/越界.model3.json", &manifest("../越界.moc3"));
        d.w(
            "模型/过大.model3.json",
            &format!("{}{}", manifest("另一个.moc3"), " ".repeat(128 * 1024)),
        );
        let summary = step(&d.0, "模型").unwrap();
        assert!(!summary.warnings.is_empty());
        assert_eq!(summary.item.unwrap()["missingRefs"], json!(["模型/角色.moc3"]));
        d.w("模型/角色.moc3", "placeholder");
        assert_eq!(
            step(&d.0, "模型").unwrap().item.unwrap()["missingRefs"],
            json!([])
        );
    }

    #[test]
    fn 超长路径和硬链接() {
        let d = Dir::plain();
        let dir = vec!["一个很长的层级名称"; 32].join("/");
        let f = join(&dir, "稿子.md");
        d.w(&f, "内容");
        assert_eq!(step(&d.0, &dir).unwrap().item.unwrap()["files"][0]["path"], f);
        assert!(safe_file(&d.0, &f).is_ok());
        fs::hard_link(d.0.join(&f), d.0.join("硬链接.md")).unwrap();
        assert!(safe_file(&d.0, "硬链接.md").is_err());
    }
}
