//! 工作台复用项目库数据库。演示素材走固定白名单；其它文件须属于选中项目。
use super::*;
use crate::{gitops, trial, App};
use std::io::Write;
use uuid::Uuid;
const FILM: &str = "工作盘/岛屿来信/放映";
const CLIPS: [&str; 3] = ["全字幕.mp4", "无字幕.mp4", "灯塔.png"];
const MAX: u64 = 32 * 1024 * 1024;
#[derive(Debug)]
struct MarkError(&'static str, &'static str);
impl std::fmt::Display for MarkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}
impl std::error::Error for MarkError {}
fn issue(err: &(dyn std::error::Error + 'static)) -> V {
    json!({"ok":false,"code":err.downcast_ref::<MarkError>().map(|e|e.0).unwrap_or("STUDIO"),"error":err.to_string()})
}
pub fn control(app: &App, q: &V) -> V {
    let Some(library) = app.library.as_ref() else {
        return json!({"ok":false,"code":"STUDIO","error":"项目库未连接"});
    };
    match lock(library).studio(q, false) {
        Ok(v) => json!({"result":v}),
        Err(err) => issue(err.as_ref()),
    }
}
fn uuid() -> String {
    Uuid::new_v4().to_string()
}

pub fn seed(repo: &Path) -> Res<()> {
    use gitops::must;
    let stage = |name: &str, body: &str, title: &str| -> Res<()> {
        fs::write(repo.join(name), body).map_err(|e| e.to_string())?;
        must(repo, &["add", "--", name], None)?;
        must(repo, &["commit", "-m", title, "-m", "AI: Codex"], None)?;
        Ok(())
    };
    stage(
        "检索说明.md",
        "可按关键词筛选；清空时显示全部便签。",
        "增加关键词搜索",
    )?;
    stage("主题.css", "body {background:#fffaf0;color:#352c28}", "稳定界面")?;
    must(repo, &["tag", "稳定版"], None)?;
    for (branch, title, style) in [
        (
            "试-Codex-深色玻璃",
            "深色玻璃",
            "body {background:#142838;color:#eee}",
        ),
        (
            "试-Codex-复古纸张",
            "复古纸张",
            "body {background:#ebd4a5;color:#49351e}",
        ),
        (
            "试-Codex-像素风",
            "像素风",
            "body {background:#251b40;color:#ffefde;font-family:monospace}",
        ),
    ] {
        must(repo, &["switch", "-c", branch, "main"], None)?;
        stage("主题.css", style, title)?;
    }
    stage("置顶说明.md", "匹配便签优先显示置顶项。", "增加置顶")?;
    stage("计数说明.md", "搜索时显示匹配数和便签总数。", "增加便签计数")?;
    must(repo, &["switch", "main"], None)?;
    Ok(())
}
fn text_ext(file: &str) -> bool {
    matches!(
        file.rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "md" | "txt"
            | "csv"
            | "srt"
            | "ass"
            | "vtt"
            | "css"
            | "rs"
            | "js"
            | "toml"
            | "json"
    )
}
fn allowed_ext(file: &str) -> bool {
    text_ext(file) || matches!(
        file.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str(),
        "jpg"
            | "jpeg"
            | "png"
            | "webp"
            | "gif"
            | "mp4"
            | "wav"
            | "ogg"
            | "mp3"
            | "webm"
    )
}
fn read(root: &Path, file: &str) -> R<Vec<u8>> {
    read_capped(root,file,MAX)
}
fn read_capped(root:&Path,file:&str,limit:u64)->R<Vec<u8>>{
    if !allowed_ext(file) {
        return Err("不自动运行此类文件，请查看档案".into());
    }
    let f = discovery::safe_file(root, file)?;
    if f.metadata()?.len() > limit {
        return Err("文件超过预览上限或已变化，请重新核对索引。".into());
    }
    let mut buf = vec![];
    f.take(limit + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > limit {
        return Err("文件变大，请重新核对".into());
    }
    match std::str::from_utf8(&buf) {
        Ok(t) if !text_ext(file) || !t.contains('\0') => crate::managed::check_text(t)?,
        _ if text_ext(file) => return Err("文稿不是可预览的 UTF-8 文本。".into()),
        _ => {}
    }
    Ok(buf)
}
#[cfg(test)]
#[path = "../../../.code/text_read_tests.rs"]
mod text_read_tests;
fn checksummed(root: &Path, file: &str) -> R<String> {
    let (h, _) = crate::vault::fingerprint(root, file)?;
    Ok(h)
}
fn validate_name(s: &str, max: usize) -> R<&str> {
    if s.is_empty()
        || s.chars().count() > max
        || s.chars().any(char::is_control)
        || s.contains("://")
        || s.contains(":\\")
        || s.contains("../")
        || s.contains("..\\")
    {
        return Err("内容为空、太长或包含异常路径".into());
    }
    crate::managed::check_message(s)?;
    Ok(s)
}
fn project_home() -> PathBuf {
    trial::executable_dir().join(trial::ZONE).join(trial::SEED)
}

const EXPORT_LIMIT: usize = 512 * 1024;

// 先核对原文，再将文件名和备注中的 Markdown 特殊字符按字面显示。
fn local_markdown(text: &str) -> R<String> {
    if text.len() > EXPORT_LIMIT || text.trim().is_empty() {
        return Err("清单为空或过长".into());
    }
    crate::managed::check_text(text)?;
    let path = text.as_bytes().windows(3).enumerate().any(|(i, window)| {
        window[0].is_ascii_alphabetic() && window[1] == b':' && matches!(window[2], b'/' | b'\\')
            && (i == 0 || !text.as_bytes()[i - 1].is_ascii_alphanumeric())
    });
    if path || text.contains("\\\\") {
        return Err("清单含本机完整路径或共享位置，请改用项目内的相对位置。".into());
    }
    let mut safe = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        match c {
            '\n' => safe.push('\n'),
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => safe.push(' '),
            // 字词中间的单下划线不构成斜体，保留常见文件名以便直接复制。
            '_' if text[..i].chars().next_back().is_some_and(char::is_alphanumeric)
                && text[i + 1..].chars().next().is_some_and(char::is_alphanumeric) => safe.push('_'),
            '<' | '>' | '&' | '\x60' | '*' | '_' | '[' | ']' | '\\' | '|' | '~' => {
                safe.push_str(&format!("&#{};", c as u32));
            }
            c if c.is_control() => safe.push(' '),
            _ => safe.push(c),
        }
        if safe.len() > EXPORT_LIMIT {
            return Err("清单格式化后过长，请减少条目再导出。".into());
        }
    }
    Ok(safe)
}

fn revision_list(name: &str, marks: &[V]) -> R<String> {
    if marks.is_empty() {
        return Err("此项目尚未标记".into());
    }
    let done = marks.iter().filter(|m| m["state"] == "resolved").count();
    let mut out = format!(
        "# {name} · 返修清单\n\n待核对 {} 条，已处理 {done} 条。请先核对文件版本。批注不代表验收通过或返修授权。\n",
        marks.len() - done
    );
    for (i, m) in marks.iter().enumerate() {
        let file = txt(m, "mediaId");
        let leaf = file.rsplit('/').next().unwrap_or(file);
        let source = match txt(m, "source") {
            "user" => "个人批注",
            "suggestion" => "工具建议",
            _ => "来源待核对",
        };
        let state = if m["state"] == "resolved" { "已处理" } else { "待核对" };
        out.push_str(&format!("\n## {} · {leaf}\n\n{source} · {state}\n\n意见　{}\n\n", i + 1, txt(m, "note")));
        let mut position = Vec::new();
        let shot = txt(m, "shot");
        if !shot.is_empty() {
            position.push(shot.to_owned());
        }
        let ext = file.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if m["frame"].is_number() || !shot.is_empty()
            || matches!(ext.as_str(), "mp4" | "webm" | "mp3" | "wav" | "ogg")
        {
            if let Some(time) = m["time"].as_f64() {
                position.push(format!("{time:.3} 秒"));
            }
        }
        if let Some(frame) = m["frame"].as_u64() {
            position.push(format!("第 {frame} 帧"));
        }
        if !position.is_empty() {
            out.push_str(&format!("- 位置　{}\n", position.join(" · ")));
        }
        if let Some(region) = m["region"].as_object() {
            let percent = |k| region.get(k).and_then(V::as_f64).map(|n| 100. * n);
            if let (Some(x), Some(y), Some(w), Some(h)) =
                (percent("x"), percent("y"), percent("w"), percent("h"))
            {
                out.push_str(&format!("- 画面区域　左 {x:.2}% · 上 {y:.2}% · 宽 {w:.2}% · 高 {h:.2}%\n"));
            }
        }
        out.push_str(&format!("- 原件　{file}\n- 文件指纹　{}\n", txt(m, "fingerprint")));
        let node = txt(m, "nodeId");
        if !node.is_empty() && node.strip_prefix("file-") != Some(file) {
            out.push_str(&format!("- 原版节点　{node}\n"));
        }
        if out.len() > EXPORT_LIMIT {
            return Err("清单内容过长，请减少条目再导出。".into());
        }
    }
    Ok(out)
}
impl Library {
    pub fn start_studio(&self) -> Res<()> {
        super::upgrade::prepare(self)?;
        let tx = self.db.unchecked_transaction().map_err(|e| e.to_string())?;
        self.db.execute_batch("CREATE TABLE IF NOT EXISTS review(id TEXT PRIMARY KEY,project TEXT NOT NULL,data TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS review_project ON review(project);
        CREATE TABLE IF NOT EXISTS local_choices(project TEXT PRIMARY KEY,data TEXT NOT NULL);").map_err(|e|e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        if !crate::places::ACTIVE&&self.get("studioCreated").is_none() {
            let assets = self.root.parent().ok_or("目录无效")?.join("演示素材");
            if plain(&assets) && plain(&self.root) && self.state()["state"] == "idle" {
                let dest = check_folder(&self.root, "工作盘/岛屿来信")
                    .map_err(|e| e.to_string())?
                    .join("放映");
                if !dest.exists() {
                    fs::create_dir(&dest).map_err(|e| e.to_string())?
                }
                if !plain(&dest) {
                    return Err("模拟素材位置无效".into());
                }
                for name in CLIPS {
                    if dest.join(name).exists() {
                        continue;
                    }
                    if let Ok(bytes) = read(&assets, name) {
                        fs::File::create_new(dest.join(name))
                            .and_then(|mut f| f.write_all(&bytes))
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
            if self.state()["state"] == "idle" && !self.roots().is_empty() {
                self.begin(&self.roots()).map_err(|e| e.to_string())?;
                while self.step().map_err(|e| e.to_string())? {}
            }
            self.put("studioCreated", &json!(true))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    pub(super) fn member(&self, id: &str, file: &str) -> R<()> {
        let d = self.catalog()?.detail(id)?;
        if !list(&d["history"]).any(|f| f["path"] == file && f["missing"] != true) {
            return Err("文件不属于当前项目或已离线".into());
        }
        Ok(())
    }
    #[cfg(test)]
    pub fn media(&self,id:&str,file:&str)->Res<Vec<u8>>{self.media_capped(id,file,None)}
    pub fn media_capped(&self, id: &str, file: &str,limit:Option<u64>) -> Res<Vec<u8>> {
        let get = || -> R<Vec<u8>> {
            if !crate::places::ACTIVE && id == "art" && matches!(file, "项目.png" | "路线.png" | "详情.png") {
                return read(&self.root.parent().ok_or("找不到应用目录")?.join("演示素材"), file);
            }
            self.member(id, file)?;
            let raw=read_capped(&self.root,file,limit.unwrap_or(MAX).min(MAX))?;
            if crate::places::ACTIVE&&file.to_ascii_lowercase().ends_with(".mp4"){timing::measure(&raw);}
            Ok(raw)
        };
        get().map_err(|e| e.to_string())
    }
    fn marks(&self, id: &str) -> R<Vec<V>> {
        let mut st = self
            .db
            .prepare("SELECT data FROM review WHERE project=? ORDER BY rowid")?;
        let mut result = vec![];
        for row in st.query_map([id], |row| row.get::<_, String>(0))? {
            result.push(serde_json::from_str(&row?)?)
        }
        Ok(result)
    }
    fn save_mark(&self, id: &str, q: &V, ui: bool) -> R<V> {
        let m = &q["mark"];
        let old_id = txt(m, "id");
        let key = if old_id.is_empty() {
            uuid()
        } else {
            old_id.to_owned()
        };
        let mut obj = json!({"id":key,"updated":now()});
        for k in ["mediaId", "nodeId", "note", "shot", "fingerprint"] {
            let value = txt(m, k);
            if value.is_empty() && k == "shot" {
                obj[k] = json!("");
                continue;
            }
            obj[k] = json!(validate_name(value, if k == "note" { 500 } else { 420 })?);
        }
        for k in ["time", "shotTime", "frame"] {
            let n = m[k].as_f64().unwrap_or(0.);
            if !(0.0..=1e10).contains(&n) {
                return Err("标记时间无效".into());
            }
            obj[k] = if k == "frame" { json!(n as u64) } else { json!(n) };
        }
        if m["frame"].is_null() {
            obj["frame"] = V::Null
        }
        if !m["region"].is_null() && !m["region"].is_object() {
            return Err("标记坐标不完整".into());
        }
        if let Some(r) = m["region"].as_object() {
            let mut rect = json!({});
            for k in ["x", "y", "w", "h"] {
                let n = r.get(k).and_then(V::as_f64).ok_or("标记坐标不完整")?;
                if !(0.0..=1.0).contains(&n) || (matches!(k, "w" | "h") && n == 0.) {
                    return Err("标记坐标超出画面".into());
                }
                rect[k] = json!(n)
            }
            if rect["x"].as_f64().unwrap() + rect["w"].as_f64().unwrap() > 1.0001
                || rect["y"].as_f64().unwrap() + rect["h"].as_f64().unwrap() > 1.0001
            {
                return Err("标记超出画面".into());
            }
            obj["region"] = rect;
        }
        obj["state"] = json!(if ui && m["state"] == "resolved" {
            "resolved"
        } else {
            "open"
        });
        obj["source"] = json!(if ui { "user" } else { "suggestion" });
        if !ui {
            if !old_id.is_empty() {
                return Err("工具不能替用户修改批注".into());
            }
            let req = Uuid::parse_str(txt(q, "requestId"))?.to_string();
            obj["id"] = json!(req);
            if let Some(prev) = self.marks(id)?.iter().find(|x| x["id"] == req) {
                obj["updated"] = prev["updated"].clone();
                obj["state"] = prev["state"].clone();
                if prev == &obj {
                    return Ok(obj);
                }
                return Err(MarkError("REQUEST_CONFLICT", "请求编号已占用").into());
            }
        } else if !old_id.is_empty() {
            let old = self
                .marks(id)?
                .into_iter()
                .find(|x| x["id"] == key)
                .ok_or("标记不存在")?;
            if [
                "mediaId",
                "fingerprint",
                "nodeId",
                "frame",
                "shot",
                "time",
                "shotTime",
            ]
            .iter()
            .any(|&k| old[k] != obj[k])
            {
                return Err("不能用其他文件的标记覆盖此版本".into());
            }
            obj["source"] = old["source"].clone();
        }
        let tx = self.db.unchecked_transaction()?;
        if old_id.is_empty() {
            self.db.execute(
                "INSERT INTO review VALUES(?,?,?)",
                params![txt(&obj, "id"), id, obj.to_string()],
            )?;
        } else {
            self.db.execute(
                "UPDATE review SET data=? WHERE id=? AND project=?",
                params![obj.to_string(), key, id],
            )?;
        }
        self.log(&format!(
            "{} · {}",
            if !ui {
                "工具批注意见"
            } else if old_id.is_empty() {
                "新增画面标记"
            } else {
                "更新画面标记"
            },
            id
        ))?;
        tx.commit()?;
        Ok(obj)
    }
    fn export(&self, stem: &str, body: &str) -> R<V> {
        let body = local_markdown(body)?;
        let dir = self.root.parent().ok_or("找不到应用目录")?.join("交接与返修");
        if !dir.exists() {
            fs::create_dir(&dir)?
        }
        if !plain(&dir) {
            return Err("禁止通过链接导出".into());
        }
        let file = dir.join(format!("{stem}-{}-{}.md", now(), &uuid()[..8]));
        let mut f = fs::File::create_new(&file)?;
        f.write_all(body.as_bytes())?;
        f.sync_all()?;
        Ok(json!({"path":file}))
    }
    fn studio(&self, q: &V, ui: bool) -> R<V> {
        let action = txt(q, "action");
        let id = txt(q, "project");
        if !ui
            && !matches!(
                action,
                "studioOverview" | "studioProject" | "reviewMarks" | "addMark" | "mediaTiming"
            )
        {
            return Err("此操作只能从应用窗口发起".into());
        }
        if ui && action == "historyIndex" {
            // 共用一次索引快照。完整详情等用户单独打开项目时再取。
            let c = self.catalog()?;
            let mut results = json!({});
            for (id, project) in &c.projects {
                if project["ignored"] == true {
                    continue;
                }
                let mut d = c.detail(id)?;
                let mut h = d["history"].take();
                if let Some(a) = h.as_array_mut() {
                    a.truncate(60)
                }
                results[id] = h;
            }
            return Ok(results);
        }
        if action == "studioOverview" {
            let mut prefs = json!({});
            let mut s = self.db.prepare("SELECT project,data FROM local_choices")?;
            for row in s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                let (project, body) = row?;
                prefs[project] = serde_json::from_str(&body)?;
            }
            let mut counts = json!({});
            for row in self
                .db
                .prepare("SELECT project,count(*) FROM review GROUP BY project")?
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?)))?
            {
                let (id, n) = row?;
                counts[id] = json!(n);
            }
            let catalog = self.catalog()?;
            let film = if crate::places::ACTIVE{None}else{catalog
                .projects
                .values()
                .find(|p| names(&p["locations"]).contains(&"工作盘/岛屿来信".to_string()))
                .map(|p| p["id"].clone())};
            return Ok(
                json!({"version":crate::update::VERSION,"demo":!crate::places::ACTIVE,"film":film,"choices":prefs,"markCounts":counts,"settings":self.get("dotPref").unwrap_or(json!({"time":"21:00","quiet":true})),"checked":self.get("inspectTime").unwrap_or(json!(0)),"cloudSchedule":false}),
            );
        }
        if action == "settings" {
            let time = txt(q, "time");
            let b = time.as_bytes();
            if b.len() != 5
                || b[2] != b':'
                || !b.iter().enumerate().all(|(i, c)| i == 2 || c.is_ascii_digit())
                || time[..2].parse::<u8>()? > 23
                || time[3..].parse::<u8>()? > 59
            {
                return Err("巡检时间无效".into());
            }
            let pref = json!({"time":time,"quiet":q["quiet"].as_bool().unwrap_or(true)});
            self.put("dotPref", &pref)?;
            return Ok(pref);
        }
        if action == "inspected" {
            self.put("inspectTime", &json!(now()))?;
            self.log("已检查本机登记的项目")?;
            return Ok(json!(now()));
        }
        let name = if !crate::places::ACTIVE && id == "canvas" {
            trial::SEED.to_owned()
        } else {
            let c = self.catalog()?;
            let p = c.projects.get(id).ok_or("该项目已变化，请刷新")?;
            txt(p, "name").to_owned()
        };
        match action {
            "mediaTiming"=>{
                let path=txt(q,"file");
                if !crate::places::ACTIVE||!path.to_ascii_lowercase().ends_with(".mp4"){return Err("此文件没有可核实的帧表".into())}
                self.member(id,path)?;
                let expected=txt(q,"fingerprint");
                let timeline=if ui{timing::cached(expected)}else{None};
                let info=if let Some(t)=timeline{t}else{
                    let media=stream::evidence(&self.root,path)?;
                    if expected!=media.hash{return Err(MarkError("MARK_FINGERPRINT","原文件已变化").into())}
                    media.info.ok_or("无法取得可靠的呈现时间表")?
                };
                Ok(serde_json::to_value(info)?)
            }
            "studioProject" => {
                if !crate::places::ACTIVE && id == "canvas" {
                    return Ok(json!({"name":name,"source":"git","marks":self.marks(id)?}));
                }
                let d = self.catalog()?.detail(id)?;
                let mut media = vec![];
                let mut budget=64*1024*1024u64;
                for f in list(&d["history"]).filter(|f| f["missing"] != true) {
                    let path = txt(f, "path");
                    if crate::places::ACTIVE&&path.to_ascii_lowercase().ends_with(".mp4")&&media.len()<16{
                        let n=f["size"].as_u64().unwrap_or(MAX+1);
                        if n<=MAX&&n<=budget{
                            budget-=n;
                            if let Some((hash,t))=read_capped(&self.root,path,n).ok().and_then(|bytes|timing::measure(&bytes)){
                                media.push(json!({"path":path,"nodeId":format!("file-{path}"),"fingerprint":hash,
                                "type":"video","width":t.width,"height":t.height,"frameCount":t.frame_count,
                                "duration":t.duration,"hasAudio":t.has_audio,"fps":t.fps,"vfr":t.vfr}));
                            }
                        }
                    }
                    if !crate::places::ACTIVE && path.starts_with(&format!("{FILM}/")) && CLIPS.contains(&txt(f, "name")) {
                        if let Ok(hash) = checksummed(&self.root, path) {
                            let mut item = json!({"path":path,"fingerprint":hash,"width":960,"height":540,"type":"image"});
                            if path.ends_with(".mp4") {
                                item["type"] = json!("video");
                                item["duration"] = json!(16);
                                item["fps"] = json!(30);
                            }
                            media.push(item)
                        }
                    }
                }
                Ok(json!({"project":d["project"],"media":media,"marks":self.marks(id)?}))
            }
            "reviewMarks" => Ok(json!(self.marks(id)?)),
            "addMark" => {
                let m = &q["mark"];
                let path = txt(m, "mediaId");
                if crate::places::ACTIVE{
                    self.member(id,path)?;
                    if m["nodeId"]!=format!("file-{path}"){
                        return Err(MarkError("MARK_MEDIA","批注和文件节点不匹配").into())
                    }
                    let (hash,timed)=if path.to_ascii_lowercase().ends_with(".mp4"){
                        let proof=stream::evidence(&self.root,path)?;
                        (proof.hash,proof.info)
                    }else{
                        (timing::fingerprint(&read(&self.root,path)?),None)
                    };
                    if txt(m,"fingerprint")!=hash{
                        return Err(MarkError("MARK_FINGERPRINT","文件已变化，请重新核对版本。").into())
                    }
                    if let Some(t)=timed{
                        let at=m["time"].as_f64().ok_or("请选择批注位置")?;
                        if t.frame(at).is_none_or(|frame|m["frame"].as_u64()!=Some(frame as u64))
                            || !txt(m,"shot").is_empty(){
                            return Err(MarkError("MARK_POSITION","帧号、时间或镜头依据与当前文件不符").into())
                        }
                    }else if !ui||!m["frame"].is_null()||!txt(m,"shot").is_empty(){
                        return Err(MarkError("MARK_MEDIA","缺少可核对的帧表，不能记录精确帧号或跨版镜头").into())
                    }
                } else if !ui || CLIPS.iter().take(2).any(|s| path == format!("{FILM}/{s}")) {
                    self.member(id, path)?;
                    if !CLIPS.iter().take(2).any(|s| path == format!("{FILM}/{s}")) {
                        return Err(MarkError("MARK_MEDIA", "工具仅能批注本包的两部演示短片").into());
                    }
                    if txt(m, "fingerprint") != checksummed(&self.root, path)? {
                        return Err(MarkError("MARK_FINGERPRINT", "文件摘要不一致，请重新核对版本").into());
                    }
                    if m["time"].as_f64().is_none_or(|n| !(0.0..16.).contains(&n)) {
                        return Err(MarkError("MARK_POSITION", "批注时间超出短片范围").into());
                    }
                    let t = m["time"].as_f64().ok_or("缺少时间")?;
                    let expected_frame = ((t * 30. + 1e-5).floor() as u64).min(479);
                    let shot = (((t + 1e-6) / 4.).floor() as u64).min(3);
                    if m["nodeId"] != "screening"
                        || m["frame"].as_u64() != Some(expected_frame)
                        || m["shot"] != format!("S0{}", shot + 1)
                        || m["shotTime"].as_f64() != Some((shot * 4) as f64)
                    {
                        return Err(MarkError("MARK_POSITION", "节点、帧号或镜头与短片时间不符").into());
                    }
                } else if !crate::places::ACTIVE && txt(m, "fingerprint") == format!("demo-{path}") {
                    if m["nodeId"] != path
                        || !(id == "canvas"
                            && path.len() == 40
                            && path.bytes().all(|b| b.is_ascii_hexdigit())
                            || path.starts_with("file-"))
                    {
                        return Err(MarkError("MARK_MEDIA", "示意封面未关联此节点").into());
                    }
                    if let Some(file) = path.strip_prefix("file-") {
                        self.member(id, file)?;
                    }
                } else {
                    self.member(id, path)?;
                    if txt(m, "fingerprint") != checksummed(&self.root, path)? {
                        return Err(MarkError("MARK_FINGERPRINT", "文件摘要不一致，请重新核对版本").into());
                    }
                }
                self.save_mark(id, q, ui)
            }
            "preferences" => {
                let mut prefs = json!({});
                for k in ["favorite", "archived", "experiment", "pin", "standalone"] {
                    prefs[k] = json!(q[k].as_bool().unwrap_or(false))
                }
                for k in ["current", "cover"] {
                    if !txt(q, k).is_empty() {
                        prefs[k] = json!(validate_name(txt(q, k), 420)?)
                    }
                }
                for k in ["rank", "opened"] {
                    prefs[k] = json!(q[k].as_u64().unwrap_or(0))
                }
                self.db.execute(
                    "INSERT OR REPLACE INTO local_choices VALUES(?,?)",
                    params![id, prefs.to_string()],
                )?;
                Ok(prefs)
            }
            "exportMarks" => {
                let marks = self.marks(id)?;
                self.export("返修清单", &revision_list(&name, &marks)?)
            }
            "exportHandoff" => self.export("项目交接", txt(q, "body")),
            "showFile" | "copyFile" => {
                let file = txt(q, "file");
                self.member(id, file)?;
                let src = discovery::safe_file(&self.root, file)?;
                if action == "showFile" {
                    crate::explorer(&discovery::checked(&self.root,file,false)?, true)?;
                    return Ok(json!(true));
                }
                let dest = self
                    .root
                    .parent()
                    .ok_or("隔离目录不可用")?
                    .join(format!("独立查看-{}", uuid()));
                let (hash, size) = crate::vault::fingerprint(&self.root, file)?;
                if size > MAX {
                    return Err("较大文件请通过备份中心恢复".into());
                }
                fs::create_dir(&dest)?;
                let output = dest.join(Path::new(file).file_name().ok_or("不是普通文件")?);
                let mut out = fs::File::create_new(&output)?;
                std::io::copy(&mut src.take(MAX + 1), &mut out)?;
                out.sync_all()?;
                drop(out);
                if crate::vault::fingerprint(
                    &dest,
                    output.file_name().unwrap().to_str().ok_or("文件名无效")?,
                )?
                .0 != hash
                {
                    return Err("独立查看副本校验失败".into());
                }
                crate::explorer(&dest, false)?;
                Ok(json!({"path":dest}))
            }
            _ => Err("未知操作".into()),
        }
    }
}
pub fn handles(a: &str) -> bool {
    matches!(
        a,
        "studioOverview"
            | "studioProject"
            | "mediaTiming"
            | "reviewMarks"
            | "addMark"
            | "preferences"
            | "settings"
            | "exportMarks"
            | "exportHandoff"
            | "inspected"
            | "showFile"
            | "copyFile"
    )
}
pub fn call(app: &App, q: &V, ui: bool) -> Res<V> {
    let a = txt(q, "action");
    if ui && a == "seedGraph" {
        if crate::places::ACTIVE{return Ok(V::Null)}
        let _op = lock(&app.op);
        let p = project_home();
        trial::validate(p.parent().unwrap(), &p)?;
        return serde_json::to_value(gitops::read_repo(&p)).map_err(|e| e.to_string());
    }
    lock(app.library.as_ref().ok_or("项目库未连接")?)
        .studio(q, ui)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::tests::Dir;

    // 每个测试都在独立临时目录中启动，文件内容仅用作指纹样本，不依赖播放器和正式素材。
    fn fixture() -> (Dir, Library, String) {
        let home = Dir::plain();
        fs::create_dir(home.0.join(crate::trial::DATA)).unwrap();
        samples::create(&home.0.join(samples::LIB)).unwrap();
        let assets = home.0.join("演示素材");
        fs::create_dir(&assets).unwrap();
        for name in CLIPS.into_iter().chain(["路线.png", "其他.png"]) {
            fs::write(assets.join(name), format!("本地占位 {name}")).unwrap();
        }
        let library = Library::open(&home.0).unwrap();
        library.start_studio().unwrap();
        let overview = library
            .studio(&json!({"action":"studioOverview"}), false)
            .unwrap();
        let id = overview["film"].as_str().unwrap().to_owned();
        (home, library, id)
    }

    fn mark(l: &Library, id: &str) -> V {
        let path = format!("{FILM}/全字幕.mp4");
        let info = l
            .studio(&json!({"action":"studioProject","project":id}), false)
            .unwrap();
        let clip = list(&info["media"]).find(|m| m["path"] == path).unwrap();
        json!({"action":"addMark","project":id,"requestId":uuid(),"mark":{
            "mediaId":path,"nodeId":"screening","fingerprint":clip["fingerprint"],
            "note":"核对片头的位置","shot":"S02","shotTime":4,"time":5.5,"frame":165,
            "region":{"x":0.25,"y":0.5,"w":0.75,"h":0.5}
        }})
    }

    #[test]
    fn 首次建立放映样本并索引且再次启动不覆盖() {
        let (home, l, id) = fixture();
        assert_eq!(l.state()["state"], "done");
        let info = l
            .studio(&json!({"action":"studioProject","project":id}), false)
            .unwrap();
        for name in CLIPS {
            let path = format!("{FILM}/{name}");
            assert_eq!(
                l.media(&id, &path).unwrap(),
                format!("本地占位 {name}").as_bytes()
            );
            let m = list(&info["media"]).find(|f| f["path"] == path).unwrap();
            assert_eq!(
                m["fingerprint"],
                crate::vault::fingerprint(&l.root, &path).unwrap().0
            );
            if name.ends_with(".mp4") {
                assert_eq!((m["fps"].as_u64(), m["duration"].as_u64()), (Some(30), Some(16)));
            }
        }
        assert!(!l.root.join(FILM).join("其他.png").exists());
        assert_eq!(
            l.media("art", "路线.png").unwrap(),
            "本地占位 路线.png".as_bytes()
        );
        assert!(l.media("art", "其他.png").is_err());
        assert!(l.media(&id, "工作盘/松林手记/Cargo.toml").is_err());
        assert!(l.media(&id, "../演示素材/路线.png").is_err());
        assert!(l.media(&id, "工作盘/岛屿来信/岛屿来信_剪辑.drp").is_err());
        let path = format!("{FILM}/全字幕.mp4");
        fs::write(l.root.join(&path), "保留现有内容").unwrap();
        drop(l);
        let l = Library::open(&home.0).unwrap();
        l.start_studio().unwrap();
        assert_eq!(l.media(&id, &path).unwrap(), "保留现有内容".as_bytes());
    }

    #[test]
    fn 练习仓三种主题同源且只在像素支线上继续() {
        let home = Dir::plain();
        let root = home.0.join(trial::ZONE);
        fs::create_dir(&root).unwrap();
        let repo = trial::bootstrap(&root).unwrap();
        let original = gitops::checked_tips(&repo).unwrap().head_sha;
        seed(&repo).unwrap();
        trial::validate(&root, &repo).unwrap();
        let tips = gitops::checked_tips(&repo).unwrap();
        assert_eq!(tips.head, "main");
        assert_eq!(tips.branches["试-Codex-周末清单"], original);
        assert_eq!(gitops::line(&repo, &["rev-parse", "稳定版"]), tips.head_sha);
        assert_eq!(gitops::line(&repo, &["rev-parse", "main~2"]), original);
        for start in ["试-Codex-深色玻璃^", "试-Codex-复古纸张^", "试-Codex-像素风~3"] {
            assert_eq!(gitops::line(&repo, &["rev-parse", start]), tips.head_sha);
        }
        let graph = gitops::read_repo(&repo);
        assert_eq!(graph.commits.len(), 9);
        assert!(graph
            .commits
            .iter()
            .all(|c| c.ai.iter().any(|ai| ai == crate::origin::CODEX)));
        assert!(!repo.join("计数说明.md").exists());
        assert!(gitops::status_entries(&repo).unwrap().is_empty());
    }

    #[test]
    fn 批注按请求幂等重启回读且只有界面能处理() {
        let (home, l, id) = fixture();
        let mut q = mark(&l, &id);
        q["mark"]["state"] = json!("resolved");
        let added = l.studio(&q, false).unwrap();
        assert_eq!(added["source"], "suggestion");
        assert_eq!(added["state"], "open");
        assert_eq!(added["id"], q["requestId"]);
        assert_eq!(added["region"], q["mark"]["region"]);
        drop(l);
        let l = Library::open(&home.0).unwrap();
        l.start_studio().unwrap();
        assert_eq!(l.studio(&q, false).unwrap(), added);
        q["mark"]["note"] = json!("同一请求改写内容");
        assert!(l.studio(&q, false).is_err());
        let read = json!({"action":"reviewMarks","project":id});
        assert_eq!(l.studio(&read, false).unwrap(), json!([added]));
        let mut update = json!({"action":"addMark","project":id,"mark":added,"requestId":uuid()});
        update["mark"]["state"] = json!("resolved");
        assert!(l.studio(&update, false).is_err());
        let mut wrong = update.clone();
        wrong["mark"]["mediaId"] = json!(format!("{FILM}/无字幕.mp4"));
        assert!(l.studio(&wrong, true).is_err());
        let mut moved = update.clone();
        moved["mark"]["time"] = json!(6.0);
        moved["mark"]["frame"] = json!(180);
        assert!(l.studio(&moved, true).is_err());
        let done = l.studio(&update, true).unwrap();
        assert_eq!(done["state"], "resolved");
        assert_eq!(done["source"], "suggestion");
        q["mark"]["note"] = json!("核对片头的位置");
        assert_eq!(l.studio(&q, false).unwrap(), done);
        assert_eq!(l.studio(&read, false).unwrap(), json!([done]));
        let overview = l.studio(&json!({"action":"studioOverview"}), false).unwrap();
        assert_eq!(overview["markCounts"][&id], 1);
        assert_eq!(
            l.studio(&json!({"action":"reviewMarks","project":"canvas"}), false)
                .unwrap(),
            json!([])
        );
    }

    #[test]
    fn 百项目共用一次时间线索引() {
        let d = Dir::plain();
        fs::create_dir(d.0.join(crate::trial::DATA)).unwrap();
        let path = |n| d.0.join(samples::LIB).join(format!("卷{}/案例{:03}组", n % 3, n));
        for n in 0..120 {
            let dir = path(n);
            fs::create_dir_all(&dir).unwrap();
            for i in 0..8 {
                let ext = ["md", "txt", "js", "rs", "srt", "css", "csv", "toml"][i];
                fs::write(
                    dir.join(format!("稿-{i}.{ext}")),
                    format!("合成案例 {n} 文件 {i}"),
                )
                .unwrap();
            }
        }
        let l = Library::open(&d.0).unwrap();
        let started = Instant::now();
        l.start_studio().unwrap();
        let first = started.elapsed();
        let index = || l.studio(&json!({"action":"historyIndex"}), true).unwrap();
        let t = Instant::now();
        let items = index();
        let speed = t.elapsed();
        assert_eq!(items.as_object().unwrap().len(), 120);
        let rescan = || {
            let t = Instant::now();
            l.begin(&l.roots()).unwrap();
            while l.step().unwrap() {}
            t.elapsed()
        };
        let same = rescan();
        assert_eq!(items, index());
        fs::write(path(70).join("新增稿.md"), "局部变更").unwrap();
        let changed = rescan();
        let next = index();
        let differences: Vec<_> = items
            .as_object()
            .unwrap()
            .iter()
            .filter(|(k, v)| next[k.as_str()] != **v)
            .collect();
        assert_eq!(differences.len(), 1);
        assert_eq!(list(&next[differences[0].0]).count(), 9);
        println!("120 个合成项目，首次 {first:?}，无变化复扫 {same:?}，加一稿复扫 {changed:?}，读取时间线索引 {speed:?}");
    }
    #[test]
    fn 外部批注能区分错版和错帧() {
        let (_home, l, id) = fixture();
        let q = mark(&l, &id);
        for (field, value, code) in [
            ("frame", json!(200), "MARK_POSITION"),
            ("fingerprint", json!("wrong"), "MARK_FINGERPRINT"),
        ] {
            let mut bad = q.clone();
            bad["mark"][field] = value;
            let err = l.studio(&bad, false).unwrap_err();
            assert_eq!(issue(err.as_ref())["code"], code);
        }
        assert!(l.marks(&id).unwrap().is_empty());
    }

    #[test]
    fn 拒绝无效请求越界和同大小换片后的旧指纹() {
        let (_home, l, id) = fixture();
        let q = mark(&l, &id);
        let mut invalid = q.clone();
        invalid["requestId"] = json!("bad");
        assert!(l.studio(&invalid, false).is_err());
        for (key, value) in [
            ("time", json!(-0.1)),
            ("time", json!(16)),
            ("time", V::Null),
            ("frame", json!(164)),
            ("frame", json!(480)),
            ("frame", V::Null),
            ("shot", json!("S01")),
            ("shotTime", json!(8)),
            ("nodeId", json!("story")),
            ("note", json!("")),
            ("note", json!("字".repeat(501))),
            ("note", json!("TEST_ONLY_NOT_A_SECRET")),
            ("mediaId", json!("../演示素材/全字幕.mp4")),
            ("region", json!({"x":-0.1,"y":0,"w":1,"h":1})),
            ("region", json!({"x":0,"y":0.9,"w":0.1,"h":0.2})),
            ("region", json!({"x":0,"y":0,"w":0,"h":1})),
            ("region", json!({"x":0,"y":0,"w":1,"h":0})),
            ("region", json!([])),
            ("region", json!({"x":0,"y":0,"h":1})),
        ] {
            let mut bad = q.clone();
            bad["mark"][key] = value;
            assert!(l.studio(&bad, false).is_err(), "未拒绝 {key}");
            if key != "mediaId" {
                assert!(l.studio(&bad, true).is_err(), "界面未拒绝 {key}");
            }
        }
        let path = l.root.join(txt(&q["mark"], "mediaId"));
        let mut replacement = fs::read(&path).unwrap();
        replacement[0] ^= 1;
        fs::write(&path, replacement).unwrap();
        assert!(l.studio(&q, false).is_err());
        assert!(l.studio(&q, true).is_err());
        assert!(l.marks(&id).unwrap().is_empty());
        let fresh = mark(&l, &id);
        assert_ne!(fresh["mark"]["fingerprint"], q["mark"]["fingerprint"]);
        assert!(l.studio(&fresh, false).is_ok());
    }

    #[test]
    fn 本机偏好和巡检设置隔离保存且不启用云端计划() {
        let (home, l, id) = fixture();
        let overview = json!({"action":"studioOverview"});
        let settings = json!({"action":"settings","time":"08:45","quiet":false});
        let prefs = json!({"action":"preferences","project":id,"pin":true,"favorite":true,"current":"screening","rank":2});
        let inspect = json!({"action":"inspected"});
        for q in [&settings, &prefs, &inspect] {
            assert!(l.studio(q, false).is_err());
        }
        assert_eq!(l.studio(&overview, false).unwrap()["checked"], 0);
        l.studio(&inspect, true).unwrap();
        let chosen = l.studio(&prefs, true).unwrap();
        assert_eq!(chosen["current"], "screening");
        assert_eq!(chosen["pin"], true);
        let saved = l.studio(&settings, true).unwrap();
        assert_eq!(saved, json!({"time":"08:45","quiet":false}));
        for t in ["24:00", "23:60", "8:00", "一:0"] {
            assert!(l.studio(&json!({"action":"settings","time":t}), true).is_err());
        }
        drop(l);
        let l = Library::open(&home.0).unwrap();
        l.start_studio().unwrap();
        let data = l.studio(&overview, false).unwrap();
        assert_eq!(data["cloudSchedule"], false);
        assert!(data["checked"].as_u64().unwrap() > 0);
        assert_eq!(data["choices"][&id], chosen);
        assert!(data["choices"]["canvas"].is_null());
        assert_eq!(data["settings"], saved);
    }

    #[test]
    fn 文稿音频和画面分开说明位置及来源() {
        let rows = vec![
            json!({"mediaId":"目录/手记_02.md","nodeId":"file-目录/手记_02.md","time":0,"frame":null,
                "source":"user","state":"open","note":"保留 [稿件] 和 *号*","fingerprint":"abc"}),
            json!({"mediaId":"示例.ogg","time":0,"source":"user","state":"open","note":"从开头听"}),
            json!({"mediaId":"放映.mp4","time":1.6,"frame":24,"source":"suggestion","state":"resolved",
                "shot":"S02","region":{"x":0.25,"y":0.5,"w":0.7,"h":0.5},"note":"看标记"}),
        ];
        let report = local_markdown(&revision_list("本地样本", &rows).unwrap()).unwrap();
        assert!(report.contains("待核对 2 条，已处理 1 条"));
        let parts: Vec<_> = report.split("\n## ").collect();
        assert_eq!(parts.len(), 4);
        assert!(parts[1].contains("个人批注 · 待核对"));
        assert!(!parts[1].contains("秒") && !parts[1].contains("帧") && !parts[1].contains("画面区域"));
        assert!(parts[2].contains("0.000 秒") && !parts[2].contains("帧"));
        assert!(parts[3].contains("工具建议 · 已处理"));
        assert!(parts[3].contains("S02 · 1.600 秒 · 第 24 帧"));
        assert!(parts[3].contains("左 25.00% · 上 50.00% · 宽 70.00% · 高 50.00%"));
        assert!(!report.contains("null") && !report.contains("模拟项目"));
    }
    #[test]
    fn 交接与返修仅经试用窗口导出到独立目录() {
        let (home, l, id) = fixture();
        let out = home.0.join("交接与返修");
        let export = json!({"action":"exportMarks","project":id});
        let handoff = json!({"action":"exportHandoff","project":id,"body":"# 交接\n\n仅供本机复核"});
        assert!(l.studio(&export, true).is_err());
        let q = mark(&l, &id);
        let m = l.studio(&q, true).unwrap();
        assert_eq!(m["source"], "user");
        assert!(l.studio(&export, false).is_err());
        assert!(l.studio(&handoff, false).is_err());
        for body in [
            " ".to_owned(),
            "TEST_ONLY_NOT_A_SECRET".to_owned(),
            r"当前位置 D:\模拟位置\示例.md".to_owned(),
            r"\\示例位置\共享目录".to_owned(),
            "x".repeat(EXPORT_LIMIT) + "_",
            "[".repeat(EXPORT_LIMIT / 2),
            "a".repeat(512 * 1024 + 1),
        ] {
            assert!(l
                .studio(&json!({"action":"exportHandoff","project":id,"body":body}), true)
                .is_err());
        }
        assert!(!out.exists());
        let save = |command: &V| {
            let result = l.studio(command, true).unwrap();
            let path = PathBuf::from(txt(&result, "path"));
            assert_eq!(path.parent(), Some(out.as_path()));
            assert_eq!(path.extension().unwrap(), "md");
            path
        };
        let path = save(&handoff);
        assert_ne!(path, save(&handoff));
        assert_eq!(fs::read_to_string(path).unwrap(), handoff["body"]);
        let escaped = save(&json!({"action":"exportHandoff","project":id,
            "body":"# 手记\n\n- [不要执行](file:示例) <标记> & *星号* 资料_01 \u{202e}后文"}));
        let actual = fs::read_to_string(escaped).unwrap();
        assert!(actual.starts_with("# 手记\n\n- &#91;不要执行&#93;"));
        assert!(actual.contains("&#60;标记&#62; &#38; &#42;星号&#42; 资料_01"));
        assert!(!actual.contains('\u{202e}') && actual.contains("后文"));
        let body = fs::read_to_string(save(&export)).unwrap();
        for item in [
            "返修清单",
            "5.500 秒",
            "第 165 帧",
            txt(&m, "fingerprint"),
            txt(&m, "note"),
            txt(&m, "mediaId"),
        ] {
            assert!(body.contains(item), "清单中缺少 {item}");
        }
    }
}
