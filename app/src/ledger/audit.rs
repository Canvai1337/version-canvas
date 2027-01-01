//! 将可预期的拒绝、确认写入和结果不明的操作分开；不把原始输入或文件内容写进错误日志。
use super::*;
use crate::ledger::views::public;

pub(super) fn request_id(q: &V) -> String {
    let id = strv(q, "requestId");
    if id.is_empty() {
        return String::new();
    }
    if Uuid::parse_str(id).is_ok()
        || (id.len() <= 32
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            && clean(id).is_ok())
    {
        id.to_owned()
    } else {
        format!("#{}", &hash(id)[..16])
    }
}
fn classify(message: &str) -> (&'static str, &'static str) {
    const RULES: &[(&str, &str, &str)] = &[
        ("票据超时", "TICKET_EXPIRED", "预览超过十分钟，请重新预览。"),
        (
            "清单不完整",
            "SCAN_INCOMPLETE",
            "扫描未完成，保留上次基准，等待重新核对。",
        ),
        ("无法确认", "UNCONFIRMED", "状态尚不能确认，请先核对原请求。"),
        ("没有可确认的页", "PAGE_MISSING", "请先使用同一消费者读取增量。"),
        (
            "回执不匹配",
            "PAGE_STALE",
            "目录不可用或回执不匹配，不推进确认位置。",
        ),
        ("批核对", "BATCH_SIZE", "每次批量查询应指定 1 到 128 个工作目录。"),
        (
            "类型无效",
            "INVALID_DECISION",
            "不支持此决定类型，请检查接口说明。",
        ),
        ("文件范围格式", "INVALID_SCOPE", "请提供相对文件名列表。"),
        (
            "简短说明",
            "UNSAFE_INPUT",
            "请使用简短的单行说明，不要带凭证或私人路径。",
        ),
        ("任务轮次不匹配", "STALE_TURN", "任务轮次或来源已变化。请重新读取当前任务，再核对进度和完成状态。"),
        ("会话", "SESSION", "当前轮次无法确定，请先核对任务来源。"),
        ("同名工作树", "EXISTS", "工作树已经存在，不能复用。"),
        ("未知模式", "MODE_INVALID", "请选择 B 或 C。"),
        ("无法读取改动", "SCAN_INCOMPLETE", "未能读取改动，稍后再试。"),
        (
            "没有匹配的活跃",
            "NO_ACTIVE_TASK",
            "没有匹配的活跃任务，请检查当前会话和轮次。",
        ),
        ("支线有变化", "STALE", "支线已变化，请重新核对。"),
        ("部分文件没有改动", "NO_FILES", "所选文件未改动或被忽略。"),
        ("未知任务状态", "TASK_STATE", "无法识别该任务状态。"),
        (
            "同一请求编号",
            "REQUEST_CONFLICT",
            "请求编号已经用于不同操作。请核对原回执。",
        ),
        ("本机设置", "UI_ONLY", "只有应用窗口能改变权限或确认验收。"),
        ("任务写入已暂停", "PAUSED", "任务写入已暂停，保留现场。"),
        ("尚未启用", "READ_ONLY", "当前仅提供建议，未启用统一执行。"),
        ("20 MiB", "TOO_LARGE", "单个文件超过 20 MiB，请独立保护。"),
        ("200 MiB", "BATCH_TOO_LARGE", "单批超过 200 MiB，请缩小范围。"),
        (
            "排除敏感名称",
            "EXCLUDED",
            "缓存、日志、敏感名称或异常路径不参与存档。",
        ),
        (
            "敏感",
            "SENSITIVE",
            "检测到疑似敏感内容，已阻止保存。请在原位置核查。",
        ),
        ("凭据", "SENSITIVE", "请勿在请求中包含凭据或私人信息。"),
        (
            "占用相同",
            "OCCUPIED",
            "文件被其他任务占用或范围未知，请另开工作树。",
        ),
        ("另有任务", "OCCUPIED", "其他任务正在处理所选文件。"),
        (
            "仍有进行",
            "ACTIVE_TASKS",
            "先处理进行中或待确认的任务，再切换模式。",
        ),
        (
            "完成后又",
            "CONTENT_CHANGED",
            "文件不属于该任务或结束后已变化，先核对当前版本。",
        ),
        (
            "预览已过期",
            "TICKET_INVALID",
            "预览的权限或来源已改变，请重新预览。",
        ),
        (
            "有效预览",
            "TICKET_INVALID",
            "未找到此目录的有效票据，请重新预览。",
        ),
        ("起点", "BASE_CHANGED", "支线或起点与登记时不同，请核对已有存档。"),
        (
            "发生变化",
            "STALE",
            "预览与现场不一致，停止写入，请重新查看差异。",
        ),
        ("已变化", "STALE", "文件或支线已变化，请重新核对。"),
        ("无法读取", "UNAVAILABLE", "文件暂不可读，保留上次结果。"),
        ("二进制", "BINARY", "二进制文件暂不支持任务存档。"),
        ("UTF-8", "ENCODING", "此操作仅支持 UTF-8 文本。"),
        ("目录名", "NAME_INVALID", "目录名无效或过长。"),
        ("目标已存在", "EXISTS", "工作树目录已存在或不可访问，不会复用。"),
        ("已结束", "FINISHED", "任务已结束，不自动重新激活。"),
        ("已经存档", "NOT_READY", "任务未完成或已有存档，请查看任务详情。"),
        (
            "可归属",
            "NO_FILES",
            "没有可归属的改动，开工前已有的草稿不自动纳入。",
        ),
        (
            "未确认归属",
            "OWNERSHIP",
            "现有存档含未确认归属的改动，需手动核实。",
        ),
        ("没有这个任务", "UNKNOWN_TASK", "当前工作树找不到该任务。"),
        ("任务不存在", "UNKNOWN_TASK", "找不到任务，请核实工作树。"),
        ("未连接", "OFFLINE", "本机后台未连接。"),
        ("隔离试验", "OUTSIDE_TRIAL", "试验范围或仓库配置不符合隔离条件。"),
        ("不在隔离", "OUTSIDE_TRIAL", "拒绝试验区以外的路径。"),
        (
            "统一模式下",
            "SCOPE_REQUIRED",
            "登记时必须声明范围并保持统一执行权限。",
        ),
        ("中断", "UNCERTAIN", "上次写入结果不明，先核对，不重复写入。"),
        ("验收", "REVIEW_REQUIRED", "仅在界面上对已存档任务登记验收。"),
        (
            "进度",
            "INVALID_PROGRESS",
            "进度只能用于当前活跃任务，范围 0 到 100。",
        ),
        ("确认", "CONFIRM", "操作需要再次核对，未自动更改已确认状态。"),
    ];
    for (needle, code, reason) in RULES {
        if message.contains(needle) {
            return (code, reason);
        }
    }
    ("INVALID_REQUEST", "操作未完成，请核对本机接口参数和工作树状态。")
}

impl Ledger {
    pub fn failure(&self, q: &V, err: &str) -> V {
        let (code, why) = err
            .strip_prefix('[')
            .and_then(|s| s.split_once("] "))
            .unwrap_or(("ERROR", err));
        let p = Path::new(strv(q, "path"));
        let task = if trial::validate(&self.root, p).is_ok() {
            self.context(p, q).ok().map(|v| v.0)
        } else {
            None
        };
        let action = strv(q, "action");
        json!({"ok":false,"error":err,"code":code,"reason":why,"requestId":request_id(q),"task":task,"action":if action.len()<24&&action.bytes().all(|b|b.is_ascii_lowercase()){action}else{"unknown"}})
    }
    fn context(&self, p: &Path, q: &V) -> Result<(String, V)> {
        let mut task = strv(q, "task").to_owned();
        let mut proof = V::Null;
        match strv(q, "action") {
            "save" => {
                task.clear();
                let t: Option<String> = self
                    .db
                    .query_row(
                        "SELECT body FROM tickets WHERE id=? AND place=?",
                        params![strv(q, "ticket"), key(p)],
                        |r| r.get(0),
                    )
                    .optional()?;
                if let Some(t) = t {
                    let v: V = serde_json::from_str(&t)?;
                    task = strv(&v, "task").to_owned();
                    proof = json!({"head":v["plan"]["head"],"branch":v["plan"]["branch"],"files":v["files"],"expected":v["plan"]["files"]});
                }
            }
            "fork" => {
                let name = strv(q, "name");
                let from = strv(q, "from");
                if clean(name).is_ok()
                    && managed::safe_name(name).is_ok()
                    && !name.contains('/')
                    && !self.root.join(name).exists()
                    && matches!(from.len(), 40 | 64)
                    && from.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    proof = json!({"name":name,"from":from});
                }
            }
            "start" => {
                if let Ok(files) = scope(q) {
                    if let Some(t) = self.tasks(p)?.iter().find(|t| {
                        matches!(strv(t, "state"), "run" | "ask") && overlap(&files, &strings(&t["files"]))
                    }) {
                        task = strv(t, "id").to_owned();
                    }
                }
            }
            _ => {}
        }
        if Uuid::parse_str(&task).is_err() {
            task.clear()
        }
        Ok((task, proof))
    }
    fn reject(&self, p: &Path, q: &V, task: &str, code: &str, why: &str) -> Result<()> {
        let action = strv(q, "action");
        let rid = request_id(q);
        self.log(p, "blocked", why, task)?;
        let id = self.db.last_insert_rowid();
        self.db.execute(
            "INSERT INTO issues VALUES(?,?,?,?,?)",
            params![id, code, why, rid, action],
        )?;
        if matches!(action, "save" | "preview") && !task.is_empty() {
            if let Some(mut t) = self
                .tasks(p)?
                .into_iter()
                .find(|t| t["id"] == task && strv(t, "commit").is_empty() && t["state"] == "done")
            {
                t["issue"] = json!({"code":code,"reason":why,"requestId":rid,"action":action});
                // 一个任务里可能同时有大文件和敏感文件。只将确定的单文件拒绝归因给该路径。
                let mut files = if action == "preview" {
                    strings(&q["files"])
                } else {
                    strings(&self.context(p, q)?.1["files"])
                };
                if files.is_empty() {
                    if let Some(after) = t["after"].as_object() {
                        files.extend(after.keys().cloned())
                    }
                }
                if let [f] = files.as_slice() {
                    if t["after"][f].is_string() {
                        t["fileIssues"][f] = t["issue"].clone();
                    }
                }
                t["updated"] = json!(now());
                self.put(p, &t)?;
            }
        }
        Ok(())
    }
    pub fn call(&self, q: &V, ui: bool) -> Res<V> {
        self.process(q, ui).map_err(|e| {
            let msg = e.to_string();
            if msg.starts_with('[') {
                return msg;
            }
            let (code, reason) = classify(&msg);
            format!("[{code}] {reason}")
        })
    }
    fn process(&self, q: &V, ui: bool) -> Result<V> {
        let a = strv(q, "action");
        let loaded = self.import_offline().unwrap_or(false);
        if !loaded && q["hook"] == true && offline::queued(q) {
            return Err("[OFFLINE_PENDING] 这个回调已在离线队列中，请等待后台重试。".into());
        }
        match a {
            "projects" => {
                let (id, mode, paused, _) = self.settings()?;
                let paths = trial::known(&self.root);
                let unavailable = if ui && crate::places::ACTIVE {
                    crate::places::workspaces::registered().len().saturating_sub(paths.len())
                } else {
                    0
                };
                return Ok(
                    json!({"project":id,"root":self.root,"paths":paths,"unavailable":unavailable,"mode":mode,"paused":paused,"version":crate::update::VERSION}),
                );
            }
            "digest" | "ack" => return self.digest(q, loaded),
            "batch" => return self.batch(q, ui && q["queue"] == true),
            _ => {}
        }
        let p = Path::new(strv(q, "path"));
        trial::validate(&self.root, p)?;
        match a {
            "summary" => return self.summary(p, q["fresh"] == true),
            "task" => {
                let t = self
                    .tasks(p)?
                    .into_iter()
                    .find(|t| t["id"] == q["task"])
                    .ok_or("任务不存在")?;
                return public(t);
            }
            "status" | "refresh" => {
                let s = self.collect(p)?;
                return self.report(p, &s, ui);
            }
            "reconcile" => return self.reconcile(p),
            "decisions" => return Ok(json!({"decisions":self.decisions(p)?})),
            "start" | "finish" | "preview" | "save" | "fork" | "mode" | "pause" | "decision" | "progress" => {
            }
            _ => return Err("未知操作".into()),
        }
        let id = hash(clean(strv(q, "requestId"))?);
        let digest = hash(&format!("{ui}:{q}"));
        let (task, proof) = self.context(p, q)?;
        if let Some((prior, reply)) = self
            .db
            .query_row(
                "SELECT digest,response FROM receipts WHERE request=?",
                [&id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
            )
            .optional()?
        {
            if prior != digest {
                let (code, reason) = classify("同一请求编号");
                self.reject(p, q, &task, code, reason)?;
                return Err(format!("[{code}] {reason}").into());
            }
            if let Some(s) = reply {
                let v: V = serde_json::from_str(&s)?;
                if let Some(err) = v["rejection"].as_str() {
                    return Err(err.to_owned().into());
                }
                return Ok(v);
            }
            return Err("写入中断".into());
        }
        let snap = if matches!(a, "decision" | "progress" | "pause" | "mode") {
            V::Null
        } else {
            match self.collect(p) {
                Ok(s) => s,
                Err(_) => {
                    let (code, why) = classify("清单不完整");
                    self.reject(p, q, &task, code, why)?;
                    return Err(format!("[{code}] {why}").into());
                }
            }
        };
        let external = matches!(a, "save" | "fork");
        if external {
            let tx = self.db.unchecked_transaction()?;
            self.db
                .execute("INSERT INTO receipts VALUES(?,?,NULL)", params![id, digest])?;
            self.db.execute(
                "INSERT INTO operations VALUES(?,?,?,?,?,?,'pending','','')",
                params![id, key(p), request_id(q), a, task, proof.to_string()],
            )?;
            tx.commit()?;
        }
        let tx = self.db.unchecked_transaction()?;
        let v = match self.apply(p, q, &snap, ui) {
            Ok(v) => v,
            Err(e) => {
                tx.rollback()?;
                let tx = self.db.unchecked_transaction()?;
                let msg = e.to_string();
                let (code, reason) = if external
                    && (msg.contains("已生成")
                        || msg.contains("已存档，")
                        || msg.contains("新支线已建立")
                        || e.is::<rusqlite::Error>())
                {
                    classify("写入中断")
                } else {
                    classify(&msg)
                };
                let err = format!("[{code}] {reason}");
                self.reject(p, q, &task, code, reason)?;
                if code != "UNCERTAIN" {
                    self.db.execute(
                        "INSERT OR REPLACE INTO receipts VALUES(?,?,?)",
                        params![id, digest, json!({"rejection":err}).to_string()],
                    )?;
                    self.db.execute(
                        "UPDATE operations SET state='failed',reason=? WHERE request=?",
                        params![reason, id],
                    )?;
                }
                tx.commit()?;
                if code == "UNCERTAIN" { pending_changed(); }
                return Err(err.into());
            }
        };
        if external {
            self.db.execute(
                "UPDATE operations SET state='complete',revision=? WHERE request=?",
                params![strv(&v, "commit"), id],
            )?;
            self.mark_dirty(p);
        }
        self.db.execute(
            "INSERT OR REPLACE INTO receipts VALUES(?,?,?)",
            params![id, digest, v.to_string()],
        )?;
        tx.commit().map_err(|e| {
            if external {
                "写入中断".to_owned()
            } else {
                e.to_string()
            }
        })?;
        if matches!(a, "finish" | "start" | "save" | "fork") { pending_changed(); }
        Ok(v)
    }

    // 只读核实外部结果。数据库中断发生在 CAS 后面时，以唯一请求标记、直接父节点及真实文件集为证。
    fn reconcile(&self, p: &Path) -> Result<V> {
        Ok(json!({"items":self.reconcile_rows(p,false)?}))
    }

    pub(super) fn reconcile_rows(&self, p: &Path, pending_only: bool) -> Result<Vec<V>> {
        // 回执按 request 主键精确关联，不从已脱敏的中文说明反推错误码。
        let clause = if pending_only {
            "o.state='pending' ORDER BY o.rowid DESC"
        } else {
            "o.state!='complete' ORDER BY o.state DESC,o.rowid DESC LIMIT 50"
        };
        let mut stmt = self.db.prepare(&format!(
            "SELECT o.request,o.rid,o.action,o.task,o.plan,o.state,o.reason,
            json_extract(r.response,'$.rejection') FROM operations o
            LEFT JOIN receipts r ON r.request=o.request WHERE o.place=? AND {clause}"
        ))?;
        let rows = stmt.query_map([key(p)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })?;
        let mut items = vec![];
        for row in rows {
            let (id, rid, action, task, s, state, mut reason, rejection) = row?;
            let proof: V = serde_json::from_str(&s)?;
            let mut rev = String::new();
            let mut outcome = "failed";
            if state == "pending" {
                outcome = "unknown";
                reason = "没有足够证据确认，保留现场，禁止盲目重试。".into();
                if action == "save" && proof["branch"].is_string() {
                    let branch = format!("refs/heads/{}", strv(&proof, "branch"));
                    let needle = format!("Canvas-Request: {id}");
                    let found = gitops::line(
                        p,
                        &[
                            "log",
                            "--format=%H",
                            "--fixed-strings",
                            "--grep",
                            &needle,
                            &branch,
                        ],
                    );
                    if found.lines().count() == 1
                        && gitops::line(p, &["show", "-s", "--format=%P", &found]) == strv(&proof, "head")
                    {
                        let names = gitops::split0(
                            &gitops::must(
                                p,
                                &[
                                    "diff",
                                    "--name-only",
                                    "--no-renames",
                                    "-z",
                                    strv(&proof, "head"),
                                    &found,
                                ],
                                None,
                            )?
                            .out,
                        );
                        let fingerprint_ok = proof["expected"].as_array().is_some_and(|a| {
                            a.len() == names.len()
                                && a.iter().all(|item| {
                                    let f = strv(item, "path");
                                    let oid = strv(item, "stamp").rsplit('|').next().unwrap_or_default();
                                    !oid.is_empty()
                                        && names.iter().any(|n| n == f)
                                        && gitops::line(p, &["rev-parse", &format!("{found}:{f}")]) == oid
                                })
                        });
                        if fingerprint_ok
                            && names.into_iter().collect::<BTreeSet<_>>()
                                == strings(&proof["files"]).into_iter().collect()
                        {
                            outcome = "verified";
                            rev = found;
                            reason = "已找到匹配存档，先人工核对账本与暂存区，不要重复提交。".into();
                        }
                    }
                } else if action == "fork" && !proof.is_null() {
                    let tree = self.root.join(strv(&proof, "name"));
                    if trial::validate(&self.root, &tree).is_ok()
                        && gitops::line(&tree, &["rev-parse", "HEAD"]) == strv(&proof, "from")
                        && gitops::line(&tree, &["branch", "--show-current"]) == strv(&proof, "name")
                    {
                        outcome = "verified";
                        rev = strv(&proof, "from").into();
                        reason = "同名工作树和起点已核实，勿重复创建。".into()
                    }
                }
            }
            let code = match outcome {
                "verified" => "VERIFIED",
                "unknown" => "UNCERTAIN",
                _ => rejection
                    .as_deref()
                    .and_then(|v| v.strip_prefix('['))
                    .and_then(|v| v.split_once("] "))
                    .map(|(k, _)| k)
                    .unwrap_or("FAILED"),
            };
            let mut item = json!({"state":outcome,"requestId":rid,"action":action,"task":task,"reason":reason,"commit":rev,"code":code});
            if pending_only {
                item["files"] = proof["files"].clone();
                item["name"] = proof["name"].clone();
            }
            items.push(item);
        }
        Ok(items)
    }
}
