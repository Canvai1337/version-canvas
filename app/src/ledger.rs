//! 试用版的任务账本。单一后台持有连接，和手动 Git 操作共用操作锁。
use crate::{
    gitops::{self, Res},
    inventory, managed, trial,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value as V};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use uuid::Uuid;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
mod audit;
pub(crate) mod offline;
mod views;
use std::cell::{Cell, RefCell};
pub struct Ledger {
    invalid: RefCell<BTreeSet<String>>,
    watching: Cell<bool>,
    db: Connection,
    pub root: PathBuf,
}
fn now() -> i64 {
    (crate::safety::now() / 1000) as i64
}
// 本进程的变更序号供窗口复用原有的索引检查。只传数字，不携带提问、目录或文件内容。
static PENDING_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn pending_revision() -> u64 {
    PENDING_REVISION.load(std::sync::atomic::Ordering::Relaxed)
}
fn pending_changed() {
    PENDING_REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
fn uid() -> String {
    Uuid::new_v4().to_string()
}
fn strv<'a>(v: &'a V, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn strings(v: &V) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f.as_str().map(String::from))
        .collect()
}
fn key(p: &Path) -> String {
    if crate::places::ACTIVE{return crate::places::workspaces::label(p)}
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
fn turn_key(ai: &str, q: &V) -> String {
    hash(&format!("{}:{}:{}", ai, strv(q, "turn"), strv(q, "part")))
}
fn round_number(task: &V) -> usize {
    task["turns"].as_array().map_or(1, |turns| turns.len().max(1))
}
// 同一任务可跨轮次。任务号只定位记录，不能证明回报来自当前轮次。
fn check_round(task: &V, q: &V, ui: bool) -> Result<()> {
    let ai = strv(task, "ai");
    let round = round_number(task);
    let bound = !strv(q, "turn").is_empty() || !strv(q, "part").is_empty()
        || q["hook"] == true || strv(q, "task").is_empty();
    let mismatch = q.get("ai").is_some() && q["ai"] != ai
        || q.get("session").is_some() && task["session"] != hash(strv(q, "session"))
        || q.get("round").is_some() && q["round"] != round
        || bound && task["source"] != turn_key(ai, q);
    // 旧接口单轮仍可只传任务号。续轮后工具传原 turn/part，人工确认传表单读取时的轮序。
    if mismatch || round > 1 && !bound && !(ui && q["round"] == round) {
        return Err("任务轮次不匹配".into());
    }
    Ok(())
}
pub fn hash(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn clean(s: &str) -> Result<&str> {
    managed::check_message(s)?;
    if s.trim().is_empty()
        || s.chars().any(char::is_control)
        || s.chars().count() > 160
        || [
            "password",
            "token",
            "bearer ",
            "secret",
            "credential",
            "api_key",
            "api-key",
            "cookie",
            "密钥",
            "私钥",
            "口令",
            ":\\",
            "https://",
            "sk-",
        ]
        .iter()
        .any(|k| s.to_lowercase().contains(k))
    {
        return Err("请填写简短说明，不要包含凭据、网址或本机路径。".into());
    }
    Ok(s.trim())
}
// 工具正常停止也会报告 ask。只有明确附带可展示的问题，才需要用户答复。
fn update_question(t: &mut V, q: &V, state: &str) -> Result<()> {
    t.as_object_mut().ok_or("任务记录损坏")?.remove("question");
    if state == "ask" && q["hook"] != true && !strv(q, "question").trim().is_empty() {
        t["question"] = json!(clean(strv(q, "question"))?);
    }
    Ok(())
}
fn scope(q: &V) -> Result<Vec<String>> {
    let mut out = vec![];
    if let Some(fs) = q.get("files") {
        let fs = fs.as_array().ok_or("文件范围格式错误")?;
        for f in fs {
            let s = f.as_str().ok_or("文件路径格式错误")?;
            managed::safe_name(s)?;
            if !out.iter().any(|a: &String| a.eq_ignore_ascii_case(s)) {
                out.push(s.to_owned())
            }
        }
    }
    Ok(out)
}
fn overlap(a: &[String], b: &[String]) -> bool {
    a.is_empty() || b.is_empty() || a.iter().any(|x| b.iter().any(|y| x.eq_ignore_ascii_case(y)))
}
impl Ledger {
    pub fn open(root: PathBuf, file: &Path) -> Res<Self> {
        let db = Connection::open(file).map_err(|e| e.to_string())?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
        CREATE TABLE IF NOT EXISTS project(id TEXT PRIMARY KEY,mode TEXT NOT NULL,paused INTEGER NOT NULL,epoch INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS scans(place TEXT PRIMARY KEY,snapshot TEXT NOT NULL,checked INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS events(id INTEGER PRIMARY KEY,place TEXT,at INTEGER,kind TEXT,summary TEXT,task TEXT);
        CREATE INDEX IF NOT EXISTS by_place ON events(place,id);
        CREATE INDEX IF NOT EXISTS by_task_event ON events(task,id);
        CREATE TABLE IF NOT EXISTS tasks(id TEXT PRIMARY KEY,place TEXT,record TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS by_task_place ON tasks(place);
        CREATE TABLE IF NOT EXISTS tickets(id TEXT PRIMARY KEY,place TEXT,body TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS receipts(request TEXT PRIMARY KEY,digest TEXT NOT NULL,response TEXT);
        CREATE TABLE IF NOT EXISTS cursors(consumer TEXT PRIMARY KEY,pos INTEGER NOT NULL);").map_err(|e|e.to_string())?;
        db.execute(
            "INSERT INTO project SELECT ?1,'B',0,0 WHERE NOT EXISTS(SELECT 1 FROM project)",
            [uid()],
        )
        .map_err(|e| e.to_string())?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS issues(event INTEGER PRIMARY KEY,code TEXT,reason TEXT,rid TEXT,action TEXT);
        CREATE TABLE IF NOT EXISTS alert_page(consumer TEXT PRIMARY KEY, confirmed TEXT NOT NULL DEFAULT '[]', offered TEXT NOT NULL DEFAULT '[]', receipt TEXT NOT NULL DEFAULT '');
        CREATE TABLE IF NOT EXISTS decision_event(event INTEGER PRIMARY KEY,decision TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS operations(request TEXT PRIMARY KEY,place TEXT,rid TEXT,action TEXT,task TEXT,plan TEXT,state TEXT,reason TEXT,revision TEXT);
        CREATE INDEX IF NOT EXISTS op_place ON operations(place,state);
        CREATE TABLE IF NOT EXISTS decisions(id TEXT PRIMARY KEY,place TEXT,at INTEGER,kind TEXT,scope TEXT,note TEXT,source TEXT,task TEXT,revision TEXT);
        CREATE INDEX IF NOT EXISTS by_decision_place ON decisions(place,scope);
        CREATE TABLE IF NOT EXISTS windows(consumer TEXT PRIMARY KEY,lo INTEGER,hi INTEGER,receipt TEXT);
        ").map_err(|e|e.to_string())?;
        let book = Self {
            db,
            root,
            invalid: RefCell::default(),
            watching: Cell::new(false),
        };
        book.mark_all_dirty();
        Ok(book)
    }
    fn settings(&self) -> Result<(String, String, bool, i64)> {
        Ok(self
            .db
            .query_row("SELECT id,mode,paused,epoch FROM project ORDER BY rowid LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?)
    }
    fn settings_for(&self,p:&Path)->Result<(String,String,bool,i64)>{
        if !crate::places::ACTIVE{return self.settings()}
        let id=crate::places::workspaces::grant(p)?;
        Ok(self.db.query_row("SELECT id,mode,paused,epoch FROM project WHERE id=?",[&id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))
            .optional()?.unwrap_or_else(||(id,"B".to_string(),false,0)))
    }
    fn log(&self, p: &Path, k: &str, msg: &str, task: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO events(place,at,kind,summary,task) VALUES(?,?,?,?,?)",
            params![key(p), now(), k, msg, task],
        )?;
        Ok(())
    }
    pub fn mark_dirty(&self, p: &Path) {
        self.invalid.borrow_mut().insert(key(p));
    }
    pub fn mark_all_dirty(&self) {
        self.invalid
            .borrow_mut()
            .extend(trial::known(&self.root).iter().map(|p| key(p)));
    }
    pub fn set_watching(&self, on: bool) {
        self.watching.set(on);
    }
    pub fn check(&self, p: &Path) -> Res<V> {
        self.collect(p).map_err(|e| e.to_string())
    }
    fn collect(&self, p: &Path) -> Result<V> {
        self.mark_dirty(p);
        trial::validate(&self.root, p)?;
        let snap = inventory::inspect(p)?;
        let place = key(p);
        let prev: Option<String> = self
            .db
            .query_row("SELECT snapshot FROM scans WHERE place=?", [&place], |r| r.get(0))
            .optional()?;
        let tx = self.db.unchecked_transaction()?;
        if let Some(text) = prev {
            let old: V = serde_json::from_str(&text)?;
            if snap["head"] != old["head"] || snap["branch"] != old["branch"] {
                let id = strv(&snap, "head");
                self.log(
                    p,
                    "head",
                    &format!("{} · 当前存档 {}", strv(&snap, "branch"), &id[..id.len().min(8)]),
                    "",
                )?;
            }
            let mut paths = BTreeSet::new();
            for v in [&old, &snap] {
                if let Some(items) = v["files"].as_object() {
                    paths.extend(items.keys().cloned())
                }
                paths.extend(strings(&v["dirty"]));
            }
            let old_dirty: BTreeSet<_> = strings(&old["dirty"]).into_iter().collect();
            let new_dirty: BTreeSet<_> = strings(&snap["dirty"]).into_iter().collect();
            for f in paths {
                let before = &old["files"][&f];
                let after = &snap["files"][&f];
                let why = if before == after && old_dirty.contains(&f) == new_dirty.contains(&f) {
                    continue;
                } else if after.is_null() {
                    "移出清单"
                } else if before.is_null() {
                    "新增"
                } else if old_dirty.contains(&f) && !new_dirty.contains(&f) {
                    "已无未存改动"
                } else {
                    "变化"
                };
                self.log(p, "file", &format!("{why} · {f}"), "")?;
            }
        } else {
            self.log(p, "baseline", "已建立工作目录基准", "")?
        }
        self.db.execute(
            "INSERT OR REPLACE INTO scans VALUES(?,?,?)",
            params![place, snap.to_string(), now()],
        )?;
        tx.commit()?;
        self.invalid.borrow_mut().remove(&place);
        Ok(snap)
    }
    pub fn route_tasks(&self,paths:&[PathBuf])->Res<Vec<V>>{
        let mut out=Vec::new();
        for p in paths{
            let rows=self.tasks(p).map_err(|_|"任务索引不可用。")?;
            for t in rows{
                out.push(json!({"id":t["id"],"title":t["title"],"ai":t["ai"],"state":t["state"],
                    "base":t["base"],"commit":t["commit"],"worktreePath":p,
                    "branch":t["branch"],"created":t["created"]}))
            }
        }
        Ok(out)
    }
    fn tasks(&self, p: &Path) -> Result<Vec<V>> {
        let mut stmt = self
            .db
            .prepare("SELECT record FROM tasks WHERE place=? ORDER BY rowid DESC")?;
        let rows = stmt.query_map([key(p)], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(serde_json::from_str(&r?)?)
        }
        Ok(out)
    }
    fn put(&self, p: &Path, task: &V) -> Result<()> {
        self.db.execute(
            "INSERT INTO tasks VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET record=excluded.record",
            params![strv(task, "id"), key(p), task.to_string()],
        )?;
        Ok(())
    }
}

impl Ledger {
    fn apply(&self, p: &Path, q: &V, s: &V, ui: bool) -> Result<V> {
        let (project, mode, paused, epoch) = self.settings_for(p)?;
        let a = strv(q, "action");
        if matches!(a, "save" | "fork") {
            if paused {
                return Err("任务写入已暂停".into());
            }
            if mode != "C" {
                return Err("尚未启用画布统一执行".into());
            }
        }
        let tasks = self.tasks(p)?;
        let active = |t: &&V| matches!(strv(t, "state"), "run" | "ask");
        match a {
            "progress" => self.record_progress(p, q, tasks, ui),
            "decision" => self.record_decision(p, q, tasks, ui),
            "mode" | "pause" => {
                if !ui {
                    return Err("只有本机设置可改权限".into());
                }
                let mut enabled = mode == "C";
                let mut stop = paused;
                if a == "mode" {
                    enabled = match strv(q, "mode") {
                        "C" => true,
                        "B" => false,
                        _ => return Err("未知模式".into()),
                    };
                    if enabled&&self.db.query_row("SELECT count(*) FROM tasks WHERE json_extract(record,'$.state') IN ('run','ask')",[],|r|r.get::<_,i64>(0))?>0{
                        return Err("仍有进行中的任务，先完成或中断，再开启统一执行。".into())
                    }
                } else {
                    stop = q["paused"].as_bool().ok_or("请选择暂停状态")?;
                }
                self.db.execute(
                    "INSERT INTO project(id,mode,paused,epoch) VALUES(?,?,?,1)
                     ON CONFLICT(id) DO UPDATE SET mode=excluded.mode,paused=excluded.paused,epoch=project.epoch+1",
                    params![project,if enabled { "C" } else { "B" }, stop],
                )?;
                self.log(
                    p,
                    a,
                    if stop {
                        "已暂停任务写入"
                    } else if enabled {
                        "当前项目已启用画布统一执行"
                    } else {
                        "当前项目只提供存档建议"
                    },
                    "",
                )?;
                Ok(json!({"ok":true}))
            }
            "start" => {
                let ai = strv(q, "ai");
                if !matches!(
                    ai,
                    "Codex" | "Claude Code" | "Dot" | "DeepSeek Harness" | "Antigravity" | "用户"
                ) {
                    return Err("请核对任务来源".into());
                }
                let title = clean(strv(q, "title"))?;
                let files = scope(q)?;
                let source = turn_key(ai, q);
                if !strv(q, "turn").is_empty() {
                    if let Some(t) = tasks
                        .iter()
                        .find(|t| t["source"] == source || strings(&t["turns"]).contains(&source))
                    {
                        return Ok(json!({"task":t["id"],"existing":true}));
                    }
                }
                if !strv(q, "session").is_empty() {
                    let session = hash(strv(q, "session"));
                    if let Some(mut t) = tasks
                        .iter()
                        .filter(active)
                        .find(|t| t["ai"] == ai && t["session"] == session && strings(&t["files"]) == files)
                        .cloned()
                    {
                        if strv(q, "turn").is_empty() {
                            if t["source"] != source {
                                return Err("任务轮次不匹配".into());
                            }
                            if t["state"] == "run" {
                                return Ok(json!({"task":t["id"],"existing":true}));
                            }
                        }
                        let mut turns = strings(&t["turns"]);
                        turns.push(source.clone());
                        t["turns"] = json!(turns);
                        t["source"] = json!(source);
                        t.as_object_mut().ok_or("任务记录损坏")?.remove("progress");
                        t["updated"] = json!(now());
                        update_question(&mut t, q, "run")?;
                        t["state"] = json!("run");
                        self.put(p, &t)?;
                        self.log(p, a, &format!("{ai} 继续本任务"), strv(&t, "id"))?;
                        return Ok(json!({"task":t["id"],"continued":true}));
                    }
                }
                for t in tasks.iter().filter(active) {
                    if overlap(&files, &strings(&t["files"])) {
                        return Err("有任务占用相同范围或范围未知，请先核实，或另开独立工作树。".into());
                    }
                }
                let id = uid();
                let t = json!({"id":id,"title":title,"ai":ai,"state":"run","created":now(),"updated":now(),"files":files,
                    "commit":"","source":source,"turns":[source],"session":hash(strv(q,"session")),"base":s["head"],"branch":s["branch"],"before":s["dirty"],"mode":mode,"epoch":epoch,"grant":project});
                self.put(p, &t)?;
                self.log(p, a, &format!("{ai} 开始 · {title}"), &id)?;
                Ok(json!({"task":id}))
            }
            "finish" => {
                let id = if strv(q, "task").is_empty() && !strv(q, "session").is_empty() {
                    let session = hash(strv(q, "session"));
                    let source = turn_key(strv(q, "ai"), q);
                    let mut matches = tasks
                        .iter()
                        .filter(active)
                        .filter(|t| t["ai"] == q["ai"] && t["session"] == session && t["source"] == source);
                    let t = matches.next().ok_or("没有匹配的活跃任务")?;
                    if matches.next().is_some() {
                        return Err("任务轮次不匹配".into());
                    }
                    strv(t, "id")
                } else {
                    strv(q, "task")
                };
                let mut t = tasks
                    .iter()
                    .find(|t| t["id"] == id)
                    .ok_or("当前工作目录没有这个任务")?
                    .clone();
                check_round(&t, q, ui)?;
                let state = strv(q, "state");
                if !matches!(state, "done" | "stop" | "error" | "ask" | "run") {
                    return Err("未知任务状态".into());
                }
                if t["state"] == state {
                    if state == "ask" && q["hook"] != true && !strv(q, "question").trim().is_empty() {
                        update_question(&mut t, q, state)?;
                        self.put(p, &t)?;
                    }
                    return Ok(json!({"task":id,"existing":true}));
                }
                if !active(&&t) {
                    return Err("本轮已结束，不自动重新激活。".into());
                }
                if state == "done" {
                    t["progress"] = json!(100);
                }
                update_question(&mut t, q, state)?;
                t["state"] = json!(state);
                t["updated"] = json!(now());
                let mut result = match state {
                    "done" => "已完成，等待核对",
                    "ask" if t["question"].is_string() => "等待答复",
                    "ask" => "等待继续",
                    "error" => "出错，保留现场",
                    "run" => "继续任务",
                    _ => "中断，保留现场",
                };
                if state == "done" {
                    let scope = strings(&t["files"]);
                    let original = strings(&t["before"]);
                    let mut after = serde_json::Map::new();
                    for f in strings(&s["dirty"]) {
                        if (scope.is_empty() || scope.contains(&f))
                            && !original.contains(&f)
                            && s["files"][&f].is_string()
                        {
                            after.insert(f.clone(), s["files"][&f].clone());
                        }
                    }
                    t["after"] = V::Object(after);
                    // 已由执行者存档：仅关联经显式指定并可验证的直接子提交。
                    if !strv(q, "commit").is_empty() {
                        let sha = strv(s, "head");
                        if q["commit"] != sha
                            || t["branch"] != s["branch"]
                            || t["base"] != gitops::line(p, &["show", "-s", "--format=%P", sha])
                        {
                            return Err("不是从本轮起点产生的直接提交，不能自动关联。".into());
                        }
                        let changes = gitops::split0(
                            &gitops::must(
                                p,
                                &["diff", "--name-only", "-z", "--no-renames", strv(&t, "base"), sha],
                                None,
                            )?
                            .out,
                        );
                        if changes.is_empty()
                            || changes.iter().any(|f| !scope.contains(f) || original.contains(f))
                        {
                            return Err("现有存档含未确认归属的文件，请手动核实".into());
                        }
                        t["commit"] = json!(sha);
                        t["saved"] = json!(changes);
                        t["remaining"] = json!(strings(&s["dirty"])
                            .into_iter()
                            .filter(|f| scope.contains(f))
                            .collect::<Vec<_>>());
                        result = "已关联执行者的存档";
                    }
                }
                self.put(p, &t)?;
                self.log(p, a, &format!("{} · {result}", strv(&t, "title")), id)?;
                Ok(json!({"task":id,"commit":t["commit"]}))
            }
            "preview" | "save" => {
                let ticket: V = if a == "save" {
                    let text = self
                        .db
                        .query_row(
                            "SELECT body FROM tickets WHERE id=? AND place=?",
                            params![strv(q, "ticket"), key(p)],
                            |r| r.get::<_, String>(0),
                        )
                        .optional()?
                        .ok_or("没有有效预览，请重新核对。")?;
                    let ticket: V = serde_json::from_str(&text)?;
                    if ticket["expires"].as_i64().unwrap_or_default() <= now() {
                        return Err("票据超时，请重新预览".into());
                    }
                    if ticket["epoch"] != epoch || ticket["ui"] != ui || ticket["mode"] != "C" || ticket["grant"]!=project {
                        return Err("预览已过期或权限改变，请重新预览。".into());
                    }
                    ticket
                } else {
                    V::Null
                };
                let id = if a == "save" {
                    strv(&ticket, "task")
                } else {
                    strv(q, "task")
                };
                let mut t = tasks.iter().find(|t| t["id"] == id).ok_or("任务不存在")?.clone();
                if t["state"] != "done" || !strv(&t, "commit").is_empty() {
                    return Err("任务未完成或已经存档。".into());
                }

                if t["base"] != s["head"] || t["branch"] != s["branch"] {
                    return Err("支线或起点已改变，请先核对既有存档。".into());
                }
                let after = t["after"].as_object().ok_or("缺少任务范围")?;
                let mut files = if a == "save" {
                    strings(&ticket["files"])
                } else {
                    scope(q)?
                };
                if files.is_empty() {
                    files = after.keys().cloned().collect()
                }
                if files.is_empty() {
                    return Err("没有可归属的改动。登记前的修改、删除和已忽略内容不自动纳入。".into());
                }
                if files
                    .iter()
                    .any(|f| after.get(f) != Some(&s["files"][f]) || !s["files"][f].is_string())
                {
                    return Err("文件不属于该任务，或完成后又发生了变化。保留现场，请人工复核。".into());
                }
                if tasks
                    .iter()
                    .filter(active)
                    .any(|other| overlap(&files, &strings(&other["files"])))
                {
                    return Err("另有任务正在处理这些文件".into());
                }
                if a == "preview" {
                    let message = clean(strv(q, "message"))?;
                    let plan = managed::proposal(p, &files)?;
                    if plan["head"] != t["base"] || plan["branch"] != t["branch"] {
                        return Err("核对时支线发生变化".into());
                    }
                    let again = inventory::inspect(p)?;
                    if files.iter().any(|f| again["files"][f] != s["files"][f]) {
                        return Err("核对时文件发生变化".into());
                    }
                    let token = uid();
                    let body = json!({"task":id,"files":files,"message":message,"plan":plan,"mode":mode,"ui":ui,"epoch":epoch,"grant":project,"expires":now()+600});
                    self.db.execute(
                        "INSERT INTO tickets VALUES(?,?,?)",
                        params![token, key(p), body.to_string()],
                    )?;
                    return Ok(
                        json!({"ticket":token,"files":files,"head":s["head"],"branch":s["branch"],"message":message}),
                    );
                }
                if !ui && (t["mode"] != "C" || strings(&t["files"]).is_empty() || t["epoch"] != epoch || t["grant"]!=project) {
                    return Err("本地接口只可处理在统一模式下登记了明确文件范围的任务".into());
                }
                let remaining = after
                    .keys()
                    .filter(|f| !files.contains(f))
                    .cloned()
                    .collect::<Vec<_>>();
                let marked = format!(
                    "{}\n\nCanvas-Request: {}",
                    strv(&ticket, "message"),
                    hash(strv(q, "requestId"))
                );
                let commit = managed::save(p, &ticket["plan"], &marked, strv(&t, "ai"))?;
                t["saved"] = json!(files);
                t.as_object_mut().ok_or("任务记录损坏")?.remove("issue");
                t["remaining"] = json!(remaining);
                t["commit"] = json!(commit);
                t["updated"] = json!(now());
                self.put(p, &t)?;
                self.log(
                    p,
                    a,
                    &format!("已存档 {} · {}", &commit[..8], strv(&ticket, "message")),
                    id,
                )?;
                Ok(json!({"task":id,"commit":commit,"saved":files,"remaining":remaining}))
            }
            "fork" => {
                let from = strv(q, "from");
                let name = clean(strv(q, "name"))?;
                if name.chars().count() > 60
                    || name.contains(['\\', '/', ':'])
                    || gitops::path_issue(name).is_some()
                {
                    return Err("目录名无效或过长".into());
                }
                if from != strv(s, "head") {
                    return Err("请从当前工作树的已核实版本创建支线。".into());
                }
                let dest = self.root.join(name);
                let branch = if crate::places::ACTIVE{
                    crate::places::workspaces::fork(p,from,name,&dest)?
                }else{managed::fork(p, from, name, &dest)?};
                trial::validate(&self.root, &dest)?;
                self.log(p, a, &format!("新建独立工作树 · {name}"), "")?;
                Ok(json!({"path":dest,"branch":branch}))
            }
            _ => Err("未知操作".into()),
        }
    }
}

#[cfg(test)]
#[path = "../../.code/manager_tests.rs"]
mod manager_tests;
#[cfg(test)]
#[path = "../../.code/round_tests.rs"]
mod round_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::tests::Dir;
    use std::fs;
    struct Lab {
        b: Ledger,
        p: PathBuf,
        _d: Dir,
    }
    impl Lab {
        fn new() -> Self {
            let d = Dir::plain();
            let root = d.0.join("试验项目");
            fs::create_dir(&root).unwrap();
            let p = trial::bootstrap(&root).unwrap();
            let b = Ledger::open(root, &d.0.join("state.sqlite3")).unwrap();
            Self { b, p, _d: d }
        }
        fn send(&self, mut q: V, ui: bool) -> Res<V> {
            if q.get("path").is_none() {
                q["path"] = json!(&self.p)
            }
            if q.get("requestId").is_none() {
                q["requestId"] = json!(uid())
            }
            self.b.call(&q, ui)
        }
        fn ui(&self, q: V) -> V {
            self.send(q, true).unwrap()
        }
        fn allow(&self) {
            self.ui(json!({"action":"mode","mode":"C"}));
        }
        fn begin(&self) -> V {
            self.ui(json!({"action":"start","title":"补全出行提示","ai":"Codex","files":["出门.md"]}))["task"]
                .clone()
        }
        fn ready(&self) -> (V, V) {
            let id = self.begin();
            fs::write(self.p.join("出门.md"), "晴天").unwrap();
            self.ui(json!({"action":"finish","state":"done","task":id}));
            let preview = self.ui(json!({"action":"preview","task":id,"message":"记录天气"}));
            (id, preview["ticket"].clone())
        }
    }
    #[test]
    fn 画布任务携带登记时的分支与工作树但不带工具会话或草稿() {
        let l = Lab::new();
        let task = l.begin();
        let rows = l.b.route_tasks(std::slice::from_ref(&l.p)).unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row["id"], task);
        assert_eq!(row["worktreePath"], json!(l.p));
        assert_eq!(row["branch"], gitops::line(&l.p, &["branch", "--show-current"]));
        assert!(row["created"].as_i64().unwrap() > 0);
        for key in ["session", "source", "turns", "files", "before", "grant"] {
            assert!(row.get(key).is_none());
        }
        assert!(l.b.route_tasks(&[]).unwrap().is_empty());
    }
    #[test]
    fn 摘要批量和强制检查分层() {
        let l = Lab::new();
        l.b.set_watching(true);
        let a = l.ui(json!({"action":"summary"}));
        assert_eq!(a["cached"], false);
        assert!(a.get("tasks").is_none() && a.get("events").is_none());
        let b = l.ui(json!({"action":"batch","paths":[l.p,l.p,l._d.0]}));
        assert_eq!(b["items"][0]["cached"], true);
        assert_eq!(b["items"][1]["code"], "UNAVAILABLE");
        fs::write(l.p.join("新增.md"), "test").unwrap();
        l.b.mark_dirty(&l.p);
        let c = l.ui(json!({"action":"summary"}));
        assert_eq!(c["dirty"], 1);
        assert_eq!(c["cached"], false);
        let digest = l.ui(json!({"action":"digest","consumer":"qa","compact":true}));
        assert_eq!(digest["cached"], json!([trial::SEED]));
        assert_eq!(digest["counts"]["file"], 1);
        assert!(digest.get("events").is_none());
        assert_eq!(l.ui(json!({"action":"summary","fresh":true}))["cached"], false);
    }
    #[test]
    fn 分页确认后新增不丢且重启续读() {
        let mut l = Lab::new();
        l.b.check(&l.p).unwrap();
        let tx = l.b.db.unchecked_transaction().unwrap();
        for _ in 0..300 {
            l.b.log(&l.p, "file", "模拟改动", "").unwrap()
        }
        tx.commit().unwrap();
        let first = l.ui(json!({"action":"digest","consumer":"test"}));
        assert_eq!(first["events"].as_array().unwrap().len(), 300);
        assert_eq!(first["more"], true);
        l.b.log(&l.p, "file", "下一页", "").unwrap();
        assert!(l
            .send(
                json!({"action":"ack","consumer":"other","receipt":first["receipt"]}),
                false
            )
            .is_err());
        let ack = l.ui(json!({"action":"ack","consumer":"test","receipt":first["receipt"]}));
        assert_eq!(ack["acknowledged"], 300);
        l.b = Ledger::open(l.b.root.clone(), &l._d.0.join("state.sqlite3")).unwrap();
        let next = l.ui(json!({"action":"digest","consumer":"test"}));
        assert_eq!(next["since"], 300);
        assert_eq!(next["through"], 302);
        assert_eq!(next["events"][1]["summary"], "下一页");
    }
    #[test]
    fn 明确失败不冒充中断且票据能追到任务() {
        let l = Lab::new();
        l.allow();
        let (id, ticket) = l.ready();
        fs::write(l.p.join("出门.md"), "阴天").unwrap();
        let rid = uid();
        let q = json!({"action":"save","ticket":ticket,"requestId":rid});
        let e = l.send(q.clone(), true).unwrap_err();
        assert!(e.contains("CONTENT_CHANGED"));
        assert_eq!(l.send(q, true).unwrap_err(), e);
        let s = l.ui(json!({"action":"status"}));
        assert_eq!(s["tasks"][0]["archive"], "blocked");
        assert_eq!(s["tasks"][0]["state"], "done");
        assert_eq!(s["tasks"][0]["acceptance"], "pending");
        assert_eq!(s["events"][0]["requestId"], rid);
        assert_eq!(s["events"][0]["task"], id);
        assert_eq!(s["alerts"][0]["code"], "CONTENT_CHANGED");
        let records = l.ui(json!({"action":"reconcile"}));
        assert_eq!(records["items"][0]["state"], "failed");
        assert_eq!(records["items"].as_array().unwrap().len(), 1);
    }
    #[test]
    fn 中断后依据请求标记和真实提交核实不重写() {
        let mut l = Lab::new();
        l.allow();
        let (_id, ticket) = l.ready();
        let rid = uid();
        let q = json!({"action":"save","ticket":ticket,"requestId":rid});
        let rev = l.ui(q.clone())["commit"].clone();
        // 测试库模拟引用已落盘、数据库未收到返回值。
        l.b.db
            .execute(
                "UPDATE operations SET state='pending',revision='' WHERE request=?",
                [hash(&rid)],
            )
            .unwrap();
        l.b.db
            .execute("UPDATE receipts SET response=NULL WHERE request=?", [hash(&rid)])
            .unwrap();
        l.b = Ledger::open(l.b.root.clone(), &l._d.0.join("state.sqlite3")).unwrap();
        let audit = l.ui(json!({"action":"reconcile"}));
        assert_eq!(audit["items"][0]["state"], "verified");
        assert_eq!(l.ui(json!({"action":"status"}))["uncertain"], json!([]));
        assert_eq!(audit["items"][0]["commit"], rev);
        assert!(l.send(q, true).unwrap_err().contains("UNCERTAIN"));
        assert_eq!(gitops::line(&l.p, &["rev-list", "--count", "HEAD"]), "3");
        l.b.db
            .execute(
                "UPDATE operations SET request='no-marker' WHERE request=?",
                [hash(&rid)],
            )
            .unwrap();
        assert_eq!(
            l.ui(json!({"action":"reconcile"}))["items"][0]["state"],
            "unknown"
        );
        let full = l.ui(json!({"action":"status"}));
        let batch = l.ui(json!({"action":"batch","paths":[l.p],"queue":true}));
        assert_eq!(full["uncertain"][0]["code"], "UNCERTAIN");
        assert_eq!(full["uncertain"],batch["items"][0]["uncertain"]);
    }
    #[test]
    fn 只有明确提问才进入待确认_工具停止与继续不算待办() {
        let l = Lab::new();
        let id = l.begin();
        let batch = json!({"action":"batch","paths":[l.p],"queue":true});
        let read = || l.ui(batch.clone())["items"][0]["waiting"].clone();
        l.ui(json!({"action":"finish","task":id,"state":"ask","hook":true}));
        assert_eq!(read(),json!([]));
        l.ui(json!({"action":"finish","task":id,"state":"ask","question":"用长版还是短版？"}));
        assert_eq!(read()[0]["question"], "用长版还是短版？");
        let full = l.ui(json!({"action":"status"}));
        assert_eq!(full["waiting"],read());
        assert!(l.send(batch.clone(),false).unwrap()["items"][0].get("waiting").is_none());
        assert!(l.send(json!({"action":"status"}),false).unwrap()["tasks"][0].get("question").is_none());
        l.ui(json!({"action":"progress","task":id,"state":"run","progress":60}));
        assert_eq!(read(),json!([]));
        assert!(l.send(json!({"action":"progress","task":id,"state":"ask","progress":62,"question":"password=example"}),true).is_err());
        assert_eq!(read(),json!([]));
    }
    #[test]
    fn 完成后变动由摘要和详情给出相同依据() {
        let l=Lab::new();
        l.allow();
        let (id,_)=l.ready();
        fs::write(l.p.join("出门.md"),"后来又修改").unwrap();
        let batch=l.ui(json!({"action":"batch","paths":[l.p],"queue":true,"fresh":true}));
        let full=l.ui(json!({"action":"status"}));
        let item=&batch["items"][0]["alerts"][0];
        assert_eq!(item["task"],id);
        assert_eq!(item["needsChoice"],true);
        assert_eq!(item["taskTitle"],"补全出行提示");
        assert_eq!(item,&full["alerts"][0]);
    }
    #[test]
    fn 进度不代替完成工具不能验收() {
        let l = Lab::new();
        l.allow();
        let id = l.begin();
        let p = l.ui(json!({"action":"progress","state":"ask","task":id,"progress":100}));
        assert_eq!(p["progress"], 99);
        assert_eq!(p["state"], "ask");
        assert_eq!(p["archive"], "unsaved");
        assert!(l
            .send(
                json!({"action":"progress","state":"done","task":id,"progress":100}),
                false
            )
            .is_err());
        fs::write(l.p.join("出门.md"), "天气").unwrap();
        l.ui(json!({"action":"finish","task":id,"state":"done"}));
        let t = l.ui(json!({"action":"preview","task":id,"message":"记录天气"}));
        let rev = l.ui(json!({"action":"save","ticket":t["ticket"]}))["commit"].clone();
        let decision =
            json!({"action":"decision","kind":"continue","scope":"标签方案","task":id,"note":"保留另一套"});
        assert_eq!(l.send(decision, false).unwrap()["source"], "suggestion");
        let accept =
            json!({"action":"decision","kind":"accept","task":id,"note":"人工已核对测试记录","revision":rev});
        assert!(l.send(accept.clone(), false).is_err());
        assert_eq!(l.ui(json!({"action":"task","task":id}))["acceptance"], "pending");
        let mut wrong = accept.clone();
        wrong["revision"] = json!("no");
        assert!(l.send(wrong, true).is_err());
        l.ui(accept);
        let s = l.ui(json!({"action":"task","task":id}));
        assert_eq!(s["acceptance"], "accepted");
        assert_eq!(s["archive"], "saved");
        assert_eq!(s["protection"], "local");
        assert_eq!(
            l.ui(json!({"action":"decisions"}))["decisions"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(gitops::line(&l.p, &["rev-parse", "HEAD"]), rev);
    }
    #[test]
    fn 一项任务的不同文件分别列出风险() {
        let l = Lab::new();
        l.allow();
        let files = ["体积样本.bin", "偏好.ini", "普通.md"];
        let id = l.ui(json!({"action":"start","title":"组合排除","files":files,"ai":"Dot"}))["task"].clone();
        let big = fs::File::create_new(l.p.join(files[0])).unwrap();
        big.set_len(21 * 1024 * 1024).unwrap();
        drop(big);
        fs::write(l.p.join(files[1]), "TEST_ONLY_NOT_A_SECRET").unwrap();
        fs::write(l.p.join(files[2]), "普通").unwrap();
        fs::write(l.p.join("缓存.log"), "模拟").unwrap();
        l.ui(json!({"action":"finish","task":id,"state":"done"}));
        for f in &files[..2] {
            let q = json!({"action":"preview","task":id,"message":"核对","files":[f]});
            assert!(l.send(q, false).is_err());
        }
        let status = l.ui(json!({"action":"status"}));
        let code = |i: usize| {
            status["alerts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["path"] == files[i])
                .unwrap()["code"]
                .clone()
        };
        assert_eq!(code(0), "TOO_LARGE");
        assert_eq!(code(1), "SENSITIVE");
        assert_eq!(code(2), "UNSAVED");
        assert_eq!(status["alerts"].as_array().unwrap().len(), 3);
        assert!(!status.to_string().contains("TEST_ONLY_NOT_A_SECRET"));
        assert!(!status["dirty"].to_string().contains("缓存.log"));
    }
    #[test]
    fn 新增事项不会被旧确认吞掉() {
        let l = Lab::new();
        let q = json!({"action":"digest","consumer":"isolated"});
        let a = l.ui(q.clone());
        l.b.log(&l.p, "file", "刚新增的文件", "").unwrap();
        l.ui(json!({"action":"ack","consumer":"isolated","receipt":a["receipt"]}));
        let b = l.ui(q);
        assert_eq!(b["events"].as_array().unwrap().len(), 1);
        assert_eq!(b["events"][0]["summary"], "刚新增的文件");
    }
    #[test]
    fn 超时与暂停的拦截原因有区别() {
        let l = Lab::new();
        l.allow();
        let (_, t) = l.ready();
        l.b.db
            .execute(
                "UPDATE tickets SET body=json_set(body,'$.expires',1) WHERE id=?",
                [t.as_str().unwrap()],
            )
            .unwrap();
        assert!(l
            .send(json!({"action":"save","ticket":t}), true)
            .unwrap_err()
            .contains("TICKET_EXPIRED"));
        l.ui(json!({"action":"pause","paused":true}));
        assert!(l
            .send(json!({"action":"save","ticket":t}), true)
            .unwrap_err()
            .contains("PAUSED"));
        assert_eq!(gitops::line(&l.p, &["rev-list", "--count", "HEAD"]), "2");
    }

    #[test]
    fn 默认只读与权限不得从接口提权() {
        let l = Lab::new();
        let (_id, t) = l.ready();
        assert!(l.send(json!({"action":"mode","mode":"C"}), false).is_err());
        assert!(l.send(json!({"action":"save","ticket":t}), true).is_err());
        assert!(l.send(json!({"action":"status","path":l._d.0}), true).is_err());
        l.allow();
        assert!(l.send(json!({"action":"save","ticket":t}), true).is_err());
        let requests = [
            json!({"action":"start","ai":"Dot","title":"api_key=EXAMPLE"}),
            json!({"action":"start","ai":"Codex","title":"试一下","files":["../越界"]}),
        ];
        for q in requests {
            assert!(l.send(q, false).is_err())
        }
        assert_eq!(gitops::line(&l.p, &["rev-list", "--count", "main"]), "2");
    }
    #[test]
    fn 保存一次后重启重放仍只产生一版() {
        let mut l = Lab::new();
        l.allow();
        let (id, t) = l.ready();
        let request = json!({"action":"save","ticket":t,"requestId":"test-same-req"});
        let reply = l.ui(request.clone());
        l.b = Ledger::open(l.b.root.clone(), &l._d.0.join("state.sqlite3")).unwrap();
        assert_eq!(l.ui(request), reply);
        let status = l.ui(json!({"action":"status"}));
        assert_eq!(status["tasks"][0]["id"], id);
        assert_eq!(status["tasks"][0]["commit"], status["head"]);
        assert_eq!(gitops::line(&l.p, &["rev-list", "--count", "main"]), "3");
        assert!(l.send(json!({"action":"save","ticket":t}), true).is_err());
        assert!(l
            .send(
                json!({"action":"pause","paused":true,"requestId":"test-same-req"}),
                true
            )
            .is_err());
    }
    #[test]
    fn 预览后同名重写或暂停不入库() {
        let l = Lab::new();
        l.allow();
        let (_, t) = l.ready();
        fs::write(l.p.join("出门.md"), "阴天").unwrap();
        assert!(l.send(json!({"action":"save","ticket":t}), true).is_err());
        l.ui(json!({"action":"pause","paused":true}));
        assert!(l.send(json!({"action":"fork","name":"试-Codex-暂停","from":gitops::line(&l.p,&["rev-parse","HEAD"])}),true).is_err());
        assert_eq!(gitops::line(&l.p, &["rev-list", "--count", "main"]), "2");
    }
    #[test]
    fn 多任务同名拦截与旧改动隔离() {
        let l = Lab::new();
        l.allow();
        fs::write(l.p.join("出门.md"), "上轮草稿").unwrap();
        let id = l.begin();
        assert!(l
            .send(
                json!({"action":"start","ai":"Dot","title":"冲突","files":["出门.MD"]}),
                false
            )
            .is_err());
        let separate = l.ui(json!({"action":"start","ai":"Dot","title":"其他工作","files":["日程.txt"]}));
        assert!(!strv(&separate, "task").is_empty());
        fs::write(l.p.join("出门.md"), "改了旧稿").unwrap();
        fs::write(l.p.join("日程.txt"), "别的工作").unwrap();
        l.ui(json!({"action":"finish","task":id,"state":"done"}));
        assert!(l
            .send(json!({"action":"preview","task":id,"message":"保存"}), false)
            .is_err());
        assert!(l
            .send(
                json!({"action":"preview","task":id,"message":"保存","files":["日程.txt"]}),
                false
            )
            .is_err());
        assert!(l.send(json!({"action":"mode","mode":"C"}), true).is_err());
    }
    #[test]
    fn 摘要未确认则重放离线不推进() {
        let l = Lab::new();
        let q = json!({"action":"digest","consumer":"Dot"});
        let first = l.ui(q.clone());
        assert_eq!(l.ui(q.clone())["events"], first["events"]);
        l.ui(json!({"action":"ack","consumer":"Dot","receipt":first["receipt"]}));
        assert_eq!(l.ui(q.clone())["events"], json!([]));
        fs::create_dir(l.p.join("试作")).unwrap();
        fs::write(l.p.join("试作/甲.txt"), "a").unwrap();
        l.ui(q.clone());
        fs::write(l.p.join("试作/乙.txt"), "b").unwrap();
        let next = l.ui(q.clone());
        assert!(next["events"].to_string().contains("乙.txt"));
        let f = l.p.join(".git/config");
        let orig = fs::read(&f).unwrap();
        fs::write(&f, "[core]\n").unwrap();
        assert!(l
            .send(
                json!({"action":"ack","consumer":"Dot","receipt":next["receipt"]}),
                false
            )
            .is_err());
        fs::write(&f, orig).unwrap();
        assert_eq!(l.ui(q)["events"], next["events"]);
    }
    #[test]
    fn 试验工作树关联与旧仓拒绝() {
        let l = Lab::new();
        l.allow();
        let id = gitops::line(&l.p, &["rev-parse", "HEAD"]);
        let w = l.ui(json!({"action":"fork","from":id,"name":"试-Dot-明暗"}));
        let sub = l.ui(json!({"action":"status","path":w["path"]}));
        assert_eq!(sub["branch"], "试-Dot-明暗");
        assert_eq!(sub["head"], id);
        assert_eq!(gitops::line(&l.p, &["branch", "--show-current"]), "main");
        let other = l.b.root.join("无关项目");
        fs::create_dir(&other).unwrap();
        fs::create_dir(other.join(".git")).unwrap();
        assert!(l.send(json!({"path":other,"action":"status"}), false).is_err());
        assert_eq!(trial::known(&l.b.root).len(), 2);
    }
    #[test]
    fn 轮次号去重和既有存档关联() {
        let l = Lab::new();
        let q = json!({"action":"start","turn":"task-3","title":"记录天气","ai":"Codex","files":["出门.md"]});
        let id = l.ui(q.clone())["task"].clone();
        assert_eq!(l.ui(q)["task"], id);
        fs::write(l.p.join("出门.md"), "晴天").unwrap();
        gitops::must(&l.p, &["add", "--", "出门.md"], None).unwrap();
        gitops::must(&l.p, &["commit", "-m", "出行安排", "-m", "AI: Codex"], None).unwrap();
        let h = gitops::line(&l.p, &["rev-parse", "HEAD"]);
        l.ui(json!({"action":"finish","state":"done","commit":h,"task":id}));
        assert_eq!(l.ui(json!({"action":"status"}))["tasks"][0]["commit"], h);
        assert!(l
            .send(json!({"action":"preview","task":id,"message":"不要重复"}), true)
            .is_err());
    }
    #[test]
    fn 续轮与延迟事件不串任务() {
        let l = Lab::new();
        let q = json!({"action":"start","session":"local-a","turn":"first","ai":"Codex","title":"说明"});
        let first = l.ui(q.clone());
        let stop = json!({"action":"finish","session":"local-a","turn":"first","ai":"Codex","state":"ask"});
        l.ui(stop.clone());
        let second =
            l.ui(json!({"action":"start","session":"local-a","turn":"second","ai":"Codex","title":"继续"}));
        assert_eq!(first["task"], second["task"]);
        assert_eq!(l.ui(q)["existing"], true);
        assert!(l.send(stop, false).is_err());
        let s = l.ui(json!({"action":"status"}));
        assert_eq!(s["tasks"][0]["state"], "run");
        assert_eq!(s["tasks"].as_array().unwrap().len(), 1);
        assert!(!s.to_string().contains("local-a"));
    }
    #[test]
    fn 同轮分项与部分存档保留未选提示() {
        let l = Lab::new();
        l.allow();
        let id=l.ui(json!({"action":"start","turn":"r1","part":"a","ai":"Codex","title":"说明","files":["甲.md","乙.md"]}))["task"].clone();
        let other = l.ui(
            json!({"action":"start","turn":"r1","part":"b","ai":"Codex","title":"独立","files":["另.md"]}),
        )["task"]
            .clone();
        assert_ne!(id, other);
        for name in ["甲.md", "乙.md"] {
            fs::write(l.p.join(name), "说明").unwrap()
        }
        l.ui(json!({"action":"finish","task":id,"state":"done"}));
        let plan = l.ui(json!({"action":"preview","task":id,"files":["甲.md"],"message":"保存甲"}));
        l.ui(json!({"action":"save","ticket":plan["ticket"]}));
        let data = l.ui(json!({"action":"status"}));
        assert_eq!(data["dirty"], json!(["乙.md"]));
        assert_eq!(data["tasks"][1]["remaining"], json!(["乙.md"]));
        assert_eq!(data["tasks"][1]["saved"], json!(["甲.md"]));
    }
    #[test]
    fn 拒绝重定向真实公共目录() {
        let l = Lab::new();
        fs::write(l.p.join(".git/commondir"), "../..").unwrap();
        assert!(l.send(json!({"action":"status"}), true).is_err());
        assert!(trial::known(&l.b.root).is_empty());
    }
}
