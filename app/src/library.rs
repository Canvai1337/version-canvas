//! 发现库只写试用索引，不调用项目代码和 Git。目录批次成功后再替换可见记录。
use crate::{discovery, gitops::Res, ledger, lock, samples};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value as V};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
mod groups;
mod upgrade;
pub(crate) mod studio;
mod timing;
pub(crate) mod stream;
#[cfg(test)]
mod tests;
use groups::*;
type R<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn now() -> u64 {
    crate::safety::now() / 1000
}
fn txt<'a>(v: &'a V, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn list(v: &V) -> impl Iterator<Item = &V> {
    v.as_array().into_iter().flatten()
}
fn names(v: &V) -> Vec<String> {
    list(v).filter_map(|x| x.as_str().map(str::to_owned)).collect()
}
fn plain(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| {
        m.is_dir() && m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000 | 0x100000) == 0
    })
}
fn component(s: &str) -> bool {
    discovery::allowed(s)
}
fn check_folder(root: &Path, s: &str) -> R<PathBuf> {
    if crate::places::ACTIVE{return Ok(discovery::checked(root,s,true)?)}
    if !plain(root) {
        return Err("根目录离线或不安全".into());
    }
    let mut p = root.to_owned();
    for c in s.split('/') {
        if !component(c) {
            return Err("只允许范围内的普通目录".into());
        }
        p.push(c);
        if !plain(&p) {
            return Err("目录不可用或为链接，保留原有记录".into());
        }
    }
    Ok(p)
}
fn safe_label(s: &str) -> R<&str> {
    let v = s.trim();
    if v.is_empty()
        || v.chars().count() > 160
        || v.chars().any(char::is_control)
        || v.contains(['\\', ':', '/'])
        || crate::managed::check_message(v).is_err()
    {
        return Err("请用简短名称或说明，不含路径、网址或敏感信息".into());
    }
    Ok(v)
}
pub struct Library {
    db: Connection,
    root: PathBuf,
    next: Instant,
}
pub fn handles(a: &str) -> bool {
    matches!(
        a,
        "library"
            | "discover"
            | "pauseScan"
            | "resumeScan"
            | "cancelScan"
            | "organize"
            | "detail"
            | "watchLibrary"
            | "reveal"
            | "suggest"
            | "librarySummary"
            | "libraryLog"
            | "assetUsage"
    )
}
impl Library {
    pub fn open(home: &Path) -> Res<Self> {
        Self::connect(home).map_err(|e| e.to_string())
    }
    fn connect(home: &Path) -> R<Self> {
        let data = home.join(crate::trial::DATA);
        let path = data.join("项目库.sqlite3");
        for ext in ["", "-wal", "-shm", "-journal"] {
            if data
                .join(format!("项目库.sqlite3{ext}"))
                .symlink_metadata()
                .is_ok_and(|m| !m.is_file() || m.file_attributes() & 0x400 != 0)
            {
                return Err("不能通过链接载入索引".into());
            }
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS kv(k TEXT PRIMARY KEY,v TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS queue(seq INTEGER PRIMARY KEY,dir TEXT UNIQUE NOT NULL);
            CREATE TABLE IF NOT EXISTS pending(dir TEXT PRIMARY KEY,item TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS locations(dir TEXT PRIMARY KEY,item TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS edits(seq INTEGER PRIMARY KEY,at INTEGER NOT NULL,record TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS guidance(seq INTEGER PRIMARY KEY,at INTEGER,project TEXT,note TEXT,source TEXT,rid TEXT UNIQUE);
            CREATE TABLE IF NOT EXISTS logs(seq INTEGER PRIMARY KEY,at INTEGER,summary TEXT);")?;
        let inst = Self {
            db: conn,
            root: home.join(samples::LIB),
            next: Instant::now() + Duration::from_secs(300),
        };
        if inst.state()["state"] == "running" {
            inst.set_phase("paused")?;
            inst.log("上次扫描未完成，可从保留位置继续")?;
        }
        Ok(inst)
    }
    fn get(&self, k: &str) -> Option<V> {
        let s: String = self
            .db
            .query_row("SELECT v FROM kv WHERE k=?", [k], |r| r.get(0))
            .ok()?;
        serde_json::from_str(&s).ok()
    }
    fn put(&self, k: &str, v: &V) -> R<()> {
        self.db
            .execute("INSERT OR REPLACE INTO kv VALUES(?,?)", params![k, v.to_string()])?;
        Ok(())
    }
    fn log(&self, s: &str) -> R<()> {
        self.db
            .execute("INSERT INTO logs(at,summary) VALUES(?,?)", params![now(), s])?;
        Ok(())
    }
    fn state(&self) -> V {
        self.get("scan").unwrap_or_else(||json!({"state":"idle","selected":[],"visited":0,"remaining":0,"skipped":0,"warnings":[],"finished":0}))
    }
    fn set_phase(&self, phase: &str) -> R<()> {
        let mut s = self.state();
        s["state"] = json!(phase);
        self.put("scan", &s)
    }
    fn roots(&self) -> Vec<String> {
        if crate::places::ACTIVE{return crate::places::aliases()}
        if !plain(&self.root) {
            return vec![];
        }
        let mut dirs: Vec<_> = fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| plain(&e.path()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|c| component(c))
            .collect();
        dirs.sort();
        dirs
    }
    fn selected(&self, q: &V) -> R<Vec<String>> {
        let roots = self.roots();
        let mut chosen = vec![];
        for v in q["roots"].as_array().ok_or("请选择目录范围")? {
            let c = v.as_str().ok_or("目录不正确")?.to_string();
            if !roots.contains(&c) {
                return Err("仅能扫描已登记的目录".into());
            }
            if !chosen.contains(&c) {
                chosen.push(c)
            }
        }
        Ok(chosen)
    }
    pub fn can_begin(&self)->Res<()>{
        if matches!(txt(&self.state(), "state"), "running" | "paused") {
            return Err("请先完成或取消当前扫描".into());
        }
        Ok(())
    }
    pub fn scan_registered(&mut self,roots:&[String])->Res<()>{
        self.begin(roots).map_err(|_|"已保存所选位置，未能开始盘点。请在发现与整理中重试。".into())
    }
    fn begin(&self, roots: &[String]) -> R<()> {
        if roots.is_empty() {
            return Err("请至少选择一个目录".into());
        }
        self.can_begin()?;
        let tx = self.db.unchecked_transaction()?;
        if crate::places::ACTIVE {
            // 与扫描起点同时登记，只保存重新核对所需的位置，不备份 Git 授权。
            self.put("scopeRecovery", &crate::places::recovery::snapshot())?;
        }
        self.put("previous", &self.state())?;
        self.db.execute_batch("DELETE FROM pending; DELETE FROM queue;")?;
        for dir in roots {
            self.db.execute("INSERT INTO queue(dir) VALUES(?)", [dir])?;
        }
        self.put("scan",&json!({"state":"running","selected":roots,"visited":0,"remaining":roots.len(),"skipped":0,"warnings":[],"finished":0}))?;
        self.log(&format!("开始只读盘点 · {} 个范围", roots.len()))?;
        tx.commit()?;
        Ok(())
    }
    fn step(&self) -> R<bool> {
        let mut state = self.state();
        if state["state"] != "running" {
            return Ok(false);
        }
        let tx = self.db.unchecked_transaction()?;
        let limit = Instant::now() + Duration::from_millis(45);
        for _ in 0..12 {
            let path: Option<String> = self
                .db
                .query_row("SELECT dir FROM queue ORDER BY seq LIMIT 1", [], |r| r.get(0))
                .optional()?;
            let Some(path) = path else { break };
            self.db.execute("DELETE FROM queue WHERE dir=?", [&path])?;
            state["visited"] = json!(state["visited"].as_u64().unwrap_or_default() + 1);
            let mut skipped = state["skipped"].as_u64().unwrap_or_default();
            let mut warnings = names(&state["warnings"]);
            match discovery::step_scoped(&self.root, &path, &names(&state["selected"])) {
                Ok(step) => {
                    for child in step.children {
                        self.db
                            .execute("INSERT OR IGNORE INTO queue(dir) VALUES(?)", [child])?;
                    }
                    if let Some(item) = step.item {
                        self.db.execute(
                            "INSERT OR REPLACE INTO pending VALUES(?,?)",
                            params![path, item.to_string()],
                        )?;
                    }
                    skipped += step.skipped as u64;
                    warnings.extend(step.warnings);
                }
                Err(_) => {
                    skipped += 1;
                    warnings.push(format!("{path} · 无法安全读取，请核实位置"));
                }
            }
            warnings.truncate(80);
            state["warnings"] = json!(warnings);
            state["skipped"] = json!(skipped);
            if Instant::now() >= limit {
                break;
            }
        }
        let remain: i64 = self
            .db
            .query_row("SELECT count(*) FROM queue", [], |r| r.get(0))?;
        state["remaining"] = json!(remain);
        if remain == 0 {
            self.finish(&names(&state["selected"]))?;
            state["state"] = json!("done");
            state["finished"] = json!(now());
            self.log(&format!(
                "盘点完成 · {} 个目录，跳过 {} 项",
                state["visited"], state["skipped"]
            ))?;
        }
        self.put("scan", &state)?;
        tx.commit()?;
        Ok(remain > 0)
    }
    fn read_map(&self, table: &str) -> R<BTreeMap<String, V>> {
        let mut stmt = self
            .db
            .prepare(&format!("SELECT dir,item FROM {table} ORDER BY dir"))?;
        let mut out = BTreeMap::new();
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (dir, s) = row?;
            out.insert(dir, serde_json::from_str(&s)?);
        }
        Ok(out)
    }
    fn finish(&self, selected: &[String]) -> R<()> {
        let mut old = self.read_map("locations")?;
        let mut staged = self.read_map("pending")?;
        for (path, item) in old.iter_mut() {
            if !selected
                .iter()
                .any(|c| path == c || path.starts_with(&(c.to_owned() + "/")))
            {
                continue;
            }
            if let Some(next) = staged.get_mut(path) {
                if let Some(old_git) = item["git"].as_str().or(item["knownGit"].as_str()) {
                    if next["git"].is_null() && next["gitMarker"] == true {
                        next["knownGit"] = json!(old_git);
                        next["evidence"]
                            .as_array_mut()
                            .ok_or("无证据列表")?
                            .push(json!("仅保留上次同仓线索，本轮未能重新核实"));
                    }
                }
                let active: BTreeSet<_> = list(&next["files"]).map(|f| txt(f, "path").to_owned()).collect();
                for mut f in list(&item["files"]).cloned() {
                    if !active.contains(txt(&f, "path")) {
                        f["missing"] = json!(true);
                        next["files"].as_array_mut().ok_or("缺少文件列表")?.push(f);
                    }
                }
            } else {
                item["missing"] = json!(true)
            }
        }
        old.extend(staged);
        // 只有体积相同且需比对的普通小文件才计算摘要。不使用时间戳推断同一内容。
        fingerprint(&self.root, &mut old, selected);
        for (path, item) in old {
            self.db.execute(
                "INSERT OR REPLACE INTO locations VALUES(?,?)",
                params![path, item.to_string()],
            )?;
        }
        self.db.execute("DELETE FROM pending", [])?;
        Ok(())
    }
    fn logs(&self) -> R<Vec<V>> {
        let mut s = self
            .db
            .prepare("SELECT at,summary FROM logs ORDER BY seq DESC LIMIT 80")?;
        let rows = s.query_map([], |r| {
            Ok(json!({"time":r.get::<_,u64>(0)?,"summary":r.get::<_,String>(1)?}))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub(crate) fn project_locations(&self,id:&str)->Res<Vec<String>>{
        let catalog=self.catalog().map_err(|_|"暂时无法核对项目库")?;
        let p=catalog.projects.get(id).filter(|p|p["git"]==true && p["ignored"]!=true && p["missing"]!=true)
            .ok_or("没有可用的 Git 仓库，先检查项目位置。")?;
        Ok(names(&p["locations"]))
    }
    fn catalog(&self) -> R<Catalog> {
        let mut s = self.db.prepare("SELECT record FROM edits ORDER BY seq")?;
        let mut edits = vec![];
        for e in s.query_map([], |r| r.get::<_, String>(0))? {
            edits.push(serde_json::from_str(&e?)?)
        }
        let mut notes = vec![];
        let mut s = self
            .db
            .prepare("SELECT seq,at,project,note,source FROM guidance ORDER BY seq DESC")?;
        for n in s.query_map([],|r|Ok(json!({"id":r.get::<_,i64>(0)?.to_string(),"time":r.get::<_,u64>(1)?,"project":r.get::<_,String>(2)?,"note":r.get::<_,String>(3)?,"source":r.get::<_,String>(4)?})))?{notes.push(n?)}
        Ok(Catalog::build(self.read_map("locations")?, edits, notes))
    }
    fn change(&self, q: &V, ui: bool) -> R<()> {
        let c = self.catalog()?;
        let id = txt(q, "project");
        let op = if ui { txt(q, "op") } else { "note" };
        if !c.projects.contains_key(id) {
            return Err("项目已变化，请刷新后再试".into());
        }
        let mut record = json!({"project":id,"op":op,"retained":c.projects[id]["locations"]});
        let tx = self.db.unchecked_transaction()?;
        match op {
            "rename" => record["name"] = json!(safe_label(txt(q, "name"))?),
            "merge" | "dismiss" => {
                let other = txt(q, "other");
                if other == id || !c.projects.contains_key(other) {
                    return Err("请确认两个不同的项目".into());
                }
                record["other"] = json!(other);
                record["otherLocations"] = c.projects[other]["locations"].clone();
            }
            "split" => {
                let loc = txt(q, "location");
                let project = &c.projects[id];
                let members = names(&project["locations"]);
                if members.len() < 2 || !members.iter().any(|v| v == loc) {
                    return Err("请选择当前项目中的一个位置".into());
                }
                record["location"] = json!(loc);
                record["new"] = json!(uuid::Uuid::new_v4().to_string());
            }
            "ignore" | "restore" => {}
            "note" => {
                let note = safe_label(txt(q, "note"))?;
                let source = if ui { "user" } else { "suggestion" };
                let rid = if ui {
                    uuid::Uuid::new_v4().to_string()
                } else {
                    ledger::hash(safe_label(txt(q, "requestId"))?)
                };
                if let Some((prior, text)) = self
                    .db
                    .query_row("SELECT project,note FROM guidance WHERE rid=?", [&rid], |r| {
                        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                    })
                    .optional()?
                {
                    if prior == id && text == note {
                        return Ok(());
                    }
                    return Err("同一请求编号不能变更建议".into());
                }
                self.db.execute(
                    "INSERT INTO guidance(at,project,note,source,rid) VALUES(?,?,?,?,?)",
                    params![now(), id, note, source, rid],
                )?;
            }
            _ => return Err("未知整理动作".into()),
        }
        let desc = match op {
            "rename" => "更名",
            "merge" => "关联项目",
            "split" => "拆分位置",
            "ignore" => "隐藏",
            "restore" => "恢复显示",
            "dismiss" => "分开保留",
            _ if ui => "用户备注",
            _ => "工具建议",
        };
        if op != "note" {
            self.db.execute(
                "INSERT INTO edits(at,record) VALUES(?,?)",
                params![now(), record.to_string()],
            )?;
        }
        self.log(&format!("{desc} · {}", txt(&c.projects[id], "name")))?;
        tx.commit()?;
        Ok(())
    }
    pub fn call(&mut self, q: &V, ui: bool) -> Res<V> {
        self.request(q, ui).map_err(|e| e.to_string())
    }
    pub fn backup_input(&self, id: &str) -> R<V> {
        let catalog = self.catalog()?;
        let mut detail = catalog.detail(id)?;
        let roots: BTreeSet<_> = self
            .read_map("locations")?
            .keys()
            .filter_map(|p| p.split('/').next().map(str::to_owned))
            .collect();
        detail["scopes"] = json!(roots);
        Ok(detail)
    }
    #[cfg(test)]
    pub fn complete_test_scan(&self) {
        while self.step().unwrap() {}
    }
    fn request(&mut self, q: &V, ui: bool) -> R<V> {
        let a = txt(q, "action");
        if !ui
            && !matches!(
                a,
                "library"
                    | "detail"
                    | "librarySummary"
                    | "libraryLog"
                    | "assetUsage"
                    | "suggest"
                    | "discover"
            )
        {
            return Err("本机工具只可查阅索引、请求只读盘点或提交建议".into());
        }
        match a {
            "libraryStamp" => return Ok(json!(self.db.total_changes())),
            "assetUsage" => {
                let digest = txt(q, "digest");
                let file = txt(q, "file");
                let c = self.catalog()?;
                let items: Vec<_> = c
                    .shared
                    .iter()
                    .filter(|v| v["digest"] == digest || names(&v["paths"]).iter().any(|p| p == file))
                    .collect();
                return Ok(json!({"items":items,"source":"已登记目录的内容索引"}));
            }
            "library" | "librarySummary" => {}
            "libraryLog" => return Ok(json!({"log":self.logs()?})),
            "discover" => {
                let roots = self.selected(q)?;
                self.begin(&roots)?;
            }
            "watchLibrary" => {
                let roots = self.selected(q)?;
                self.put("watched", &json!(roots))?;
                self.next = Instant::now() + Duration::from_secs(300);
                self.log("已更新日常只读复查范围")?;
            }
            "pauseScan" if self.state()["state"] == "running" => self.set_phase("paused")?,
            "resumeScan" if self.state()["state"] == "paused" => self.set_phase("running")?,
            "cancelScan" if matches!(txt(&self.state(), "state"), "running" | "paused") => {
                let tx = self.db.unchecked_transaction()?;
                self.db.execute_batch("DELETE FROM pending;DELETE FROM queue;")?;
                self.put("scan", &self.get("previous").ok_or("没有之前的索引状态")?)?;
                self.log("已取消本轮扫描，保留上次索引")?;
                tx.commit()?;
            }
            "organize" | "suggest" => {
                self.change(q, ui)?;
                if !ui {
                    return Ok(json!({"project":q["project"],"source":"suggestion"}));
                }
            }
            "detail" => return self.catalog()?.detail(txt(q, "project")),
            "reveal" => {
                let dir = txt(q, "location");
                if !self.read_map("locations")?.contains_key(dir) {
                    return Err("位置未登记".into());
                }
                crate::explorer(&check_folder(&self.root, dir)?, false)?;
                return Ok(json!(true));
            }
            _ => return Err("没有可执行的项目库操作".into()),
        }
        let c = self.catalog()?;
        let mut items: Vec<_> = c.projects.values().cloned().collect();
        items.sort_by(|a, b| {
            b["modified"]
                .as_u64()
                .cmp(&a["modified"].as_u64())
                .then(txt(a, "name").cmp(txt(b, "name")))
        });
        if !ui {
            for p in &mut items {
                p.as_object_mut().unwrap().remove("keywords");
            }
        }
        let mut result = json!({"stamp":self.db.total_changes(),"root":self.root,"roots":self.roots(),"watched":self.get("watched").unwrap_or(json!([])),"scan":self.state(),"projects":items,"suggestions":c.suggestions,"shared":c.shared,"notes":c.notes,"log":self.logs()?});
        result["suggestionsTruncated"] = json!(c.truncated);
        if crate::places::ACTIVE&&ui {
            result["paths"]=crate::places::paths();
            for item in result["projects"].as_array_mut().unwrap(){
                if item["git"]==true{
                    item["gitPaths"]=json!(crate::places::workspaces::paths(&names(&item["locations"])));
                }
            }
        }
        if a == "librarySummary" {
            result.as_object_mut().unwrap().remove("log");
            result["sharedCount"] = json!(c.shared.len());
            result.as_object_mut().unwrap().remove("shared");
            for p in result["projects"].as_array_mut().unwrap() {
                p.as_object_mut().unwrap().remove("locations");
            }
        }
        Ok(result)
    }
    fn tick(&mut self) -> Duration {
        let idle = Duration::from_millis(400);
        if Instant::now() >= self.next {
            self.next = Instant::now() + Duration::from_secs(300);
            let dirs = names(&self.get("watched").unwrap_or(V::Null));
            if !dirs.is_empty() && !matches!(txt(&self.state(), "state"), "running" | "paused") {
                let _ = self.begin(&dirs);
            }
        }
        if self.state()["state"] != "running" {
            return idle;
        }
        match self.step() {
            Ok(true) => Duration::from_millis(30),
            Ok(false) => idle,
            Err(_) => {
                let _ = self.set_phase("failed");
                let _ = self.log("扫描中断，旧索引未被覆盖。");
                idle
            }
        }
    }
}
pub fn run(app: crate::App) {
    std::thread::spawn(move || {
        if let Some(ref library) = app.library {
            loop {
                let wait = lock(library).tick();
                std::thread::sleep(wait)
            }
        }
    });
}
