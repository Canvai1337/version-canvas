//! 单项、摘要和批量查询共享一套状态语义。确认游标只覆盖本次实际交付的一页。
use super::*;
use std::collections::BTreeMap;
pub(super) fn public(mut t: V) -> Result<V> {
    t["round"] = json!(round_number(&t));
    let archived = !strv(&t, "commit").is_empty();
    let partial = archived && !strings(&t["remaining"]).is_empty();
    t["archive"] = json!(if partial {
        "partial"
    } else if archived {
        "saved"
    } else if !t["issue"].is_null() {
        "blocked"
    } else {
        "unsaved"
    });
    t["protection"] = json!(if partial {
        "partial"
    } else if archived {
        "local"
    } else {
        "none"
    });
    if t["acceptance"].is_null() {
        t["acceptance"] = json!("pending")
    }
    for k in [
        "before",
        "after",
        "source",
        "session",
        "turns",
        "epoch",
        "fileIssues",
        "question",
    ] {
        t.as_object_mut().ok_or("任务记录损坏")?.remove(k);
    }
    Ok(t)
}

fn reminders(tasks: &[V], s: &V) -> Vec<V> {
    let dirty = strings(&s["dirty"]);
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for t in tasks {
        let state = strv(t, "state");
        let mut files = strings(&t["files"]);
        if let Some(m) = t["after"].as_object() {
            files.extend(m.keys().cloned())
        }
        let residual = strings(&t["remaining"]);
        let before = strings(&t["before"]);
        for f in files {
            if before.contains(&f)
                || !dirty.contains(&f)
                || !seen.insert(f.clone())
                || matches!(state, "run" | "ask")
            {
                continue;
            }
            let problem = &t["fileIssues"][&f];
            let (code, reason) = if strv(&s["files"], &f).starts_with("meta:") {
                ("TOO_LARGE", "仅记录元数据，请单独保护大文件。")
            } else if t["after"][&f].is_string() && t["after"][&f] != s["files"][&f] {
                ("CONTENT_CHANGED", "完成后内容已变化，请核对新版。")
            } else if !problem.is_null() && problem["code"] != "CONTENT_CHANGED" {
                (strv(problem, "code"), strv(problem, "reason"))
            } else if residual.contains(&f) {
                ("PARTIAL", "上次只保存了部分文件，请核对余稿。")
            } else if state == "stop" || state == "error" {
                ("DRAFT", "任务未完成，已保留草稿，勿自动提交。")
            } else if !strv(t, "commit").is_empty() {
                ("NEW_EDIT", "存档后还有改动，需单独核实。")
            } else {
                ("UNSAVED", "任务已结束，文件仍未存档。")
            };
            // 已存档文件上的新修改、主动留下的部分余稿不要求用户再确认。
            let needs_choice = state == "done" && code == "CONTENT_CHANGED"
                && (strv(t, "commit").is_empty() || residual.contains(&f))
                && !matches!(strv(problem,"code"),"TOO_LARGE"|"SENSITIVE"|"EXCLUDED"|"BINARY"|"ENCODING");
            out.push(json!({"task":t["id"],"path":f,"code":code,"reason":reason,"requestId":problem["requestId"],"action":problem["action"],"needsChoice":needs_choice}));
        }
    }
    for f in dirty {
        if seen.insert(f.clone()) {
            let big = strv(&s["files"], &f).starts_with("meta:");
            out.push(json!({"task":"","path":f,"code":if big{"TOO_LARGE"}else{"UNASSIGNED"},"reason":if big{"大文件只记录了元数据。"}else{"未关联到任务，请核对归属。"}}));
        }
    }
    out
}
impl Ledger {
    fn events(&self, place: Option<String>, after: i64, hi: i64) -> Result<Vec<V>> {
        let order = if place.is_some() {
            "DESC LIMIT 100"
        } else {
            "ASC LIMIT 300"
        };
        let mut st=self.db.prepare(&format!("SELECT e.id,e.at,e.kind,e.summary,e.task,e.place,i.code,i.reason,i.rid,i.action FROM events e LEFT JOIN issues i ON e.id=i.event WHERE (?1 IS NULL OR e.place=?1) AND e.id>?2 AND e.id<=?3 ORDER BY e.id {order}"))?;
        let rows=st.query_map(params![place,after,hi],|r|{
            let text=|i:usize|r.get::<_,String>(i);
            let mut e=json!({"id":r.get::<_,i64>(0)?,"time":r.get::<_,i64>(1)?,"kind":text(2)?,"summary":text(3)?,"task":text(4)?,"worktree":text(5)?});
            if let Some(code)=r.get::<_,Option<String>>(6)?{
                e["code"]=json!(code);e["reason"]=json!(text(7)?);e["requestId"]=json!(text(8)?);e["action"]=json!(text(9)?);
            }
            Ok(e)
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    fn decision_rows(&self, selection: &str, args: impl rusqlite::Params) -> Result<Vec<V>> {
        let mut st = self.db.prepare(&format!(
            "SELECT id,place,at,kind,scope,note,source,task,revision FROM decisions
             {selection}"
        ))?;
        let rows=st.query_map(args,|r|{
            let text=|i:usize|r.get::<_,String>(i);
            Ok(json!({"id":text(0)?,"worktree":text(1)?,"time":r.get::<_,i64>(2)?,"kind":text(3)?,"scope":text(4)?,"note":text(5)?,"source":text(6)?,"task":text(7)?,"revision":text(8)?}))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    fn recent_decisions(&self, p: &Path) -> Result<Vec<V>> {
        self.decision_rows("WHERE place=? ORDER BY rowid DESC LIMIT 100", [key(p)])
    }
    pub(super) fn decisions(&self, p: &Path) -> Result<Vec<V>> {
        // 保持本机接口最近 100 条的范围，旧练习版按项目汇总。
        if crate::places::ACTIVE {
            self.recent_decisions(p)
        } else {
            self.decision_rows("ORDER BY rowid DESC LIMIT 100", [])
        }
    }
    // 未答复建议不能被最近 100 条记录挤掉。同秒、时钟回拨均以实际写入顺序为准。
    fn advice(&self, p: &Path) -> Result<Vec<V>> {
        self.decision_rows("WHERE source='suggestion' AND rowid IN (
            SELECT MAX(rowid) FROM decisions WHERE place=?1 AND kind<>'note' GROUP BY scope
        ) ORDER BY rowid DESC", [key(p)])
    }
    fn ui_decisions(&self, p: &Path) -> Result<Vec<V>> {
        let mut recent = self.recent_decisions(p)?;
        let mut pending = self.advice(p)?;
        let open: BTreeSet<_> = pending.iter().map(|n| strv(n, "id")).collect();
        for row in &mut recent {
            row["pending"] = json!(open.contains(strv(row, "id")));
        }
        let seen: BTreeSet<_> = recent.iter().map(|n| strv(n, "id")).collect();
        pending.retain(|n| !seen.contains(strv(n, "id")));
        for n in &mut pending {
            n["pending"] = json!(true);
        }
        recent.extend(pending);
        Ok(recent)
    }
    pub(super) fn record_decision(&self, p: &Path, q: &V, tasks: Vec<V>, ui: bool) -> Result<V> {
        let kind = strv(q, "kind");
        let note = clean(strv(q, "note"))?;
        if !matches!(
            kind,
            "continue" | "alternative" | "hold" | "resume" | "note" | "accept" | "reject"
        ) {
            return Err("决定类型无效".into());
        }
        let scope = if strv(q, "scope").is_empty() {
            key(p)
        } else {
            clean(strv(q, "scope"))?.to_owned()
        };
        let task = strv(q, "task");
        let id = uid();
        let source = if ui { "user" } else { "suggestion" };
        let mut revision = String::new();
        let review = matches!(kind, "accept" | "reject");
        if review && (!ui || task.is_empty()) {
            return Err("验收只能由用户针对具体存档操作".into());
        }
        if !task.is_empty() {
            let mut t = tasks.into_iter().find(|t| t["id"] == task).ok_or("任务不存在")?;
            revision = strv(&t, "commit").to_owned();
            if review {
                if revision.is_empty()
                    || revision != strv(q, "revision")
                    || gitops::line(p, &["cat-file", "-t", &revision]) != "commit"
                {
                    return Err("请核对验收的存档".into());
                }
                t["acceptance"] = json!(if kind == "accept" { "accepted" } else { "rejected" });
                t["updated"] = json!(now());
                self.put(p, &t)?;
            }
        }
        self.db.execute(
            "INSERT INTO decisions VALUES(?,?,?,?,?,?,?,?,?)",
            params![id, key(p), now(), kind, scope, note, source, task, revision],
        )?;
        self.log(
            p,
            "decision",
            &format!("{} · {scope} · {note}", if ui { "用户记录" } else { "工具建议" }),
            task,
        )?;
        // 同一秒可能连续提出多个方案；只按实际事件号关联，不能按时间猜前后。
        self.db.execute(
            "INSERT INTO decision_event(event,decision) VALUES(?,?)",
            params![self.db.last_insert_rowid(), id],
        )?;
        Ok(json!({"id":id,"source":source}))
    }
    pub(super) fn record_progress(&self, p: &Path, q: &V, tasks: Vec<V>, ui: bool) -> Result<V> {
        let id = strv(q, "task");
        let mut t = tasks.into_iter().find(|t| t["id"] == id).ok_or("任务不存在")?;
        check_round(&t, q, ui)?;
        let state = strv(q, "state");
        let percent = q["progress"]
            .as_u64()
            .filter(|n| *n <= 100)
            .ok_or("进度无效")?
            .min(99);
        if !matches!(state, "run" | "ask" | "error" | "stop") || !matches!(strv(&t, "state"), "run" | "ask") {
            return Err("进度只能更新活跃任务".into());
        }
        let changed = t["state"] != state;
        update_question(&mut t, q, state)?;
        t["state"] = json!(state);
        t["progress"] = json!(percent);
        t["updated"] = json!(now());
        self.put(p, &t)?;
        if changed || state == "ask" { pending_changed(); }
        if changed {
            let reason = match state {
                "run" => "继续",
                "ask" if t["question"].is_string() => "等待答复",
                "ask" => "等待继续",
                "error" => "出错",
                _ => "已中断",
            };
            self.log(p, "progress", &format!("{} · {reason}", strv(&t, "title")), id)?;
        }
        public(t)
    }
    // 只向本机界面提供等待答复的任务和中断的写入。常规批查仍不附带任务正文。
    fn add_choices(&self, p: &Path, row: &mut V, tasks: &[V]) -> Result<()> {
        let waiting = tasks.iter()
            .filter(|t| t["state"] == "ask" && !strv(t, "question").is_empty())
            .map(|t| json!({"id":t["id"],"title":t["title"],"state":"ask","ai":t["ai"],
                "round":round_number(t),"question":t["question"]})).collect::<Vec<_>>();
        if let Some(alerts) = row["alerts"].as_array_mut() {
            let titles: BTreeMap<_, _> = tasks.iter().map(|t| (strv(t,"id"), &t["title"])).collect();
            for alert in alerts.iter_mut().filter(|a| a["needsChoice"] == true) {
                if let Some(title) = titles.get(strv(alert, "task")) {
                    alert["taskTitle"] = (*title).clone();
                }
            }
        }
        let uncertain: Vec<_> = self.reconcile_rows(p, true)?.into_iter()
            .filter(|v| v["state"] == "unknown").collect();
        row["waiting"] = json!(waiting);
        row["uncertain"] = json!(uncertain);
        Ok(())
    }
    pub(super) fn report(&self, p: &Path, s: &V, ui: bool) -> Result<V> {
        let (id, mode, paused, _) = self.settings_for(p)?;
        let tasks = self.tasks(p)?;
        let alerts = reminders(&tasks, s);
        let decisions = if ui { self.ui_decisions(p)? } else { self.decisions(p)? };
        let checked: i64 = self
            .db
            .query_row("SELECT checked FROM scans WHERE place=?", [key(p)], |r| r.get(0))?;
        let mut result = json!({"root":self.root,"project":id,"worktree":key(p),"mode":mode,"paused":paused,"checked":checked,"branch":s["branch"],"head":s["head"],"dirty":s["dirty"],"skipped":s["skipped"],"events":self.events(Some(key(p)),0,i64::MAX)?,"decisions":decisions,"alerts":alerts});
        if ui {
            self.add_choices(p, &mut result, &tasks)?;
        }
        result["tasks"] = json!(tasks.into_iter().map(public).collect::<Result<Vec<_>>>()?);
        Ok(result)
    }
    fn cached(&self, p: &Path, force: bool) -> Result<(V, i64, bool)> {
        trial::validate(&self.root, p)?;
        let place = key(p);
        if !force && !self.invalid.borrow().contains(&place) {
            let max_age = if self.watching.get() {
                300
            } else if cfg!(test) {
                0
            } else {
                5
            };
            if let Some((v, at)) = self
                .db
                .query_row("SELECT snapshot,checked FROM scans WHERE place=?", [place], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })
                .optional()?
            {
                if (0..max_age).contains(&(now() - at)) {
                    return Ok((serde_json::from_str(&v)?, at, true));
                }
            }
        }
        Ok((self.collect(p)?, now(), false))
    }
    pub(super) fn summary(&self, p: &Path, fresh: bool) -> Result<V> {
        self.summary_view(p, fresh, false)
    }
    fn summary_view(&self, p: &Path, fresh: bool, queue: bool) -> Result<V> {
        let (snap, at, cached) = self.cached(p, fresh)?;
        let (project, mode, paused, _) = self.settings_for(p)?;
        let tasks = self.tasks(p)?;
        let alerts = reminders(&tasks, &snap);
        let outstanding: i64 = self.db.query_row(
            "SELECT count(*) FROM operations WHERE place=? AND state='pending'",
            [key(p)],
            |r| r.get(0),
        )?;
        let mut result = json!({"project":project,"mode":mode,"paused":paused,"worktree":key(p),"head":snap["head"],"branch":snap["branch"],"checked":at,"cached":cached,"dirty":strings(&snap["dirty"]).len(),"skipped":snap["skipped"],"review":outstanding,"alertCount":alerts.len(),"alerts":alerts.iter().take(8).collect::<Vec<_>>()});
        if queue {
            self.add_choices(p, &mut result, &tasks)?;
        }
        let mut stats = json!({"total":tasks.len(),"active":0,"done":0,"stop":0,"error":0,"saved":0,"partial":0,"blocked":0,"unsaved":0,"accepted":0});
        for t in tasks {
            let t = public(t)?;
            let state = match strv(&t, "state") {
                "run" | "ask" => "active",
                x => x,
            };
            for k in [state, strv(&t, "archive")] {
                stats[k] = json!(stats[k].as_i64().unwrap_or(0) + 1);
            }
            if t["acceptance"] == "accepted" {
                stats["accepted"] = json!(stats["accepted"].as_i64().unwrap_or(0) + 1)
            }
        }
        result["counts"] = stats;
        Ok(result)
    }
    pub(super) fn batch(&self, q: &V, queue: bool) -> Result<V> {
        let paths = if q.get("paths").is_none() {
            trial::known(&self.root)
        } else {
            let values = q["paths"].as_array().ok_or("目录清单无效")?;
            values
                .iter()
                .map(|v| v.as_str().map(PathBuf::from).ok_or("路径无效"))
                .collect::<std::result::Result<Vec<_>, _>>()?
        };
        if paths.len() > 128 || paths.is_empty() {
            return Err("请分批核对，每批 1 到 128 个工作目录".into());
        }
        let mut rows = vec![];
        let mut seen = BTreeSet::new();
        for p in paths {
            if !seen.insert(p.clone()) {
                continue;
            }
            match self.summary_view(&p, q["fresh"] == true, queue) {
                Ok(mut s) => {
                    if queue {
                        s["decisions"] = json!(self.advice(&p)?);
                    }
                    rows.push(s);
                }
                Err(_) => rows
                    .push(json!({"index":rows.len(),"error":"目录不可用或不在试验区","code":"UNAVAILABLE"})),
            }
        }
        Ok(json!({"items":rows,"checked":now()}))
    }
    // 成果与决定都是本页增量，不能直接当成用户通知。finish 只收明确关联了
    // 既有提交的那一次；随后经画布保存的任务以 save 事件为准。
    fn highlights(&self, lo: i64, hi: i64) -> Result<(Vec<V>, Vec<V>)> {
        let mut stmt = self.db.prepare(
            "SELECT e.id,e.place,e.task,json_extract(t.record,'$.commit'),e.summary
             FROM events e JOIN tasks t ON t.id=e.task
             WHERE e.id>?1 AND e.id<=?2 AND json_extract(t.record,'$.commit')!=''
             AND (e.kind='save' OR (e.kind='finish'
               AND NOT EXISTS(SELECT 1 FROM events s WHERE s.task=e.task AND s.id>e.id
                 AND s.kind IN ('save','finish')))) ORDER BY e.id",
        )?;
        let results = stmt
            .query_map(params![lo, hi], |r| {
                Ok(json!({
                   "id":r.get::<_,i64>(0)?,"worktree":r.get::<_,String>(1)?,"task":r.get::<_,String>(2)?,
                   "commit":r.get::<_,String>(3)?,"summary":r.get::<_,String>(4)?
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut stmt = self.db.prepare(
            "SELECT e.event,d.place,d.task,d.kind,d.source,d.scope,d.note
             FROM decision_event e JOIN decisions d ON d.id=e.decision
             WHERE e.event>?1 AND e.event<=?2 ORDER BY e.event",
        )?;
        let decisions = stmt
            .query_map(params![lo, hi], |r| {
                Ok(json!({
                    "id":r.get::<_,i64>(0)?,"worktree":r.get::<_,String>(1)?,"task":r.get::<_,String>(2)?,
                    "kind":r.get::<_,String>(3)?,"source":r.get::<_,String>(4)?,
                    "scope":r.get::<_,String>(5)?,"note":r.get::<_,String>(6)?
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok((results, decisions))
    }

    // 每个消费者各有一份“上次成功确认时仍存在的风险”。同一任务同一文件
    // 连续变动不会重复打扰，恢复后在下一次确认时撤销，原事件保持可查。
    fn current_attention(&self, consumer: &str, snapshots: &[(PathBuf, V)]) -> Result<(Vec<V>, String)> {
        let confirmed: Option<String> = self
            .db
            .query_row(
                "SELECT confirmed FROM alert_page WHERE consumer=?",
                [consumer],
                |r| r.get(0),
            )
            .optional()?;
        let previous: BTreeSet<String> = serde_json::from_str(confirmed.as_deref().unwrap_or("[]"))?;
        let mut active = BTreeSet::new();
        let mut attention = Vec::new();
        let mut push = |v: V| {
            let signature = hash(
                &json!([
                    v["worktree"],
                    v["task"],
                    v["path"],
                    v["code"],
                    if v["code"] == "UNCERTAIN" {
                        v["requestId"].clone()
                    } else {
                        V::Null
                    }
                ])
                .to_string(),
            );
            let unseen = !previous.contains(&signature);
            if active.insert(signature) && unseen {
                attention.push(v);
            }
        };
        for (p, snapshot) in snapshots {
            let worktree = key(p);
            let mut undecided = BTreeSet::new();
            for item in self.reconcile_rows(p, true)? {
                if item["state"] != "unknown" {
                    continue;
                }
                let task = strv(&item, "task");
                if !task.is_empty() {
                    undecided.insert(task.to_string());
                }
                let paths = strings(&item["files"]);
                let path = paths
                    .first()
                    .map(String::as_str)
                    .unwrap_or_else(|| strv(&item, "name"));
                push(json!({"worktree":worktree,"path":path,"files":paths,"task":task,
                    "action":item["action"],"requestId":item["requestId"],"code":item["code"],"reason":item["reason"]}));
            }
            if snapshot["dirty"].as_array().is_none_or(|f| f.is_empty()) {
                continue;
            }
            let tasks = self.tasks(p)?;
            let by_id: BTreeMap<_, _> = tasks.iter().map(|t| (strv(t, "id"), t)).collect();
            for mut issue in reminders(&tasks, snapshot) {
                let task = strv(&issue, "task");
                let Some(t) = by_id.get(task) else { continue };
                if t["state"] != "done" || undecided.contains(task) {
                    continue;
                }
                let path = strv(&issue, "path");
                // 已保存的版本再次被编辑，不能当作原任务遗漏。只有未保护的完成稿
                // 被改写或部分存档留下的余稿需要人工核对。
                if !strv(t, "commit").is_empty() && !strings(&t["remaining"]).iter().any(|f| f == path) {
                    continue;
                }
                if matches!(
                    strv(&t["fileIssues"][path], "code"),
                    "TOO_LARGE" | "SENSITIVE" | "EXCLUDED" | "BINARY" | "ENCODING"
                ) {
                    continue;
                }
                if !matches!(strv(&issue, "code"), "CONTENT_CHANGED" | "PARTIAL") {
                    continue;
                }
                issue["worktree"] = json!(worktree);
                push(issue)
            }
        }
        Ok((attention, serde_json::to_string(&active)?))
    }
    pub(super) fn digest(&self, q: &V, loaded: bool) -> Result<V> {
        let consumer = hash(strv(q, "consumer"));
        let mut pending = Vec::new();
        if !loaded {
            if q["action"] == "ack" {
                return Err("[OFFLINE_PENDING] 离线线索尚未读完，保留上次确认位置。".into());
            }
            pending.push("离线线索未读完，请重试或检查本机数据目录".into());
        }
        let mut scanned = vec![];
        let mut reused = vec![];
        let paths = trial::known(&self.root);
        if crate::places::ACTIVE {
            let active = crate::places::workspaces::registered();
            let online = paths.iter().collect::<BTreeSet<_>>();
            pending.extend(active.iter().filter(|p| !online.contains(p)).map(|p| key(p)));
        } else {
            let mut stmt = self.db.prepare("SELECT place FROM scans")?;
            for place in stmt.query_map([], |r| r.get::<_, String>(0))? {
                let k = place?;
                if !paths.iter().any(|p| key(p) == k) {
                    pending.push(k)
                }
            }
        }
        if paths.is_empty() && !crate::places::ACTIVE {
            return Err("试验区不可用，未确认巡检位置".into());
        }
        let compact = q["action"] == "digest" && q["compact"] == true;
        let mut snapshots = Vec::new();
        for p in paths {
            match self.cached(&p, q["fresh"] == true) {
                Ok((mut snap, _, cached)) => {
                    if cached {
                        reused.push(key(&p))
                    } else {
                        scanned.push(key(&p))
                    }
                    if compact {
                        // 风险只需当前未存项指纹，避免在内存保留每棵树的全部文件。
                        let mut current = serde_json::Map::new();
                        for f in strings(&snap["dirty"]) {
                            if let Some(v) = snap["files"].as_object_mut().and_then(|m| m.remove(&f)) {
                                current.insert(f, v);
                            }
                        }
                        snap["files"] = V::Object(current);
                        snapshots.push((p, snap))
                    }
                }
                Err(_) => pending.push(key(&p)),
            }
        }
        let last = self
            .db
            .query_row("SELECT pos FROM cursors WHERE consumer=?", [&consumer], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
            .unwrap_or_default();
        let page: Option<(i64, i64, String)> = self
            .db
            .query_row(
                "SELECT lo,hi,receipt FROM windows WHERE consumer=?",
                [&consumer],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if q["action"] == "ack" {
            let (lo, hi, receipt) = page.ok_or("没有可确认的页")?;
            if !pending.is_empty() || lo != last || strv(q, "receipt") != receipt {
                return Err("未成功读取全部目录或回执不匹配，不能确认。".into());
            }
            let tx = self.db.unchecked_transaction()?;
            tx.execute(
                "INSERT OR REPLACE INTO cursors VALUES(?,?)",
                params![consumer, hi],
            )?;
            tx.execute(
                "UPDATE alert_page SET confirmed=offered, receipt='' WHERE consumer=? AND receipt=?",
                params![consumer, receipt],
            )?;
            tx.commit()?;
            return Ok(json!({"acknowledged":hi}));
        }
        let list = self.events(None, last, i64::MAX)?;
        let end = list.last().and_then(|v| v["id"].as_i64()).unwrap_or(last);
        let more: bool = self
            .db
            .query_row("SELECT EXISTS(SELECT 1 FROM events WHERE id>?)", [end], |r| {
                r.get(0)
            })?;
        let mut result = json!({"since":last,"through":end,"scanned":scanned,"cached":reused,"unavailable":pending,"receipt":null,"checked":now(),"more":more});
        let mut offered = None;
        if compact {
            let mut counts = BTreeMap::new();
            let mut changed = BTreeSet::new();
            for e in &list {
                *counts.entry(strv(e, "kind")).or_insert(0) += 1;
                changed.insert(strv(e, "worktree"));
            }
            result["counts"] = json!(counts);
            result["changed"] = json!(changed);
            let (results, decisions) = self.highlights(last, end)?;
            result["results"] = json!(results);
            result["decisions"] = json!(decisions);
            result["attention"] = json!([]);
            // 当前风险是截至此刻的整体观察，只有到达末页且所有树可读时才交付。
            if !more && pending.is_empty() {
                let (attention, active) = self.current_attention(&consumer, &snapshots)?;
                result["attention"] = V::Array(attention);
                offered = Some(active);
            }
        } else {
            result["events"] = json!(list)
        }
        if pending.is_empty() {
            let mut receipt = hash(&format!(
                "{}:{consumer}:{last}:{end}:{}",
                self.settings()?.0,
                offered.as_deref().unwrap_or("")
            ));
            // 同页先看摘要再展开完整记录，仍然确认已经交付的那批提醒。
            if !compact {
                if let Some((lo, hi, ref previous)) = page {
                    if lo == last && hi == end {
                        receipt = previous.clone()
                    }
                }
            }
            let tx = self.db.unchecked_transaction()?;
            tx.execute(
                "INSERT OR REPLACE INTO windows VALUES(?,?,?,?)",
                params![consumer, last, end, receipt],
            )?;
            if let Some(active) = offered {
                tx.execute(
                    "INSERT INTO alert_page(consumer,offered,receipt) VALUES(?,?,?)
                    ON CONFLICT(consumer) DO UPDATE SET offered=excluded.offered,receipt=excluded.receipt",
                    params![consumer, active, receipt],
                )?;
            }
            tx.commit()?;
            result["receipt"] = json!(receipt);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::tests::Dir;
    use std::fs;

    struct Sample {
        book: Ledger,
        p: PathBuf,
        tmp: Dir,
    }
    impl Sample {
        fn new() -> Self {
            let tmp = Dir::plain();
            let root = tmp.0.join("独立试验");
            fs::create_dir(&root).unwrap();
            let p = trial::bootstrap(&root).unwrap();
            let book = Ledger::open(root, &tmp.0.join("试用.sqlite3")).unwrap();
            let s = Self { book, p, tmp };
            s.run(json!({"action":"mode","mode":"C"}));
            s
        }
        fn reopen(&mut self) {
            self.book = Ledger::open(self.book.root.clone(), &self.tmp.0.join("试用.sqlite3")).unwrap()
        }
        fn send(&self, mut req: V) -> Res<V> {
            req["path"] = json!(self.p);
            if req["requestId"].is_null() {
                req["requestId"] = json!(uid())
            }
            self.book.call(&req, true)
        }
        fn run(&self, req: V) -> V {
            self.send(req).unwrap()
        }
        fn digest(&self, consumer: &str) -> V {
            self.run(json!({"action":"digest","compact":true,"consumer":consumer}))
        }
        fn ack(&self, c: &str, page: &V) {
            let out = self.run(json!({"action":"ack","consumer":c,"receipt":page["receipt"]}));
            assert_eq!(out["acknowledged"], page["through"]);
        }
        fn ready(&self, files: &[&str]) -> V {
            let id = self.run(json!({"action":"start","ai":"Dot","title":"测试摘要","files":files}))["task"]
                .clone();
            for file in files {
                fs::write(self.p.join(file), "原始测试稿").unwrap();
            }
            self.run(json!({"action":"finish","task":id,"state":"done"}));
            id
        }
        fn preview(&self, id: &V, name: &str) -> V {
            self.run(json!({"action":"preview","task":id,"message":"保存指定说明","files":[name]}))["ticket"]
                .clone()
        }
    }

    #[test]
    fn 成果决定和告警分离_敏感与草稿不打扰() {
        let l = Sample::new();
        let id = l.ready(&["甲.md", "乙.md", "配置.ini"]);
        // 在模拟仓中补充已知敏感风险记录，复现第五阶段一份正常成果和两份不同余稿。
        let mut t = l.book.tasks(&l.p).unwrap().pop().unwrap();
        t["fileIssues"]["配置.ini"] = json!({"code":"SENSITIVE","reason":"敏感样本"});
        l.book.put(&l.p, &t).unwrap();
        let ticket = l.preview(&id, "甲.md");
        let saved = l.run(json!({"action":"save","ticket":ticket}));
        let draft =
            l.run(json!({"action":"start","ai":"Dot","title":"已中断","files":["草稿.md"]}))["task"].clone();
        fs::write(l.p.join("草稿.md"), "未完成").unwrap();
        l.run(json!({"action":"finish","task":draft,"state":"stop"}));
        assert!(l
            .send(json!({"action":"progress","task":draft,"progress":30,"state":"run"}))
            .is_err());
        for k in ["alternative", "hold"] {
            l.run(json!({"action":"decision","task":id,"kind":k,"scope":"深色","note":"保留方案"}));
        }
        let page = l.digest("本机");
        assert_eq!(page["attention"].as_array().unwrap().len(), 1);
        let a = &page["attention"][0];
        assert_eq!(a["path"], "乙.md");
        assert_eq!(a["task"], id);
        assert_eq!(a["code"], "PARTIAL");
        assert_eq!(a["worktree"], trial::SEED);
        assert_eq!(page["results"].as_array().unwrap().len(), 1);
        assert_eq!(page["results"][0]["commit"], saved["commit"]);
        assert_eq!(page["counts"]["blocked"], 1);
        assert_eq!(page["decisions"][0]["kind"], "alternative");
        assert_eq!(page["decisions"][1]["kind"], "hold");
        assert_eq!(page["decisions"][1]["source"], "user");
        let full = l.run(json!({"action":"digest","consumer":"本机"}));
        assert_eq!(page["receipt"], full["receipt"]);
        assert!(full["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["code"] == "INVALID_PROGRESS"));
        l.ack("本机", &full);
        let empty = l.digest("本机");
        for k in ["attention", "results", "decisions"] {
            assert_eq!(empty[k], json!([]))
        }
        // 新消费方独立，历史上已有的拒绝不进入当前高优先事项。
        assert_eq!(l.digest("另一消费方")["attention"], page["attention"]);
    }

    #[test]
    fn 确认后跨重启不重复_恢复后不回放失效拒绝() {
        let mut l = Sample::new();
        let id = l.ready(&["预览.md"]);
        let ticket = l.preview(&id, "预览.md");
        fs::write(l.p.join("预览.md"), "二次修改").unwrap();
        let req = uid();
        let err = l
            .send(json!({"action":"save","ticket":ticket,"requestId":req}))
            .unwrap_err();
        assert!(err.starts_with("[CONTENT_CHANGED]"));
        let page = l.digest("巡检");
        assert_eq!(page["attention"][0]["code"], "CONTENT_CHANGED");
        assert_eq!(page["attention"][0]["requestId"], req);
        l.reopen();
        assert_eq!(l.digest("巡检")["attention"], page["attention"]);
        l.ack("巡检", &page);
        l.reopen();
        fs::write(l.p.join("预览.md"), "三次改写").unwrap();
        assert_eq!(l.digest("巡检")["attention"], json!([]));
        fs::write(l.p.join("预览.md"), "原始测试稿").unwrap();
        let recovered = l.digest("巡检");
        assert_eq!(recovered["attention"], json!([]));
        assert_eq!(l.digest("新消费者")["attention"], json!([]));
        assert_eq!(l.run(json!({"action":"status"}))["alerts"][0]["code"], "UNSAVED");
        l.ack("巡检", &recovered);
        fs::write(l.p.join("预览.md"), "新的事件").unwrap();
        assert_eq!(l.digest("巡检")["attention"].as_array().unwrap().len(), 1);
        let item = &l.run(json!({"action":"reconcile"}))["items"][0];
        assert_eq!(item["state"], "failed");
        assert_eq!(item["code"], "CONTENT_CHANGED");
    }

    #[test]
    fn 确认只推进所见页面_不提前消除后续提醒() {
        let l = Sample::new();
        let tx = l.book.db.unchecked_transaction().unwrap();
        for i in 0..301 {
            l.book.log(&l.p, "file", &format!("第{i}次测试"), "").unwrap();
        }
        tx.commit().unwrap();
        let task = l.ready(&["后页稿.md"]);
        fs::write(l.p.join("后页稿.md"), "完成后又改了").unwrap();
        let head = l.digest("分页");
        assert_eq!(head["more"], true);
        assert_eq!(head["attention"], json!([]));
        assert_eq!(head["through"], 300);
        l.ack("分页", &head);
        let tail = l.digest("分页");
        assert_eq!(tail["more"], false);
        assert_eq!(tail["attention"][0]["task"], task);
        let extra = l.ready(&["补稿.md"]);
        fs::write(l.p.join("补稿.md"), "新变化").unwrap();
        l.ack("分页", &tail);
        let next = l.digest("分页");
        assert_eq!(next["attention"].as_array().unwrap().len(), 1);
        assert_eq!(next["attention"][0]["task"], extra);
    }

    #[test]
    fn 中断任务真实存档已核对不再打扰_无证据仍报警() {
        let l = Sample::new();
        let task = l.ready(&["手稿.md"]);
        let rid = uid();
        let ticket = l.preview(&task, "手稿.md");
        l.run(json!({"action":"save","requestId":rid,"ticket":ticket}));
        l.book
            .db
            .execute(
                "UPDATE operations SET state='pending' WHERE request=?",
                [hash(&rid)],
            )
            .unwrap();
        let audit = l.run(json!({"action":"reconcile"}));
        assert_eq!(audit["items"][0]["code"], "VERIFIED");
        assert_eq!(audit["items"][0]["state"], "verified");
        assert_eq!(l.digest("巡检")["attention"], json!([]));
        l.book
            .db
            .execute(
                "UPDATE operations SET request='no-evidence' WHERE request=?",
                [hash(&rid)],
            )
            .unwrap();
        let page = l.digest("巡检");
        assert_eq!(page["attention"][0]["code"], "UNCERTAIN");
        assert_eq!(page["attention"][0]["task"], task);
        assert_eq!(page["attention"][0]["path"], "手稿.md");
        l.ack("巡检", &page);
        assert_eq!(l.digest("巡检")["attention"], json!([]));
        let audit = l.run(json!({"action":"reconcile"}));
        assert_eq!(audit["items"][0]["code"], "UNCERTAIN");
        assert_eq!(audit["items"][0]["state"], "unknown");
    }
}
