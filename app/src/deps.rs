//! 在隔离发现库内静态解析依赖。只接受规范化的相对路径，永不执行或下载被引用内容。
//! 资产声明约束覆盖方式；引用证据未知的项目不能单凭文件存在就认定可重开。
use crate::{discovery, managed};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io::Read,
    os::windows::fs::MetadataExt,
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_UNPINNED,
};

const LIMIT: usize = 2 << 20;
const READ_BUDGET: usize = 32 << 20;
const LINKS: usize = 20000;
const TOO_MANY: &str = "依赖过多，请缩小样本范围后重试。";
const LINK_FLAGS: u32 = FILE_ATTRIBUTE_OFFLINE
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
    | FILE_ATTRIBUTE_RECALL_ON_OPEN
    | FILE_ATTRIBUTE_REPARSE_POINT
    | FILE_ATTRIBUTE_UNPINNED;
const UNRESOLVED: &str = "引用格式不明确或为动态生成，未执行脚本。";
const EXTERNAL: &str = "引用在样本范围外、含私密路径或无法安全定位，未读取。";

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
fn parent(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(d, _)| d)
}
fn html_decode(raw: &str) -> Option<String> {
    let raw = raw.replace("&amp;", "&");
    if raw.contains("&#") {
        return None;
    }
    let mut bytes = vec![];
    let mut src = raw.bytes();
    while let Some(ch) = src.next() {
        if ch == b'%' {
            let a = char::from(src.next()?).to_digit(16)?;
            let b = char::from(src.next()?).to_digit(16)?;
            bytes.push((16 * a + b) as u8);
        } else {
            bytes.push(ch)
        }
    }
    String::from_utf8(bytes).ok()
}

// 未完成词法核对前不访问文件系统。禁止驱动器、网络位置、备用数据流、设备名及越界。
fn normalized(scopes: &BTreeSet<String>, from: &str, raw: &str) -> Option<String> {
    if raw.is_empty() || raw.len() > 32000 || raw.starts_with(['/', '\\']) || raw.contains(':') {
        return None;
    }
    let mut components: Vec<_> = parent(from).split('/').filter(|s| !s.is_empty()).collect();
    for part in raw.split(['/', '\\']) {
        match part {
            "." => {}
            ".." => {
                components.pop()?;
            }
            s if discovery::allowed(s) => components.push(s),
            _ => return None,
        }
    }
    if components.len() < 2 || !scopes.contains(components[0]) {
        return None;
    }
    Some(components.join("/"))
}

fn safe_directory(root: &Path, relative: &str) -> bool {
    !relative.is_empty()&&relative!="."&&discovery::checked(root,relative,true).is_ok()
}

fn missing(root: &Path, path: &str) -> bool {
    // 顶层不在线只表示未核实，不能报告删除；中间目录遇到联接或权限不足立即停止。
    let Ok((mut actual,path))=crate::places::resolve(root,path) else{return false};
    let scoped=actual!=root;
    for (i, part) in path.split('/').enumerate() {
        actual.push(part);
        match actual.symlink_metadata() {
            Ok(m) if m.file_attributes() & LINK_FLAGS != 0 => return false,
            Ok(_) => {}
            Err(e) => return (scoped||i != 0) && e.kind() == std::io::ErrorKind::NotFound,
        }
    }
    false
}

fn ext(path: &str) -> String {
    path.rsplit_once('.')
        .map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}
fn role_hint<'a>(path: &str, role: &'a str) -> &'a str {
    match ext(path).as_str() {
        "ttf" | "otf" | "woff" | "woff2" => "字体",
        "wav" | "ogg" | "mp3" | "flac" | "aac" | "m4a" => "音轨",
        "srt" | "vtt" | "ass" | "ssa" => "字幕",
        "moc3" | "gltf" | "glb" | "obj" | "fbx" => "模型",
        "css" => "样式",
        "js" | "mjs" => "脚本",
        _ if role.is_empty() => "素材",
        _ => role,
    }
}
fn native(path: &str) -> bool {
    matches!(
        ext(path).as_str(),
        "blend"
            | "max"
            | "ma"
            | "mb"
            | "c4d"
            | "skp"
            | "dwg"
            | "rvt"
            | "drp"
            | "prproj"
            | "aep"
            | "cmo3"
            | "psd"
            | "psb"
            | "clip"
            | "fcpxml"
            | "kdenlive"
            | "veg"
            | "mlt"
            | "flp"
            | "sesx"
            | "als"
    )
}

#[derive(Default)]
struct Entry {
    role: String,
    via: BTreeSet<String>,
    status: &'static str,
    reason: &'static str,
    size: u64,
    required: bool,
    declared: bool,
    cache: bool,  // 显式依赖覆盖按扩展名推定的默认值
    direct: bool, // 有 HTML/CSS/model3 中的实际引用，不能由可选声明降低优先级
}
struct Graph<'a> {
    root: &'a Path,
    scopes: BTreeSet<String>,
    spelling: BTreeMap<String, String>,
    rows: BTreeMap<String, Entry>,
    queue: VecDeque<String>,
    full: bool,
    count: usize,
    budget: usize,
}
impl Graph<'_> {
    fn risk(&mut self, from: &str, role: &str, required: bool, why: &'static str) {
        // 绝对路径、参数、网址和未核实的报错文本都不能泄漏到摘要。
        let p = format!("{from} · {role}");
        let e = self.rows.entry(p).or_default();
        e.role = role.to_owned();
        e.required |= required;
        e.via.insert(from.to_owned());
        e.status = if role == "缓存" { "excluded" } else { "unknown" };
        e.reason = why;
    }
    fn add(
        &mut self,
        from: &str,
        raw: &str,
        role: &str,
        required: bool,
        declared: bool,
    ) -> Result<(), String> {
        self.count += 1;
        if self.count > LINKS {
            return Err(TOO_MANY.into());
        }
        let Some(p) = normalized(&self.scopes, from, raw) else {
            if role == "缓存" {
                self.risk(from, "缓存", false, "缓存不纳入工程备份。")
            } else {
                self.risk(
                    if from.is_empty() { "项目" } else { from },
                    "外部引用",
                    required,
                    EXTERNAL,
                )
            }
            return Ok(());
        };
        // Windows 默认按大小写不敏感匹配。清单中的不同拼写不能产生两个恢复目标。
        let p = self.spelling.entry(p.to_lowercase()).or_insert(p).clone();
        let fresh = !self.rows.contains_key(&p);
        let entry = self.rows.entry(p.clone()).or_default();
        if from.is_empty() {
            if fresh {
                entry.role = role_hint(&p, role).into();
                entry.required = required
            }
        } else {
            entry.via.insert(from.into());
            if declared {
                if !entry.declared && !entry.direct {
                    entry.required = false
                }
                entry.declared = true;
                entry.cache |= role == "缓存";
                entry.role = role.to_owned();
            } else {
                entry.direct = true;
                if !entry.declared {
                    entry.role = role_hint(&p, role).into()
                }
            }
            entry.required |= required;
        }
        if fresh {
            // 优先读通用声明，避免先打开已明确排除的缓存。
            if p.to_ascii_lowercase().ends_with("/工程依赖.json") {
                self.queue.push_front(p)
            } else {
                self.queue.push_back(p)
            }
        }
        Ok(())
    }
    fn declaration(&mut self, from: &str, v: &Value) -> Result<(), String> {
        let Some(files) = v["files"].as_array() else {
            self.risk(from, "清单结构", true, UNRESOLVED);
            return Ok(());
        };
        for f in files {
            let Some(path) = f["path"].as_str() else {
                self.risk(from, "清单结构", true, UNRESOLVED);
                continue;
            };
            let role = match text(f, "role") {
                "工程" | "工程入口" | "模型" | "交付" | "交付物" | "素材" | "字体" | "音轨" | "字幕"
                | "脚本" | "文档" | "上游" | "源件" | "过程" | "缓存" | "可选" | "清单" | "纹理" | "场景"
                | "源码" => text(f, "role"),
                _ => "素材",
            };
            if f.get("required").is_some() && !f["required"].is_boolean() {
                self.risk(from, "清单结构", true, UNRESOLVED)
            }
            let required = f["required"]
                .as_bool()
                .unwrap_or(!matches!(role, "过程" | "缓存" | "可选"));
            self.add(from, path, role, required, true)?;
        }
        if let Some(sw) = v.get("software") {
            if !sw.as_array().is_some_and(|a| a.is_empty()) {
                self.risk(
                    from,
                    "外部软件",
                    true,
                    "清单声明了外部软件，仅恢复文件无法核实软件、插件或运行环境。",
                );
            }
        }
        Ok(())
    }
    fn live(&mut self, from: &str, v: &Value) -> Result<(), String> {
        let refs = &v["FileReferences"];
        if text(refs, "Moc").is_empty() {
            self.risk(from, "运行模型清单", true, UNRESOLVED)
        }
        for (k, role) in [
            ("Moc", "模型"),
            ("Pose", "姿态"),
            ("Physics", "物理"),
            ("UserData", "用户数据"),
            ("DisplayInfo", "显示配置"),
        ] {
            if let Some(value) = refs.get(k) {
                self.add(from, value.as_str().unwrap_or(""), role, true, false)?
            }
        }
        for (k, role) in [("Textures", "纹理"), ("Expressions", "表情")] {
            if let Some(value) = refs.get(k) {
                if let Some(items) = value.as_array() {
                    for f in items {
                        self.add(
                            from,
                            if k == "Expressions" {
                                text(f, "File")
                            } else {
                                f.as_str().unwrap_or("")
                            },
                            role,
                            true,
                            false,
                        )?
                    }
                } else {
                    self.risk(from, "运行模型清单", true, UNRESOLVED)
                }
            }
        }
        if let Some(groups) = refs.get("Motions") {
            if let Some(groups) = groups.as_object() {
                for group in groups.values() {
                    if let Some(items) = group.as_array() {
                        for motion in items {
                            self.add(from, text(motion, "File"), "动作", true, false)?;
                            if motion.get("Sound").is_some() {
                                self.add(from, text(motion, "Sound"), "音轨", true, false)?
                            }
                        }
                    } else {
                        self.risk(from, "运行模型清单", true, UNRESOLVED)
                    }
                }
            } else {
                self.risk(from, "运行模型清单", true, UNRESOLVED)
            }
        }
        Ok(())
    }

    fn web_ref(&mut self, from: &str, raw: &str) -> Result<(), String> {
        let raw = raw.trim();
        if raw.starts_with('#') || raw.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("data:")) {
            return Ok(());
        }
        if raw.contains(['{', '}', '+']) || raw.to_ascii_lowercase().contains("var(") {
            self.risk(from, "动态引用", true, UNRESOLVED);
            return Ok(());
        }
        let path = html_decode(raw.split(['?', '#']).next().unwrap_or_default()).unwrap_or_default();
        self.add(from, &path, "素材", true, false)
    }
    fn css(&mut self, from: &str, source: &str) -> Result<(), String> {
        let lower = source.to_ascii_lowercase();
        let mut p = 0;
        while p < source.len() {
            let rest = &lower[p..];
            let Some(i) = rest.find(['u', '@', '/', '"', '\'']) else {
                break;
            };
            p += i;
            let s = &lower[p..];
            if s.starts_with("/*") {
                let Some(n) = s.find("*/") else {
                    self.risk(from, "样式解析", true, UNRESOLVED);
                    break;
                };
                p += n + 2;
                continue;
            }
            if matches!(s.as_bytes()[0], b'"' | b'\'') {
                let Some(end) = s[1..].find(&s[..1]) else {
                    self.risk(from, "样式解析", true, UNRESOLVED);
                    break;
                };
                p += end + 2;
                continue;
            }
            let (token, bracket) = if s.starts_with("url(") {
                (4, true)
            } else if s.starts_with("@import") {
                (7, false)
            } else {
                p += 1;
                continue;
            };
            p += token;
            let val = source[p..].trim_start();
            if !bracket && !val.starts_with(['\'', '"']) {
                continue;
            }
            let Some((raw, n)) = read_value(val, ')') else {
                self.risk(from, "样式解析", true, UNRESOLVED);
                break;
            };
            p = source.len() - val.len() + n;
            self.web_ref(from, raw)?;
        }
        Ok(())
    }
    fn html(&mut self, from: &str, source: &str) -> Result<(), String> {
        let lower = source.to_ascii_lowercase();
        let mut p = 0;
        while let Some(start) = source[p..].find('<') {
            p += start + 1;
            if lower[p..].starts_with("!--") {
                let Some(n) = lower[p..].find("-->") else {
                    self.risk(from, "页面解析", true, UNRESOLVED);
                    break;
                };
                p += n + 3;
                continue;
            }
            let Some(end) = source[p..].find('>') else {
                self.risk(from, "页面解析", true, UNRESOLVED);
                break;
            };
            let mut inside = source[p..p + end].trim();
            let tag = inside.split_whitespace().next().unwrap_or_default();
            inside = &inside[tag.len()..];
            let tag = tag.to_ascii_lowercase();
            p += end + 1;
            if tag.starts_with(['!', '/']) {
                continue;
            }
            if tag == "base" {
                self.risk(from, "基准路径", true, "页面另设基准地址，需人工核对相对引用。");
                continue;
            }
            while !inside.trim_start().is_empty() {
                inside = inside.trim_start();
                let len = inside
                    .find(|c: char| c.is_whitespace() || c == '=')
                    .unwrap_or(inside.len());
                let attr = inside[..len].to_ascii_lowercase();
                inside = inside[len..].trim_start();
                let Some(value) = inside.strip_prefix('=') else {
                    continue;
                };
                let value = value.trim_start();
                let Some((raw, n)) = read_value(value, ' ') else {
                    self.risk(from, "页面解析", true, UNRESOLVED);
                    break;
                };
                inside = &value[n..];
                match attr.as_str() {
                    "style" => self.css(from, raw)?,
                    "src" | "href" | "poster" | "xlink:href" => self.web_ref(from, raw)?,
                    "data" if tag == "object" => self.web_ref(from, raw)?,
                    "srcset" if !raw.starts_with("data:") => {
                        for item in raw.split(',') {
                            if let Some(path) = item.split_whitespace().next() {
                                self.web_ref(from, path)?
                            }
                        }
                    }
                    _ => {}
                }
            }
            if matches!(tag.as_str(), "script" | "style") {
                let Some(close) = lower[p..].find(&format!("</{tag}")) else {
                    self.risk(from, "页面解析", true, UNRESOLVED);
                    break;
                };
                if tag == "style" {
                    self.css(from, &source[p..p + close])?
                } else if !source[p..p + close].trim().is_empty() {
                    self.risk(from, "脚本引用", true, UNRESOLVED)
                }
                p += close;
            }
        }
        Ok(())
    }
    fn inspect(&mut self, path: &str) -> Result<(), String> {
        let e = self.rows.get_mut(path).unwrap();
        if e.cache {
            e.status = "excluded";
            e.reason = "缓存不纳入工程备份。";
            return Ok(());
        }
        let Ok(file) = discovery::safe_file(self.root, path) else {
            if missing(self.root, path) {
                e.status = "missing";
                e.reason = "引用位置未找到文件。"
            } else {
                e.status = "unknown";
                e.reason = "目录或文件不可读、离线、为链接或无法确认。"
            }
            return Ok(());
        };
        let meta = file.metadata().map_err(|_| "依赖元数据读取失败")?;
        let size = meta.len();
        e.size = size;
        e.status = "ok";
        e.reason = if e.via.is_empty() {
            "已核对本地普通文件。"
        } else {
            "静态引用在本地存在。"
        };
        let suffix = ext(path);
        let doc = matches!(
            suffix.as_str(),
            "css"
                | "html"
                | "htm"
                | "json"
                | "ini"
                | "xml"
                | "yaml"
                | "yml"
                | "toml"
                | "cfg"
                | "js"
                | "txt"
                | "md"
                | "csv"
                | "py"
                | "rs"
                | "ts"
                | "ps1"
                | "bat"
                | "cmd"
                | "sql"
                | "srt"
                | "ass"
                | "vtt"
                | "jsonl"
        );
        if !doc && size > 4096 {
            return Ok(());
        }
        if size > LIMIT as u64 || size > self.budget as u64 {
            e.status = "unknown";
            e.reason = "清单或文本超过安全读取预算，未核对内容。";
            return Ok(());
        }
        let mut bytes = Vec::new();
        (&file)
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "依赖读取失败，请稍后重试。")?;
        if bytes.len() as u64 != size
            || meta.modified().ok() != file.metadata().ok().and_then(|m| m.modified().ok())
        {
            return Err("分析期间文件发生变化，请重新盘点。".into());
        }
        self.budget = self.budget.saturating_sub(bytes.len());
        let Ok(data) = std::str::from_utf8(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes)) else {
            if doc {
                e.status = "unknown";
                e.reason = "文本编码无法安全读取，未检查潜在敏感内容。"
            }
            return Ok(());
        };
        if data.starts_with("version https://git-lfs.github.com/spec/v1") {
            e.status = "unknown";
            e.role = "Git LFS 指针".into();
            e.reason = "仅有 Git LFS 指针，未核实素材实体。";
            return Ok(());
        }
        if data.lines().any(unsafe_text) {
            e.status = "excluded";
            e.reason = "发现疑似敏感内容，未纳入备份。";
            return Ok(());
        }
        let lower = path.to_ascii_lowercase();
        if lower.ends_with("/工程依赖.json") || lower.ends_with(".model3.json") {
            match serde_json::from_str(data) {
                Ok(v) if lower.ends_with(".model3.json") => self.live(path, &v)?,
                Ok(v) => self.declaration(path, &v)?,
                Err(_) => self.risk(path, "清单解析", true, "清单损坏、超深或不符合 JSON 格式。"),
            }
        } else if suffix == "css" {
            self.css(path, data)?
        } else if matches!(suffix.as_str(), "html" | "htm") {
            self.html(path, data)?
        } else if matches!(suffix.as_str(), "js" | "mjs" | "jsx" | "ts")
            && ["fetch(", ".src=", ".src =", "import(", "require("]
                .iter()
                .any(|s| data.contains(s))
        {
            self.risk(path, "脚本引用", true, UNRESOLVED)
        }
        Ok(())
    }
    fn finish(mut self) -> Vec<Value> {
        let mut opaque = vec![];
        for (p, e) in &self.rows {
            if native(p) && !e.declared && e.status == "ok" && (e.required || self.full) {
                opaque.push((p.clone(), e.required));
            }
        }
        for (p, required) in opaque {
            self.risk(
                &p,
                "原生工程引用",
                required,
                "原生工程内部引用未解析，也未提供覆盖该工程的资产声明。",
            )
        }
        self.rows
            .into_iter()
            .map(|(path, e)| {
                let required = e.required;
                let (status, reason) = if e.cache {
                    ("excluded", "缓存不纳入工程备份。")
                } else if !self.full && !required && e.status == "ok" {
                    ("excluded", "标准保护跳过未被必需引用的可选或过程文件。")
                } else {
                    (e.status, e.reason)
                };
                json!({"path":path,"required":required,"role":e.role,"via":e.via,
                "status":status,"reason":reason,"size":e.size,"included":status=="ok"})
            })
            .collect()
    }
}

fn read_value(s: &str, term: char) -> Option<(&str, usize)> {
    match s.as_bytes().first()? {
        b'\'' | b'"' => {
            let end = s[1..].find(&s[..1])?;
            Some((&s[1..end + 1], end + 2))
        }
        _ => {
            let n = if term == ' ' {
                s.find(char::is_whitespace).unwrap_or(s.len())
            } else {
                s.find(term)?
            };
            (n > 0).then_some((s[..n].trim(), n))
        }
    }
}

// 复用项目的敏感文本检查，不让超长压缩行规避检查，也不把普通压缩 JSON 一律当作敏感。
fn unsafe_text(s: &str) -> bool {
    let mut start = 0;
    loop {
        let mut end = (start + 8192).min(s.len());
        while !s.is_char_boundary(end) {
            end -= 1
        }
        if managed::check_message(&s[start..end]).is_err() {
            return true;
        }
        if end == s.len() {
            return false;
        }
        start = end - 96;
        while !s.is_char_boundary(start) {
            start -= 1
        }
    }
}

pub fn analyze(root: &Path, detail: &Value, policy: &str) -> Result<Vec<Value>, String> {
    if !matches!(policy, "B" | "C") {
        return Err("请选择标准或完整保护。".into());
    }
    let locations = detail["locations"].as_array().ok_or("项目没有已登记位置")?;
    let scopes = if let Some(items) = detail["scopes"].as_array() {
        items
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| discovery::allowed(s))
            .map(String::from)
            .collect()
    } else {
        locations
            .iter()
            .filter_map(|l| text(l, "path").split('/').next())
            .filter(|s| discovery::allowed(s))
            .map(String::from)
            .collect()
    };
    if !root.is_absolute()
        || !root.ancestors().all(|p| {
            p.symlink_metadata()
                .is_ok_and(|m| m.is_dir() && m.file_attributes() & LINK_FLAGS == 0)
        })
    {
        return Err("样本根目录不可用或为链接。".into());
    }
    let mut g = Graph {
        root,
        scopes,
        spelling: BTreeMap::new(),
        rows: BTreeMap::new(),
        queue: VecDeque::new(),
        full: policy == "C",
        count: 0,
        budget: READ_BUDGET,
    };
    for loc in locations {
        let dir = text(loc, "path");
        if !dir.split('/').next().is_some_and(|d| g.scopes.contains(d)) {
            g.risk("项目", "未授权位置", true, EXTERNAL);
            continue;
        }
        if !dir.split('/').all(discovery::allowed) {
            g.risk("项目", "异常位置", true, EXTERNAL);
            continue;
        }
        if !safe_directory(root, dir) {
            g.risk(dir, "离线位置", true, "未核实本地位置，不能据此判定原件已丢失。");
            continue;
        }
        // 只看 .gitmodules 是否存在。不读其中的私有远程地址，不执行 Git 或接入子模块。
        if discovery::checked(root,dir,true).is_ok_and(|d|d.join(".gitmodules").symlink_metadata().is_ok()) {
            g.risk(
                dir,
                "Git 子模块",
                true,
                "检测到子模块清单，未核实子仓和原始提交实体。",
            );
        }
    }
    let history = detail["history"].as_array().ok_or("没有文件清单")?;
    let has_current = history.iter().any(|f| {
        f["missing"] != true
            && matches!(text(f, "role"), "工程" | "工程入口" | "运行模型")
            && !text(f, "version").contains("旧版")
    });
    for f in history {
        if !text(f, "path").is_empty() {
            let role = text(f, "role");
            // 单独剩下的旧稿仍有恢复价值；只有另有可用工程或明确声明为过程时才降级。
            let process =
                role == "过程" || (has_current && (role == "备份" || text(f, "version").contains("旧版")));
            g.add("", text(f, "path"), role, !process, false)?;
        }
    }
    while let Some(path) = g.queue.pop_front() {
        g.inspect(&path)?
    }
    Ok(g.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::tests::Dir;
    fn case(paths: &[&str]) -> Value {
        let history: Vec<_> = paths
            .iter()
            .map(|f| json!({"path":format!("工作盘/示例/{f}"),"role":"素材"}))
            .collect();
        json!({"scopes":["工作盘","下载区"],"locations":[{"path":"工作盘/示例"}],"history":history})
    }
    fn row<'a>(rows: &'a [Value], file: &str) -> &'a Value {
        rows.iter()
            .find(|v| v["path"] == file)
            .unwrap_or_else(|| panic!("未找到 {file}"))
    }
    #[test]
    fn 声明清单分层并识别跨目录依赖() {
        let dir = Dir::plain();
        for f in ["原稿.psd", "草案.md", "主片.drp", "大纲.md"] {
            dir.w(&format!("工作盘/示例/{f}"), "本机")
        }
        dir.w("下载区/交付/主片.mp4", "占位");
        dir.w(
            "工作盘/示例/工程依赖.json",
            r#"{"files":[
            {"path":"原稿.psd","role":"上游","required":true},
            {"path":"主片.drp","role":"工程","required":true},
            {"path":"草案.md","role":"过程","required":false},
            {"path":"大纲.md","role":"可选","required":false},
            {"path":"../../下载区/交付/主片.mp4","role":"交付","required":true},
            {"path":"临时/缓冲.bin","role":"缓存","required":false}
        ]}"#,
        );
        let v = case(&["原稿.psd", "工程依赖.json", "草案.md", "主片.drp", "大纲.md"]);
        let b = analyze(&dir.0, &v, "B").unwrap();
        let c = analyze(&dir.0, &v, "C").unwrap();
        assert_eq!(b.iter().filter(|r| r["included"] == true).count(), 4);
        assert_eq!(c.iter().filter(|r| r["included"] == true).count(), 6);
        assert_eq!(row(&b, "工作盘/示例/原稿.psd")["role"], "上游");
        assert_eq!(row(&b, "工作盘/示例/临时/缓冲.bin")["status"], "excluded");
        assert_eq!(
            row(&c, "下载区/交付/主片.mp4")["via"],
            json!(["工作盘/示例/工程依赖.json"])
        );
        assert!(!c.iter().any(|r| r["status"] == "unknown"));
        assert!(analyze(&dir.0, &v, "A").is_err());
    }
    #[test]
    fn 页面引用去重递归样式和未解析脚本() {
        let dir = Dir::plain();
        dir.w("工作盘/示例/参考.html",r#"<LINK REL="stylesheet" HREF="css/base.css"><img src='图%20片.png?v=2'>
            <script>window.a='不执行'</script><!--<img src='无效.png'>--><style>div{background:url(图%20片.png)}</style>
            <video poster=预览.png><source src='素材/成片.mp4'></video>"#);
        dir.w("工作盘/示例/css/base.css",r#"@import "reset.css";@font-face{src:url('../../字体/常用.ttf')} main {background: URL('../图%20片.png#x')}"#);
        dir.w("工作盘/示例/css/reset.css", "@import 'base.css';");
        dir.w("工作盘/示例/图 片.png", "试用占位");
        dir.w("工作盘/字体/常用.ttf", "字体占位");
        let data = analyze(&dir.0, &case(&["参考.html"]), "B").unwrap();
        assert_eq!(
            row(&data, "工作盘/示例/图 片.png")["via"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(row(&data, "工作盘/字体/常用.ttf")["role"], "字体");
        assert_eq!(row(&data, "工作盘/示例/素材/成片.mp4")["status"], "missing");
        assert!(data
            .iter()
            .any(|v| v["role"] == "脚本引用" && v["status"] == "unknown"));
        assert!(!data.iter().any(|v| text(v, "path").ends_with("无效.png")));
    }
    #[test]
    fn 清单可跨子目录发现动作和音频缺口() {
        let d = Dir::plain();
        d.w("工作盘/示例/角色.model3.json",r#"{"FileReferences":{
        "Moc":"角色.moc3","Textures":["素材/上衣.png"],"Expressions":[{"File":"表情/笑.exp3.json"}],
        "Physics":"物理.physics3.json","Motions":{"Idle":[{"File":"动作/待机.motion3.json","Sound":"语音/启动.wav"}]}}}"#);
        d.w("工作盘/示例/角色.moc3", "模拟");
        d.w("工作盘/示例/素材/上衣.png", "占位");
        let rows = analyze(&d.0, &case(&["角色.model3.json"]), "B").unwrap();
        assert_eq!(row(&rows, "工作盘/示例/角色.moc3")["status"], "ok");
        assert_eq!(row(&rows, "工作盘/示例/语音/启动.wav")["status"], "missing");
        assert_eq!(rows.iter().filter(|v| v["status"] == "missing").count(), 4);
    }
    #[test]
    fn 避免越界与危险信息泄漏() {
        let d = Dir::plain();
        d.w("工作盘/示例/入口.html",r#"<a href="https://example.invalid/a?q=not_in_output">X</a>
            <img src="../../下载区/别的盘/样本.png"><img src="../../../../sensitive.html"><img src="../%2e%2e/%2e%2e/private">
            <img src="D:\danger.txt"><a href="file:///unreachable"><img src=".env"><img src="raw:stream">"#);
        d.w("下载区/别的盘/样本.png", "不会读取");
        let mut v = case(&["入口.html"]);
        v["scopes"] = json!(["工作盘"]);
        let rows = analyze(&d.0, &v, "C").unwrap();
        let output = json!(rows).to_string();
        assert_eq!(rows.iter().filter(|r| r["included"] == true).count(), 1);
        assert!(rows
            .iter()
            .any(|r| r["role"] == "外部引用" && r["status"] == "unknown"));
        for s in [
            "example.invalid",
            "not_in_output",
            "下载区",
            "sensitive",
            "private",
            "danger",
            "unreachable",
            ".env",
            "stream",
        ] {
            assert!(!output.contains(s))
        }
    }
    #[test]
    fn 二进制工程与外部软件不虚报完整() {
        let d = Dir::plain();
        d.w("工作盘/示例/清单丢失.blend", "模拟原生工程");
        d.w("工作盘/示例/.gitmodules", "禁止读取");
        d.w(
            "工作盘/示例/图.png",
            "version https://git-lfs.github.com/spec/v1\noid sha256:placeholder\nsize 999\n",
        );
        d.w(
            "工作盘/示例/工程依赖.json",
            r#"{"files":[],"software":["外部编辑器"]}"#,
        );
        d.w("工作盘/示例/稿件.md", "TEST_ONLY_NOT_A_SECRET");
        let rows = analyze(
            &d.0,
            &case(&["图.png", "工程依赖.json", "清单丢失.blend", "稿件.md"]),
            "B",
        )
        .unwrap();
        assert_eq!(row(&rows, "工作盘/示例/稿件.md")["status"], "excluded");
        assert_eq!(row(&rows, "工作盘/示例/清单丢失.blend")["included"], true);
        for reason in ["原生工程引用", "Git 子模块", "Git LFS 指针", "外部软件"] {
            assert!(rows
                .iter()
                .any(|r| r["role"] == reason && r["included"] == false && r["status"] == "unknown"));
        }
        assert!(!json!(rows).to_string().contains("TEST_ONLY"));
    }
    #[test]
    fn 路径拼写合一并在范围不足时禁止跨盘() {
        let d = Dir::plain();
        d.w(
            "工作盘/示例/入口.html",
            r#"<img src="A.png"><img src="a.PNG"><img src="../../下载区/图.png">"#,
        );
        d.w("工作盘/示例/A.png", "A");
        d.w("下载区/图.png", "B");
        let mut v = case(&["入口.html", "A.png"]);
        v["scopes"] = json!(["工作盘"]);
        let r = analyze(&d.0, &v, "B").unwrap();
        assert_eq!(r.iter().filter(|e| e["included"] == true).count(), 2);
        assert!(r
            .iter()
            .any(|e| e["role"] == "外部引用" && e["status"] == "unknown"));
        v["scopes"] = json!([]);
        assert!(analyze(&d.0, &v, "C")
            .unwrap()
            .iter()
            .all(|e| e["included"] == false));
    }
    #[test]
    fn 资料不足时保守保留仅有的旧版() {
        let d = Dir::plain();
        d.w("工作盘/示例/唯一.blend1", "备用占位");
        let mut v = case(&["唯一.blend1"]);
        v["history"][0]["role"] = json!("备份");
        assert_eq!(
            row(&analyze(&d.0, &v, "B").unwrap(), "工作盘/示例/唯一.blend1")["included"],
            true
        );
    }
    #[test]
    fn 模拟工程依赖覆盖原声和交付() {
        let d = Dir::plain();
        let root = d.0.join("模拟目录");
        crate::samples::create(&root).unwrap();
        let v = json!({"scopes":["工作盘","下载区"],"locations":[{"path":"工作盘/岛屿来信"}],"history":[{"path":"工作盘/岛屿来信/工程依赖.json","role":"清单"}]});
        let rows = analyze(&root, &v, "B").unwrap();
        assert_eq!(
            row(&rows, "工作盘/岛屿来信/配音/原声母带.wav")["size"],
            21 * 1024 * 1024
        );
        assert!(rows
            .iter()
            .filter(|r| r["required"] == true)
            .all(|r| r["included"] == true));
        assert!(rows.iter().any(|r| r["role"] == "交付" && r["included"] == true));
    }
}
