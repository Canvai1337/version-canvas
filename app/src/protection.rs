//! 本机备份中心。所有目标固定在独立程序目录；只允许从不可变清单中的对象恢复。
use crate::{
    deps,
    gitops::{self, Res},
    library::Library,
    lock, samples, trial, vault, App,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value as V};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Write,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use uuid::Uuid;

mod archive;
mod history;
#[cfg(test)]
mod tests;
const M: u64 = 1024 * 1024;
pub(crate) const STORE: &str = if crate::places::ACTIVE{"本机备份库"}else{"模拟备份盘"};
const EXTRACT: &str = "恢复演练";
const CATALOG: &str = "画布档案与星屿便签";
const TTL: u64 = 600;
type R<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Images = BTreeMap<String, Vec<u8>>;

fn now() -> u64 {
    crate::safety::now() / 1000
}
fn uid() -> String {
    Uuid::new_v4().to_string()
}
fn text<'a>(v: &'a V, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
fn list(v: &V) -> impl Iterator<Item = &V> {
    v.as_array().into_iter().flatten()
}
fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
fn policy(q: &V) -> R<&str> {
    match text(q, "policy") {
        "B" => Ok("B"),
        "C" => Ok("C"),
        _ => Err("保护方式只能选 B 或 C".into()),
    }
}
fn plain(p: &Path) -> bool {
    p.symlink_metadata()
        .is_ok_and(|m| m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x100000 | 0x400000) == 0)
}
fn plain_dir(p: &Path) -> R<()> {
    if !p.is_dir() || !plain(p) {
        return Err("目录离线、为链接或不再可用，未打开。".into());
    }
    Ok(())
}
fn subdir(root: &Path, name: &str) -> R<PathBuf> {
    plain_dir(root)?;
    let p = root.join(name);
    if !p.try_exists()? {
        fs::create_dir(&p)?;
    }
    plain_dir(&p)?;
    Ok(p)
}
fn write_once(p: &Path, bytes: &[u8]) -> R<()> {
    let mut out = fs::File::create_new(p)?;
    out.write_all(bytes)?;
    out.sync_all()?;
    Ok(())
}
fn total(v: &V, k: &str) -> R<u64> {
    v[k].as_u64().ok_or_else(|| "容量或清单格式不正确".into())
}
fn amount(a: u64, b: u64) -> R<u64> {
    a.checked_add(b).ok_or_else(|| "备份体积超出支持范围".into())
}
fn included(v: &V) -> impl Iterator<Item = &V> {
    list(&v["files"]).filter(|f| f["included"] == true)
}
fn brief(v: &V) -> V {
    let mut row = v.clone();
    row.as_object_mut().unwrap().remove("files");
    row
}
fn safe_id(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
struct Ticket {
    body: V,
    images: Images,
    epoch: i64,
    expires: u64,
    ui: bool,
}
pub struct Center {
    home: PathBuf,
    root: PathBuf,
    marker: String,
    db: Connection,
    plans: HashMap<String, Ticket>,
}
pub fn handles(a: &str) -> bool {
    matches!(
        a,
        "protection"
            | "configureBackup"
            | "planBackup"
            | "backup"
            | "backupDetail"
            | "verifyBackup"
            | "restoreBackup"
            | "showRecovery"
    )
}
pub fn call(app: &App, q: &V, ui: bool) -> Res<V> {
    let _op = lock(&app.op);
    let mut store = lock(app.protection.as_ref().ok_or("备份服务未就绪")?);
    let mut lib = lock(app.library.as_ref().ok_or("项目库未连接")?);
    store.call(&mut lib, q, ui)
}
impl Center {
    pub fn open(home: &Path) -> Res<Self> {
        Self::connect(home).map_err(|e| e.to_string())
    }
    fn connect(home: &Path) -> R<Self> {
        let data = home.join(crate::trial::DATA);
        plain_dir(&data)?;
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let p = data.join(format!("保护记录.sqlite3{suffix}"));
            if p.symlink_metadata().is_ok() && (!p.is_file() || !plain(&p)) {
                return Err("保护记录位置异常".into());
            }
        }
        let db = Connection::open(data.join("保护记录.sqlite3"))?;
        db.execute_batch("PRAGMA journal_mode=WAL;PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS settings(marker TEXT PRIMARY KEY,total INTEGER,reserve INTEGER,epoch INTEGER);
            CREATE TABLE IF NOT EXISTS policies(id TEXT PRIMARY KEY,policy TEXT,cap INTEGER);
            CREATE TABLE IF NOT EXISTS versions(id TEXT PRIMARY KEY,project TEXT,body TEXT,checked INTEGER,restored TEXT,broken INTEGER);
            CREATE INDEX IF NOT EXISTS version_project ON versions(project);
            CREATE TABLE IF NOT EXISTS failures(at INTEGER,project TEXT,reason TEXT);
            CREATE TABLE IF NOT EXISTS requests(id TEXT PRIMARY KEY,fingerprint TEXT,response TEXT);")?;
        let root = home.join(STORE);
        let known: Option<String> = db
            .query_row("SELECT marker FROM settings", [], |r| r.get(0))
            .optional()?;
        let marker = if let Some(token) = known {
            token
        } else {
            let token = vault::init(&subdir(home, STORE)?)?;
            db.execute(
                "INSERT INTO settings VALUES(?,?,?,0)",
                params![token, 256 * M, 1024 * M],
            )?;
            token
        };
        let c = Self {
            home: home.into(),
            root,
            marker,
            db,
            plans: HashMap::new(),
        };
        if c.online() {
            if let Err(e) = c.import() {
                c.failure("", &format!("清单核对异常 · {e}"));
            }
        }
        Ok(c)
    }
    fn failure(&self, id: &str, why: &str) {
        let project = if id == "canvas"
            || id.len() <= 40 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            id
        } else {
            ""
        };
        let _ = self.db.execute(
            "INSERT INTO failures VALUES(?,?,?)",
            params![now(), project, why.chars().take(240).collect::<String>()],
        );
    }
    fn online(&self) -> bool {
        vault::check(&self.root, &self.marker).is_ok()
    }
    fn settings(&self) -> R<(u64, u64, i64)> {
        Ok(self
            .db
            .query_row("SELECT total,reserve,epoch FROM settings", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?)
    }
    fn limits(&self, id: &str) -> R<(String, u64)> {
        Ok(self
            .db
            .query_row("SELECT policy,cap FROM policies WHERE id=?", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?
            .unwrap_or(("B".into(), 128 * M)))
    }
    fn insert(&self, id: &str, b: &V) -> R<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO versions VALUES(?,?,?,0,'',0)",
            params![id, text(b, "project"), b.to_string()],
        )?;
        Ok(())
    }
    fn manifest(&self, id: &str) -> R<V> {
        if !safe_id(id) {
            return Err("快照编号无效".into());
        }
        vault::check(&self.root, &self.marker)?;
        let folder = self.root.join("manifests");
        plain_dir(&folder)?;
        let p = folder.join(format!("{id}.json"));
        if !plain(&p) || !p.is_file() || p.metadata()?.len() > 16 * M {
            return Err("备份清单不可读，保留现场。".into());
        }
        let data = fs::read(&p)?;
        if sha(&data) != id {
            return Err("备份清单摘要不符，停止操作。".into());
        }
        let body: V = serde_json::from_slice(&data)?;
        if body["format"] != "canvas-1.9"
            || body["project"].as_str().is_none()
            || included(&body).count() == 0
            || total(&body, "count")? != included(&body).count() as u64
        {
            return Err("备份清单格式无效".into());
        }
        let logical = included(&body).try_fold(0u64, |n, f| amount(n, total(f, "size")?))?;
        if logical != total(&body, "logical")? {
            return Err("清单各项与文件合计不一致，拒绝恢复。".into());
        }
        Ok(body)
    }
    fn import(&self) -> R<()> {
        let path = subdir(&self.root, "manifests")?;
        for e in fs::read_dir(path)? {
            let e = e?;
            let name = e.file_name();
            let name = name.to_string_lossy();
            let Some(id) = name.strip_suffix(".json").filter(|s| safe_id(s)) else {
                continue;
            };
            if let Ok(body) = self.manifest(id) {
                self.insert(id, &body)?
            } else {
                self.db.execute("UPDATE versions SET broken=1 WHERE id=?", [id])?;
                self.failure("", "备份清单损坏，不能导入该版本。");
            }
        }
        Ok(())
    }
    fn history(&self, filter: &str) -> R<Vec<V>> {
        let mut st=self.db.prepare("SELECT id,body,checked,restored,broken FROM versions WHERE (?1='' OR project=?1) ORDER BY CAST(json_extract(body,'$.createdMs') AS INTEGER) DESC, rowid DESC")?;
        let mut rows = st.query([filter])?;
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            let mut b: V = serde_json::from_str(&r.get::<_, String>(1)?)?;
            let checked: u64 = r.get(2)?;
            let restored: String = r.get(3)?;
            let broken: bool = r.get(4)?;
            b["id"] = json!(r.get::<_, String>(0)?);
            b["state"] = json!(if broken {
                "damaged"
            } else if b["issues"] != 0 {
                "partial"
            } else if !restored.is_empty() {
                "restored"
            } else if checked > 0 {
                "verified"
            } else {
                "stored"
            });
            b["checked"] = json!(checked);
            b["restored"] = json!(restored);
            out.push(b);
        }
        Ok(out)
    }
    fn index(&self, lib: &mut Library, selected: &str) -> R<V> {
        let catalog = lib.call(&json!({"action":"librarySummary"}), false)?;
        let mut projects = vec![];
        let all = self.history("")?;
        let (total, reserve, _) = self.settings()?;
        let mut usage: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
        for row in &all {
            for f in included(row) {
                usage
                    .entry(text(row, "project").into())
                    .or_default()
                    .insert(text(f, "hash").into(), f["size"].as_u64().unwrap_or(0));
            }
        }
        let mut seen = BTreeMap::new();
        for p in list(&catalog["projects"]).filter(|p| p["ignored"] != true) {
            seen.insert(text(p, "id").to_owned(), (p["name"].clone(), p["kind"].clone()));
        }
        if !crate::places::ACTIVE{seen.insert("canvas".to_owned(), (json!(CATALOG), json!("档案")));}
        for row in &all {
            seen.entry(text(row, "project").into())
                .or_insert((row["name"].clone(), json!("历史项目")));
        }
        for (id, (name, kind)) in seen {
            let (policy, cap) = self.limits(&id)?;
            let mut history = all.iter().filter(|b| b["project"] == id);
            let first = history.next();
            let used = usage
                .get(&id)
                .into_iter()
                .flat_map(|m| m.values())
                .try_fold(0u64, |n, v| amount(n, *v))?;
            projects.push(json!({"id":id,"name":name,"kind":kind,"policy":policy,"limit":cap.min(total),"used":used,
                "count":first.map_or(0,|_|1+history.count()),"last":first.map_or(0,|r|r["time"].as_u64().unwrap_or_default()),
                "state":first.map_or("none",|r|strv_state(r)),"issues":first.and_then(|r|r["issues"].as_u64()).unwrap_or(0)}));
        }
        let history = all
            .iter()
            .filter(|b| selected.is_empty() || b["project"] == selected)
            .map(brief)
            .collect::<Vec<_>>();
        let mut failures = vec![];
        let mut stmt = self
            .db
            .prepare("SELECT at,project,reason FROM failures ORDER BY rowid DESC LIMIT 30")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            failures.push(json!({"time":r.get::<_,u64>(0)?,"project":r.get::<_,String>(1)?,"reason":r.get::<_,String>(2)?}))
        }
        let stats = if self.online() {
            vault::usage(&self.root)
                .and_then(|used| vault::free(&self.root).map(|free| (used, free)))
                .ok()
        } else {
            None
        };
        let (used, free) = stats.unwrap_or_default();
        Ok(
            json!({"root":self.root,"sameDisk":true,"project":selected,"total":total,"reserve":reserve,"used":used,"free":free,"online":stats.is_some(),
            "projects":projects,"history":history,"failures":failures,"version":crate::update::VERSION}),
        )
    }
}
fn strv_state(b: &V) -> &str {
    if b["state"] == "damaged" {
        "damaged"
    } else if b["issues"] != 0 {
        "partial"
    } else {
        text(b, "state")
    }
}

impl Center {
    fn plan_files(&self, lib: &mut Library, id: &str, mode: &str,reuse:Option<&Images>) -> R<(V, Images)> {
        let mut images = Images::new();
        let mut expand = 0;
        let (name, mut rows) = if !crate::places::ACTIVE && id == "canvas" {
            let (data, rows, extra) = archive::capture(&self.home)?;
            expand = extra;
            images = data;
            (CATALOG.to_owned(), rows)
        } else {
            let detail = lib.backup_input(id)?;
            if detail["project"]["ignored"] == true {
                return Err("请先恢复项目显示，避免误收忽略项。".into());
            }
            let name = text(&detail["project"], "name").to_owned();
            let mut rows = deps::analyze(&self.home.join(samples::LIB), &detail, mode)?;
            if detail["project"]["git"]==true&&crate::places::ACTIVE{
                expand=history::add(lib,id,reuse,&mut images,&mut rows)?;
            }else if detail["project"]["git"] == true {
                rows.push(json!({"path":"Git 历史未导入","status":"unknown","required":true,"included":false,"role":"版本历史","size":0,"via":[],"reason":"发现库只静态读取工作目录。此处不执行来源仓库指令，未收录它的 Git 历史。"}))
            }
            (name, rows)
        };
        let mut logical = 0;
        let mut issues = 0;
        let mut count = 0;
        let mut seen = std::collections::BTreeSet::new();
        for row in &mut rows {
            if row["included"] == true {
                let rel = text(row, "path");
                if !seen.insert(rel.to_lowercase()) {
                    return Err("有恢复路径大小写冲突，停止备份。".into());
                }
                let result = if let Some(bytes) = images.get(rel).or_else(||reuse.and_then(|m|m.get(rel))) {
                    Ok((sha(bytes), bytes.len() as u64))
                } else {
                    vault::fingerprint(&self.home.join(samples::LIB), rel)
                };
                match result {
                    Ok((hash, size)) => {
                        row["hash"] = json!(hash);
                        row["size"] = json!(size);
                        logical = amount(logical, size)?;
                        count += 1;
                    }
                    Err(_) => {
                        row["status"] = json!("unknown");
                        row["included"] = json!(false);
                        row["reason"] = json!("无法稳定读取或发现疑似敏感内容，未纳入。");
                    }
                }
            }
            if row["included"] != true && (row["status"] != "excluded" || row["required"] == true) {
                issues += 1
            }
        }
        Ok((
            json!({"format":"canvas-1.9","project":id,"name":name,"policy":mode,"expand":expand,"files":rows,"logical":logical,"count":count,"issues":issues}),
            images,
        ))
    }
    fn quote(&self, body: &V) -> R<(u64, u64, String)> {
        vault::check(&self.root, &self.marker)?;
        let id = text(body, "project");
        let mut owned = BTreeMap::new();
        for row in self.history(id)? {
            for f in included(&row) {
                owned.insert(text(f, "hash").to_owned(), total(f, "size")?);
            }
        }
        let used = owned.values().try_fold(0, |n, v| amount(n, *v))?;
        let mut unique = BTreeMap::new();
        for f in included(body) {
            unique.insert(text(f, "hash"), total(f, "size")?);
        }
        let (mut add, mut own) = (0, 0);
        let mut newest = String::new();
        for (hash, size) in unique {
            let remain = vault::remaining(&self.root, hash, size)?;
            if remain == 0 && vault::exists(&self.root, hash)? {
                vault::verify(&self.root, hash, size)?;
            }
            add = amount(add, remain)?;
            if !owned.contains_key(hash) {
                own = amount(own, size)?;
            }
        }
        let (cap, reserve, _) = self.settings()?;
        let (_, project) = self.limits(id)?;
        let err = vault::budget(
            vault::usage(&self.root)?,
            used,
            vault::free(&self.root)?,
            add,
            own,
            cap,
            project.min(cap),
            reserve,
        );
        if let Err(e) = err {
            newest = e
        }
        if body["count"] == 0 {
            newest = "没有可备份的文件，请先核对来源。".into()
        }
        Ok((add, own, newest))
    }
    fn plan(&mut self, lib: &mut Library, q: &V, ui: bool) -> R<V> {
        let id = text(q, "project");
        let mode = policy(q)?;
        self.plans.retain(|_, v| v.expires > now());
        // 界面、工具和两种范围的票据各自生效，预览另一种范围不应使原确认失效。
        self.plans.retain(|_,p|p.ui!=ui||p.body["project"]!=id||p.body["policy"]!=mode);
        let epoch = self.settings()?.2;
        let (body, images) = self.plan_files(lib, id, mode,None)?;
        let (added, charged, why) = self.quote(&body)?;
        let token = uid();
        let mut view = body.clone();
        let partial = body["issues"] != 0;
        view["allowed"] = json!(why.is_empty() && !partial);
        view["canSavePartial"] = json!(why.is_empty() && partial);
        view["reason"] = json!(if why.is_empty() && partial {
            "存在缺件或未核实项，不能认定完整可恢复。"
        } else {
            &why
        });
        view["added"] = json!(added);
        view["projectAdded"] = json!(charged);
        if why.is_empty() {
            let held=self.plans.values().flat_map(|p|p.images.values()).chain(images.values())
                .fold(0u64,|sum,v|sum.saturating_add(v.len() as u64));
            if self.plans.len()>=16 || held>192*M{
                return Err("待确认的备份预览较多，请先处理已有预览或等其过期。".into())
            }
            view["ticket"] = json!(token);
            self.plans.insert(
                token,
                Ticket {
                    body,
                    images,
                    expires: now() + TTL,
                    epoch,
                    ui,
                },
            );
        }
        Ok(view)
    }
    fn backup(&mut self, lib: &mut Library, q: &V, ui: bool) -> R<V> {
        let id = text(q, "project");
        let token = text(q, "ticket");
        let t = self
            .plans
            .get(token)
            .ok_or("预览已失效或程序已重启，请重新预览。")?;
        if t.ui != ui || t.body["project"] != id || t.epoch != self.settings()?.2 || t.expires <= now() {
            return Err("项目、权限或预算已变更，重新预览后再试。".into());
        }
        let t = self.plans.remove(token).unwrap();
        let mut body = t.body;
        let mode = text(&body, "policy");
        if crate::places::ACTIVE || id != "canvas" {
            let (fresh, _) = self.plan_files(lib, id, mode,Some(&t.images))?;
            if fresh != body {
                return Err("依赖或文件已变化，请重新预览。".into());
            }
        } else {
            archive::check_refs(&self.home, &t.images)?
        }
        let (added, charged, why) = self.quote(&body)?;
        if !why.is_empty() {
            return Err(why.into());
        }
        let fingerprint = sha(body.to_string().as_bytes());
        if let Some(last) = self.history(id)?.first() {
            if last["signature"] == fingerprint && last["state"] != "damaged" {
                let prior = self.manifest(text(last, "id"))?;
                self.check_files(&prior)?;
                return Ok(
                    json!({"snapshot":last["id"],"reused":true,"added":0,"count":body["count"],"issues":body["issues"]}),
                );
            }
        }
        let mut written = std::collections::BTreeSet::new();
        for f in included(&body) {
            let hash = text(f, "hash");
            if !written.insert(hash) {
                continue;
            }
            let size = total(f, "size")?;
            let left = vault::remaining(&self.root, hash, size)?;
            let (cap, reserve, _) = self.settings()?;
            vault::budget(
                vault::usage(&self.root)?,
                0,
                vault::free(&self.root)?,
                left,
                0,
                cap,
                cap,
                reserve,
            )?;
            let p = text(f, "path");
            if let Some(bytes) = t.images.get(p) {
                vault::store_bytes(&self.root, &self.marker, bytes, hash)?;
            } else {
                vault::store(
                    &self.root,
                    &self.marker,
                    &self.home.join(samples::LIB),
                    p,
                    hash,
                    size,
                )?;
            }
        }
        if crate::places::ACTIVE || id != "canvas" {
            let (after, _) = self.plan_files(lib, id, mode,Some(&t.images))?;
            if after != body {
                return Err("复制期间原件改变，未发布新版本；稳定后可重新预览并复用已校验内容。".into());
            }
        }
        self.check_files(&body)?;
        body["signature"] = json!(fingerprint);
        body["time"] = json!(now());
        body["createdMs"] = json!(crate::safety::now());
        body["added"] = json!(added);
        body["projectAdded"] = json!(charged);
        body["operation"] = json!(uid());
        let bytes = serde_json::to_vec(&body)?;
        if bytes.len() > 16 * M as usize {
            return Err("清单太大，请缩小范围。".into());
        }
        let dir = subdir(&self.root, "manifests")?;
        let hash = sha(&bytes);
        let staging = dir.join(format!("{}.pending", uid()));
        let dest = dir.join(format!("{hash}.json"));
        if vault::free(&self.root)? < amount(self.settings()?.1, bytes.len() as u64)? {
            return Err("备份盘余量不足以写入清单".into());
        }
        write_once(&staging, &bytes)?;
        vault::check(&self.root, &self.marker)?;
        if dest.try_exists()? {
            return Err("已存在同名清单，停止发布。".into());
        }
        // Windows MoveFileW 在目标存在时失败，绝不替换已有清单。
        publish(&staging, &dest)?;
        let verified = self.manifest(&hash)?;
        self.insert(&hash, &verified)?;
        Ok(
            json!({"snapshot":hash,"added":added,"count":body["count"],"issues":body["issues"],"reused":false}),
        )
    }
    fn check_files(&self, body: &V) -> R<()> {
        vault::check(&self.root, &self.marker)?;
        for f in included(body) {
            vault::verify(&self.root, text(f, "hash"), total(f, "size")?)?;
        }
        vault::check(&self.root, &self.marker)?;
        Ok(())
    }
    fn verify(&self, id: &str) -> R<V> {
        vault::check(&self.root, &self.marker)?;
        let result = self.manifest(id).and_then(|b| {
            self.check_files(&b)?;
            Ok(b)
        });
        match result {
            Err(e) => {
                if self.online() {
                    self.db.execute("UPDATE versions SET broken=1 WHERE id=?", [id])?;
                }
                Err(e)
            }
            Ok(body) => {
                self.insert(id, &body)?;
                self.db.execute(
                    "UPDATE versions SET broken=0,checked=? WHERE id=?",
                    params![now(), id],
                )?;
                Ok(body)
            }
        }
    }
    fn restore(&self, id: &str) -> R<V> {
        // 从此处开始只读备份目录，不访问任何源路径。输出必须为全新目录。
        let b = self.verify(id)?;
        let base = subdir(&self.home, EXTRACT)?;
        let logical = total(&b, "logical")?;
        let reserve = self.settings()?.1;
        let extra = total(&b, "expand")?;
        let need = amount(logical, extra)?;
        vault::budget(0, 0, vault::free(&base)?, need, 0, u64::MAX, u64::MAX, reserve)?;
        let dest = base.join(format!("恢复-{}-{}", &id[..8], uid()));
        fs::create_dir(&dest)?;
        for f in included(&b) {
            vault::check(&self.root, &self.marker)?;
            vault::export(
                &self.root,
                text(f, "hash"),
                total(f, "size")?,
                &dest,
                text(f, "path"),
            )?;
        }
        if !crate::places::ACTIVE && b["project"] == "canvas" {
            archive::restore(&dest, reserve)?;
        }else if history::contains(&b){
            history::restore(&dest,reserve)?;
        }
        let receipt = json!({"snapshot":id,"time":now(),"count":b["count"],"issues":b["issues"],"policy":b["policy"],"name":b["name"],
         "scope":"已从备份对象恢复清单内文件并回读校验，未验证真实应用重开。","files":b["files"]});
        let info = serde_json::to_vec_pretty(&receipt)?;
        if vault::free(&dest)? < amount(reserve, info.len() as u64)? {
            return Err("恢复报告写入前空间不足，保留现场。".into());
        }
        write_once(&dest.join("恢复核对.json"), &info)?;
        self.db.execute(
            "UPDATE versions SET restored=? WHERE id=?",
            params![dest.to_string_lossy(), id],
        )?;
        Ok(json!({"snapshot":id,"path":dest,"count":b["count"],"issues":b["issues"],"gitRestored":history::contains(&b)}))
    }
}
fn publish(src: &Path, dst: &Path) -> R<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    // SAFETY: 两个路径转换成的带结尾零的 UTF-16 数组在同步调用期间有效。
    if unsafe {
        windows_sys::Win32::Storage::FileSystem::MoveFileExW(wide(src).as_ptr(), wide(dst).as_ptr(), 8)
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

impl Center {
    pub fn call(&mut self, lib: &mut Library, q: &V, ui: bool) -> Res<V> {
        let r = self.request(lib, q, ui).map_err(|e| e.to_string());
        if let Err(e) = &r {
            if matches!(
                text(q, "action"),
                "backup" | "restoreBackup" | "verifyBackup" | "planBackup"
            ) {
                let project = self
                    .history("")
                    .ok()
                    .and_then(|all| all.into_iter().find(|r| r["id"] == q["snapshot"]));
                self.failure(
                    project
                        .as_ref()
                        .map(|v| text(v, "project"))
                        .unwrap_or(text(q, "project")),
                    e,
                );
            }
        }
        r
    }
    fn request(&mut self, lib: &mut Library, q: &V, ui: bool) -> R<V> {
        let action = text(q, "action");
        let project = text(q, "project");
        let id = text(q, "snapshot");
        if !ui && matches!(action, "configureBackup" | "showRecovery") {
            return Err("只能从应用窗口设置预算或打开恢复目录".into());
        }
        match action {
            "protection" => return self.index(lib, project),
            "backupDetail" | "showRecovery" => {
                let body = self
                    .history("")?
                    .into_iter()
                    .find(|v| v["id"] == id)
                    .ok_or("请选择有效备份")?;
                if action == "showRecovery" {
                    let path = Path::new(text(&body, "restored"));
                    let base = self.home.join(EXTRACT);
                    plain_dir(&base)?;
                    if path.parent() != Some(&base) {
                        return Err("没有已核实的恢复位置".into());
                    }
                    plain_dir(path)?;
                    crate::explorer(path, false)?;
                    return Ok(json!(true));
                }
                return Ok(body);
            }
            "configureBackup" => {
                if crate::places::ACTIVE || project != "canvas" {
                    lib.backup_input(project)?;
                }
                let (cap, limit, reserve) = (total(q, "total")?, total(q, "limit")?, total(q, "reserve")?);
                if !(M..=1 << 40).contains(&cap) || !(M..=cap).contains(&limit) || reserve > 1 << 40 {
                    return Err("上限需在 1 MiB 至 1 TiB 之间，项目上限不能超过总量。".into());
                }
                let tx = self.db.unchecked_transaction()?;
                self.db.execute(
                    "UPDATE settings SET total=?,reserve=?,epoch=epoch+1",
                    params![cap, reserve],
                )?;
                self.db.execute(
                    "INSERT OR REPLACE INTO policies VALUES(?,?,?)",
                    params![project, policy(q)?, limit],
                )?;
                tx.commit()?;
                self.plans.clear();
                return self.index(lib, project);
            }
            "planBackup" => return self.plan(lib, q, ui),
            "restoreBackup" | "backup" | "verifyBackup" => {}
            _ => return Err("未知保护操作".into()),
        }
        let rid = text(q, "requestId");
        if Uuid::parse_str(rid).is_err() {
            return Err("请求编号须为全新 UUID".into());
        }
        let signature = sha(format!("{ui}:{q}").as_bytes());
        if let Some((prior, result)) = self
            .db
            .query_row(
                "SELECT fingerprint,response FROM requests WHERE id=?",
                [rid],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
            )
            .optional()?
        {
            if prior != signature {
                return Err("同一请求编号不能用于不同操作。".into());
            }
            let response: V =
                serde_json::from_str(&result.ok_or("操作曾中断，请先核对版本记录与恢复目录。")?)?;
            if let Some(msg) = response["error"].as_str() {
                return Err(msg.to_owned().into());
            }
            return Ok(response);
        }
        if action == "backup"
            && self
                .plans
                .get(text(q, "ticket"))
                .is_some_and(|p| p.body["issues"] != 0)
            && q["allowPartial"] != true
        {
            return Err("有依赖未核实。需要明确 allowPartial 才能保留可用文件。".into());
        }
        self.db
            .execute("INSERT INTO requests VALUES(?,?,NULL)", params![rid, signature])?;
        let res = match action {
            "backup" => self.backup(lib, q, ui),
            "verifyBackup" => self
                .verify(id)
                .map(|b| json!({"snapshot":id,"checked":now(),"count":b["count"],"issues":b["issues"]})),
            _ => self.restore(id),
        };
        let v = match &res {
            Ok(v) => v.clone(),
            Err(e) => json!({"error":e.to_string()}),
        };
        self.db.execute(
            "UPDATE requests SET response=? WHERE id=?",
            params![v.to_string(), rid],
        )?;
        res
    }
}
