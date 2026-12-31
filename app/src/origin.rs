//! 是哪个 AI 做的。
//! 存档看说明里的署名；项目看各家 AI 在本机留下的对话记录：只取文件夹位置和时间，不看聊天内容，也不往那边写任何东西。

use serde::Serialize;
use std::collections::HashMap;
use rusqlite::{Connection, OpenFlags};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const CLAUDE: &str = "claude";
pub const CODEX: &str = "codex";
pub const ANTI: &str = "antigravity";
pub const DSH: &str = "dsh";

/* ---------- 一次存档是谁做的 ---------- */

/// 看署名。没写就是空的，不猜
pub fn signed(body: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut add = |s: String| if !s.is_empty() && !out.contains(&s) { out.push(s) };
    let lines: Vec<&str> = body.trim().lines().map(str::trim).collect();
    let last = lines.iter().rposition(|l| l.is_empty()).map_or(0, |i| i + 1);
    // “AI: 名字”是约定的署名，只认最后一段里的，免得把正文当成署名
    for l in &lines[last..] {
        let Some((k, v)) = l.split_once([':', '：']) else { continue };
        if k.trim().eq_ignore_ascii_case("ai") {
            v.split(['、', ',', '，', '+', '&', '/']).for_each(|n| add(known(n).map_or_else(|| n.trim().chars().take(24).collect(), Into::into)));
        }
    }
    if !out.is_empty() {
        return out;
    }
    // 没有约定的署名，再看各家工具自己会加的那一行。模型名不算工具名，所以要邮箱也对得上
    let mut add = |s: &str| if !out.iter().any(|x| x == s) { out.push(s.into()) };
    for l in lines {
        let l = l.to_lowercase();
        if let Some(v) = l.strip_prefix("co-authored-by:") {
            if v.contains("noreply@anthropic.com") { add(CLAUDE) }
            if v.contains("noreply@openai.com") || v.contains("codex@openai.com") { add(CODEX) }
        } else if l.contains("generated with [claude code]") {
            add(CLAUDE)
        }
    }
    out
}

fn known(name: &str) -> Option<&'static str> {
    let n: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    match n.as_str() {
        "dot" | "chatgptdot" => Some("Dot"),
        "claude" | "claudecode" => Some(CLAUDE),
        "codex" | "openaicodex" | "codexcli" => Some(CODEX),
        "antigravity" | "googleantigravity" | "antigravityide" | "antigravitycli" => Some(ANTI),
        "dsh" | "deepseekharness" => Some(DSH),
        _ => None,
    }
}

/* ---------- 各家的对话记录 ---------- */

/// 一段对话：哪家、在哪个文件夹、从什么时候到什么时候（毫秒）
#[derive(Clone, Debug, PartialEq)]
pub struct Talk {
    ai: &'static str,
    at: Place,
    from: u64,
    to: u64,
}

#[derive(Clone, Debug, PartialEq)]
enum Place {
    /// 记着完整位置；后面是它存放的文件夹名（Claude 会跟着项目搬家改名）
    Path(PathBuf, String),
    /// 只有编过码的文件夹名
    Coded(String),
}

/// 四家的记录放在哪
pub struct Homes {
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub gemini: PathBuf,
    pub dsh: PathBuf,
}

impl Homes {
    pub fn find() -> Homes {
        if let Some(t) = std::env::var_os("CANVAS_AI_HOME").map(PathBuf::from) {
            return Homes { claude: t.join(".claude"), codex: t.join(".codex"), gemini: t.join(".gemini"), dsh: t.join("dsh") };
        }
        let me = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let or = |k: &str, d: PathBuf| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or(d);
        Homes {
            claude: or("CLAUDE_CONFIG_DIR", me.join(".claude")),
            codex: or("CODEX_HOME", me.join(".codex")),
            gemini: me.join(".gemini"),
            dsh: or("DSH_HOME", me.join(".dsh")),
        }
    }
}

/// 读过的文件开头不会再变，记下来，下次只看修改时间
pub type Heads = HashMap<PathBuf, Option<(PathBuf, u64)>>;

pub fn talks(h: &Homes, heads: &mut Heads) -> Vec<Talk> {
    let mut out = vec![];
    // Codex：sessions\年\月\日\*.jsonl，第一行就有位置和时间
    let mut files = vec![];
    for y in list(&h.codex.join("sessions")) {
        for m in list(&y) {
            list(&m).iter().for_each(|d| files.extend(list(d)));
        }
    }
    files.extend(list(&h.codex.join("archived_sessions")));
    for f in files {
        push(&mut out, heads, CODEX, f, String::new(), 1);
    }
    // Claude：projects\编过码的位置\*.jsonl，前几行里有
    for d in list(&h.claude.join("projects")) {
        for f in list(&d) {
            push(&mut out, heads, CLAUDE, f, name(&d), 60);
        }
    }
    // DSH：内容是压缩的，只看文件夹名和文件时间
    for d in list(&h.dsh.join("sessions")) {
        for s in list(&d) {
            for f in list(&s) {
                if let Some((a, b)) = times(&f) {
                    out.push(Talk { ai: DSH, at: Place::Coded(name(&d)), from: a.min(b), to: b });
                }
            }
        }
    }
    for k in ["antigravity", "antigravity-cli"] {
        out.extend(anti(&h.gemini.join(k)).unwrap_or_default());
    }
    out
}

fn push(out: &mut Vec<Talk>, heads: &mut Heads, ai: &'static str, f: PathBuf, dir: String, lines: usize) {
    if f.extension().is_none_or(|e| e != "jsonl") {
        return;
    }
    let Some((_, to)) = times(&f) else { return };
    let got = match heads.get(&f) {
        Some(Some(x)) => Some(x.clone()),
        _ => {
            let x = head(&f, lines);
            heads.insert(f, x.clone());
            x
        }
    };
    if let Some((cwd, from)) = got {
        out.push(Talk { ai, at: Place::Path(cwd, dir), from, to: to.max(from) });
    }
}

/// 从开头几行里取出位置和时间，别的都不留
fn head(f: &Path, lines: usize) -> Option<(PathBuf, u64)> {
    #[derive(serde::Deserialize)]
    struct In { cwd: Option<String> }
    #[derive(serde::Deserialize)]
    struct Line { cwd: Option<String>, timestamp: Option<String>, payload: Option<In> }
    let mut r = BufReader::new(std::fs::File::open(f).ok()?.take(4 << 20));
    let mut l = vec![];
    for _ in 0..lines {
        l.clear();
        if r.read_until(b'\n', &mut l).ok()? == 0 {
            return None;
        }
        if let Ok(Line { cwd, timestamp: Some(t), payload }) = serde_json::from_slice::<Line>(&l) {
            if let (Some(c), Some(t)) = (cwd.or(payload.and_then(|p| p.cwd)), millis(&t)) {
                return Some((PathBuf::from(c), t));
            }
        }
    }
    None
}

/// Antigravity：索引库里有位置和最后时间，每段对话自己的文件有建立时间
fn anti(home: &Path) -> Option<Vec<Talk>> {
    let rows = query(&home.join("conversation_summaries.db"), "select conversation_id, workspace_uris, last_modified_time from conversation_summaries")?;
    let mut out = vec![];
    for r in rows {
        let [id, uris, last] = r.as_slice() else { continue };
        let made = times(&home.join("conversations").join(format!("{id}.db"))).map(|t| t.0);
        let last = millis(last).filter(|t| *t > 0);
        let Some(to) = last.or(made) else { continue };
        for u in serde_json::from_str::<Vec<String>>(uris).unwrap_or_default() {
            if let Some(p) = from_uri(&u) {
                out.push(Talk { ai: ANTI, at: Place::Path(p, String::new()), from: made.unwrap_or(to).min(to), to });
            }
        }
    }
    Some(out)
}

fn from_uri(u: &str) -> Option<PathBuf> {
    let b = u.strip_prefix("file:///")?.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?.replace('/', "\\")))
}

fn list(d: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(d).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

fn name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// 建立时间和最后改动时间
fn times(f: &Path) -> Option<(u64, u64)> {
    let m = f.metadata().ok().filter(|m| m.is_file())?;
    let ms = |t: std::io::Result<std::time::SystemTime>| t.ok()?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as u64);
    let to = ms(m.modified())?;
    Some((ms(m.created()).unwrap_or(to), to))
}

/// 2026-12-22T10:00:00.123Z 或 2026-12-22 10:00:00+00:00 换成毫秒；太早的（没填）算没有
fn millis(s: &str) -> Option<u64> {
    let cut = s.get(..19)?;
    let zone = s[19..].trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    u64::try_from(crate::extra::when(&format!("{cut}{zone}")) - crate::extra::when("1970-01-01T00:00:00Z")).ok().map(|x| x * 1000)
}

/* ---------- 归到项目 ---------- */

#[derive(Serialize, Default, Debug)]
pub struct Origin {
    /// 哪家、最早、最近，早的在前
    ai: Vec<(&'static str, u64, u64)>,
    /// 这个项目里没有记录时：上层哪个文件夹里有过对话，都是谁。只当线索，不算数
    near: Option<(String, Vec<&'static str>)>,
}

pub fn sort(projects: &[PathBuf], talks: &[Talk]) -> HashMap<String, Origin> {
    let keys: Vec<String> = projects.iter().map(|p| key(p)).collect();
    let mut out: Vec<Origin> = projects.iter().map(|_| Origin::default()).collect();
    let mut trees: HashMap<String, Option<usize>> = HashMap::new(); // 同一个文件夹的对话很多，只找一次
    for t in talks {
        let found = match &t.at {
            Place::Path(p, dir) => {
                let k = key(p);
                *trees.entry(format!("{k}|{dir}")).or_insert_with(|| {
                    inner(&keys, &k).or_else(|| worktree(p).and_then(|m| inner(&keys, &key(&m)))).or_else(|| {
                        // 项目搬过家：原来的位置没了，但记录文件夹跟着改了名，而且只对得上一个项目
                        if dir.is_empty() || p.exists() { None } else { only(projects, |q| dashed(q) == *dir) }
                    })
                })
            }
            Place::Coded(c) => *trees.entry(format!("dsh|{c}")).or_insert_with(|| {
                let p = decode(c)?;
                inner(&keys, &key(&p)).or_else(|| worktree(&p).and_then(|m| inner(&keys, &key(&m))))
            }),
        };
        if let Some(i) = found {
            match out[i].ai.iter_mut().find(|x| x.0 == t.ai) {
                Some(x) => { x.1 = x.1.min(t.from); x.2 = x.2.max(t.to) }
                None => out[i].ai.push((t.ai, t.from, t.to)),
            }
        }
    }
    for (o, p) in out.iter_mut().zip(projects) {
        o.ai.sort_by_key(|x| x.1);
        if o.ai.is_empty() {
            // 盘符和第一层文件夹太笼统，不算线索
            o.near = p.ancestors().skip(1).filter(|a| a.components().count() > 3).find_map(|a| {
                let k = key(a);
                let mut who: Vec<_> = talks.iter().filter(|t| match &t.at { Place::Path(p, _) => key(p) == k, Place::Coded(c) => *c == coded(a) }).map(|t| t.ai).collect();
                who.sort();
                who.dedup();
                (!who.is_empty()).then(|| (name(a), who))
            });
        }
    }
    projects.iter().map(|p| p.to_string_lossy().into_owned()).zip(out).collect()
}

fn key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\").to_lowercase();
    s.trim_start_matches(r"\\?\").trim_end_matches('\\').to_string()
}

/// 这个位置在哪个项目里；项目套项目时算最里面的那个
fn inner(keys: &[String], at: &str) -> Option<usize> {
    keys.iter().enumerate().filter(|(_, k)| at.strip_prefix(k.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('\\'))).max_by_key(|(_, k)| k.len()).map(|x| x.0)
}

fn only(projects: &[PathBuf], f: impl Fn(&Path) -> bool) -> Option<usize> {
    let mut it = projects.iter().enumerate().filter(|(_, p)| f(p));
    let one = it.next()?.0;
    it.next().is_none().then_some(one)
}

/// 用 git worktree 另开的文件夹，找回它原来的项目
fn worktree(p: &Path) -> Option<PathBuf> {
    let dot = p.ancestors().map(|a| a.join(".git")).find(|g| g.exists())?;
    let t = std::fs::read_to_string(dot.is_file().then_some(&dot)?).ok()?;
    let g = PathBuf::from(t.strip_prefix("gitdir:")?.trim());
    (name(g.parent()?) == "worktrees").then(|| g.ancestors().nth(3).map(Into::into)).flatten()
}

/// Claude 给记录文件夹起名的办法：不是字母数字的都变成短横线
fn dashed(p: &Path) -> String {
    p.to_string_lossy().encode_utf16().map(|u| char::from_u32(u as u32).filter(char::is_ascii_alphanumeric).unwrap_or('-')).collect()
}

/// DSH 的办法：斜杠变短横线，中文和空格写成 ~编号
fn code(s: &str) -> String {
    s.encode_utf16().map(|u| match char::from_u32(u as u32) {
        Some(c) if c.is_ascii_alphanumeric() || "-_.".contains(c) => c.to_string(),
        _ => format!("~{u:04X}"),
    }).collect()
}

fn coded(p: &Path) -> String {
    format!("--{}--", p.to_string_lossy().replace(':', "").split(['\\', '/']).map(code).collect::<Vec<_>>().join("-"))
}

/// 名字里的短横线可能是斜杠也可能就是短横线，对着真实文件夹一层层认；认不出或不止一种就不算
fn decode(c: &str) -> Option<PathBuf> {
    fn walk(at: &Path, rest: &str, out: &mut Vec<PathBuf>) {
        for d in list(at) {
            let n = code(&name(&d));
            match rest.strip_prefix(n.as_str()) {
                Some("") if d.is_dir() => out.push(d),
                Some(r) if r.starts_with('-') && d.is_dir() => walk(&d, &r[1..], out),
                _ => {}
            }
        }
    }
    let c = c.strip_prefix("--")?.strip_suffix("--")?;
    let mut out = vec![];
    walk(Path::new(&format!("{}:\\", c.get(..1)?)), c.get(1..)?.strip_prefix('-')?, &mut out);
    if out.len() == 1 { out.pop() } else { None }
}

/// 共用同一 SQLite 实现。immutable 避免在第三方索引旁生成临时文件。
fn query(file: &Path, sql: &str) -> Option<Vec<Vec<String>>> {
    if !file.is_file() {return None}
    let esc=file.to_string_lossy().replace('\\',"/").replace('%',"%25").replace('?',"%3f").replace('#',"%23");
    let db=Connection::open_with_flags(format!("file:///{esc}?mode=ro&immutable=1"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI).ok()?;
    let mut query=db.prepare(sql).ok()?;
    let cols=query.column_count();
    let mut rows=query.query([]).ok()?;
    let mut result=vec![];
    while let Some(row)=rows.next().ok()?{
        let mut values=vec![];
        for i in 0..cols{
            use rusqlite::types::ValueRef::*;
            values.push(match row.get_ref(i).ok()?{
                Null=>String::new(), Integer(n)=>n.to_string(), Real(n)=>n.to_string(),
                Text(t)|Blob(t)=>String::from_utf8_lossy(t).into_owned()
            });
        }
        result.push(values);
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn 署名() {
        let s = |b: &str| signed(b).join("+");
        assert_eq!(s("改了两处\n\nAI: Codex"), "codex");
        assert_eq!(s("AI: Claude Code\nCo-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"), "claude");
        assert_eq!(s("改\n\nCo-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>\nAI: Antigravity"), "antigravity"); // 用 Claude 模型，但工具是另一家
        assert_eq!(s("改\r\n\r\nCo-Authored-By: Claude Opus 5.5 (1M context) <noreply@anthropic.com>\r\n"), "claude");
        assert_eq!(s("x\n\nai：DSH、codex"), "dsh+codex");
        assert_eq!(s("x\n\nAI: Cursor"), "Cursor");
        assert_eq!(s("AI: 这段讲的是人工智能\n\n正文"), "");
        assert_eq!(s("Co-Authored-By: 小明 <a@b.c>\nAI:"), "");
        assert_eq!(s(""), "");
    }

    #[test]
    fn 时间和编码() {
        assert_eq!(millis("1970-01-02T00:00:01.5Z"), Some(86_401_000));
        assert_eq!(millis("2026-12-22 04:28:36.0484952+00:00"), millis("2026-12-22T12:28:36+08:00"));
        assert_eq!((millis("0001-01-01 00:00:00+00:00"), millis("乱写")), (None, None));
        assert_eq!(from_uri("file:///d%3A/A%20B/%E8%BF%94%E5%B7%A5").unwrap(), PathBuf::from(r"d:\A B\返工"));
        assert_eq!(coded(Path::new(r"E:\桌面\DSH WORK")), "--E-~684C~9762-DSH~0020WORK--");
        assert_eq!(dashed(Path::new(r"D:\Example\NO.3\桌面")), "D--Example-NO-3---");
    }

    #[test]
    fn 项目是谁开始的() {
        let t = crate::gitops::tests::Dir::new();
        let r = &t.0;
        let mk = |p: &str| { let d = r.join(p); fs::create_dir_all(&d).unwrap(); d };
        let (a, sub, b, inn) = (mk("项 目-A"), mk("项 目-A/子 文件夹"), mk("项 目-A2"), mk("项 目-A/里面的"));
        let (up, deep) = (mk("一/二/三/上层"), mk("一/二/三/上层/套着的"));
        let wt = mk("另开的");
        fs::write(wt.join(".git"), format!("gitdir: {}/.git/worktrees/x\n", b.display())).unwrap();
        let h = Homes { claude: r.join("c"), codex: r.join("x"), gemini: r.join("g"), dsh: r.join("d") };
        let js = |p: &Path| serde_json::to_string(&p.to_string_lossy()).unwrap();
        let codex = |n: &str, cwd: &Path, d: &str| { mk("x/sessions/2026/12/01"); fs::write(r.join("x/sessions/2026/12/01").join(n), format!("{{\"timestamp\":\"{d}\",\"type\":\"session_meta\",\"payload\":{{\"cwd\":{}}}}}\n聊天", js(cwd))).unwrap() };
        let claude = |dir: &str, n: &str, cwd: &Path, d: &str| { let q = mk(&format!("c/projects/{dir}")); fs::write(q.join(n), format!("{{\"type\":\"x\"}}\n不是 json\n{{\"cwd\":{},\"timestamp\":\"{d}\"}}\n", js(cwd))).unwrap() };
        codex("1.jsonl", &sub, "2026-12-02T00:00:00Z"); // 在子文件夹里开的
        claude(&dashed(&a), "1.jsonl", &a, "2026-12-01T00:00:00Z");
        claude("z", "2.jsonl", &a, "2026-12-05T00:00:00Z");
        codex("2.jsonl", &wt, "2026-12-03T00:00:00Z"); // 在另开的文件夹里
        claude(&dashed(&b), "3.jsonl", Path::new(r"Z:\搬走前的位置"), "2026-11-01T00:00:00Z"); // 搬过家
        codex("3.jsonl", &inn, "2026-12-03T00:00:00Z");
        codex("4.jsonl", &up, "2026-12-03T00:00:00Z");
        codex("坏的.jsonl", Path::new("x"), "没时间");
        let q = mk(&format!("d/sessions/{}/s1", coded(&sub)));
        fs::write(q.join("session.v4.jsonl.zstd"), "x").unwrap();
        let mut heads = Heads::new();
        let all = talks(&h, &mut heads);
        let ps = [a.clone(), b.clone(), inn.clone(), deep.clone()];
        let o = sort(&ps, &all);
        let who = |p: &Path| o[&*p.to_string_lossy()].ai.iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(who(&a), [CLAUDE, CODEX, DSH]);
        assert_eq!(who(&b), [CLAUDE, CODEX]);
        assert_eq!(who(&inn), [CODEX]); // 算里面那个项目的，不算外面的
        assert!(who(&deep).is_empty());
        assert_eq!(o[&*deep.to_string_lossy()].near, Some(("上层".into(), vec![CODEX])));
        assert_eq!(talks(&h, &mut heads), all); // 第二遍用记下来的，结果一样
    }
}
