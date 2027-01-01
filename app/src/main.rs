#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod extra;
mod folder;
mod gitops;
mod one;
mod origin;
mod safety;
mod inventory;
mod managed;
mod ledger;
mod discovery;
mod library;
mod samples;
mod deps;
mod vault;
mod protection;
mod trial;
mod bridge;
mod update;
mod places;
mod config;
mod window_life;
#[cfg(feature = "lab")]
#[path = "../../.code/lab.rs"]
mod lab;

use gitops::{Change, Repo, Res};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{ipc::Response, AppHandle, State, WebviewWindow, Manager};

/// 存在程序旁边的“设置.json”里
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct Settings {
    /// 开了自动备份的项目
    auto: BTreeSet<String>,
    /// 抄到哪里；空的就是不抄
    dir: String,
    /// 每个项目上次抄好的时间
    copied: BTreeMap<String, u64>,
}

type App = Arc<Inner>;

struct Inner {
    protection: Option<Mutex<protection::Center>>,
    library: Option<Mutex<library::Library>>,
    book: Option<Mutex<ledger::Ledger>>,
    roots: Mutex<Vec<PathBuf>>,
    /// 扫描到的项目；只允许操作这里面的
    known: Mutex<Vec<PathBuf>>,
    /// 同一时间只做一个会改动项目的操作
    op: Mutex<()>,
    set: Mutex<config::Config>,
    /// 本软件上次动每个项目的时间，用来分辨是不是别人在改
    touched: Mutex<HashMap<PathBuf, u64>>,
    /// 自动备份出的问题，显示在界面上
    trouble: Mutex<HashMap<String, String>>,
    /// 叫醒后台，马上看一遍
    wake: Mutex<mpsc::Sender<()>>,
    /// 各家对话记录读过的开头
    heads: Mutex<origin::Heads>,
    one: one::One,
    /// 后台正在备份时占着
    work: Mutex<()>,
    /// 后台要用的铃；开始干活时拿走
    bell: Mutex<Option<mpsc::Receiver<()>>>,
    /// 旧版交过来的话，露面时用
    note: Mutex<Option<one::Note>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Inner {
    fn repo(&self, path: &str) -> Res<PathBuf> {
        let p = PathBuf::from(path);
        if let Some(book)=&self.book{trial::validate(&lock(book).root,&p)?;}
        if places::ACTIVE&&self.book.is_some(){return Ok(p)}
        if self.known.lock().unwrap_or_else(|e| e.into_inner()).contains(&p) { Ok(p) } else { Err("这个项目不在列表里，刷新后再试。".into()) }
    }
    fn act<T>(&self, path: &str, f: impl FnOnce(&Path) -> Res<T>) -> Res<T> {
        let p = self.repo(path)?;
        let _one = self.op.lock().unwrap_or_else(|e| e.into_inner());
        let out = f(&p);
        lock(&self.touched).insert(p, safety::now());
        self.wake();
        out
    }
    fn wake(&self) {
        let _ = lock(&self.wake).send(());
    }
    /// 改设置并写到文件里；写不进去就不改
    fn change(&self, f: impl FnOnce(&mut Settings)) -> Res<()> {
        lock(&self.set).change(&trial::executable_dir(),f)
    }
}

/// 到哪些文件夹里找项目：程序旁边的“扫描目录.txt”，一行一个
fn list_file() -> Option<PathBuf> {
    beside("扫描目录.txt")
}

fn beside(name: &str) -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(name)))
}

#[cfg(test)]
fn parse_roots(text: &str) -> Vec<PathBuf> {
    text.trim_start_matches('\u{feff}').lines().map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(PathBuf::from).filter(|p| p.is_absolute()).collect()
}

fn append_root(file: &Path, path: &Path) -> std::io::Result<()> {
    let mut text = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    if !text.is_empty() && !text.ends_with('\n') { text.push_str("\r\n"); }
    text += &format!("{}\r\n", path.display());
    let part = file.with_extension("txt.new");
    std::fs::write(&part, text)?;
    std::fs::rename(&part, file)
}

#[cfg(test)]
mod scan_tests {
    use super::*;
    #[test]
    fn 首次启动和空配置均不扫描预设路径() {
        assert!(parse_roots("").is_empty());
        assert!(parse_roots("\u{feff}# 示例\n\nrelative").is_empty());
        let t=gitops::tests::Dir::plain();
        let list=t.0.join("扫描目录.txt");
        std::fs::write(&list, "\u{feff}# 保留此注释").unwrap();
        append_root(&list,&t.0).unwrap();
        let text=std::fs::read_to_string(&list).unwrap();
        assert!(text.contains("# 保留此注释"));
        assert_eq!(parse_roots(&text),[t.0.clone()]);
        std::fs::write(&list,[0xff,0xfe]).unwrap();
        assert!(append_root(&list,&t.0).is_err());
        assert_eq!(std::fs::read(&list).unwrap(), [0xff,0xfe]);
    }
}

#[tauri::command(async)]
fn scan(app: State<'_, App>, have: HashMap<String, String>, scope: Option<Vec<PathBuf>>) -> Vec<Repo> {
    let paths = if let Some(b)=&app.book{trial::known(&lock(b).root)}else{gitops::find_repos(&lock(&app.roots).clone())};
    *app.known.lock().unwrap_or_else(|e| e.into_inner()) = paths.clone();
    let paths=if places::ACTIVE {
        paths.into_iter().filter(|p|scope.as_ref().is_some_and(|paths|paths.contains(p))).collect()
    }else{paths};
    let mut all: Vec<Repo> = vec![];
    // 每批 4 个一起读，不把电脑占满
    for batch in paths.chunks(4) {
        std::thread::scope(|s| {
            let hs: Vec<_> = batch.iter().map(|p| {
                let have = have.get(p.to_string_lossy().as_ref()).map(String::as_str);
                s.spawn(move || gitops::read_repo_if(p, have))
            }).collect();
            all.extend(hs.into_iter().filter_map(|h| h.join().ok()));
        });
    }
    all
}

#[tauri::command(async)]
fn commit_route(app: State<'_, App>,path:PathBuf)->Res<serde_json::Value>{
    if !places::ACTIVE{return Err("此入口仅用于已连接的仓库。".into())}
    let _op=lock(&app.op);
    places::workspaces::authorized(&path)?;
    let grant=places::workspaces::grant(&path)?;
    let peers=places::workspaces::known().into_iter()
        .filter(|p|places::workspaces::grant(p).is_ok_and(|g|g==grant)).collect::<Vec<_>>();
    let mut graph=gitops::route_history(&path)?;
    graph["tasks"]=serde_json::json!(lock(app.book.as_ref().ok_or("没有可用任务账本")?).route_tasks(&peers)?);
    Ok(graph)
}

#[tauri::command(async)]
fn read(app: State<'_, App>, path: String) -> Res<Repo> {
    Ok(gitops::read_repo(&app.repo(&path)?))
}

#[tauri::command(async)]
fn signature(app: State<'_, App>, path: String) -> Res<String> {
    Ok(gitops::signature(&app.repo(&path)?))
}

#[tauri::command(async)]
fn changes(app: State<'_, App>, path: String) -> Res<Vec<Change>> {
    gitops::changes(&app.repo(&path)?)
}

#[tauri::command(async)]
fn commit(app: State<'_, App>, path: String, files: Vec<gitops::Choice>, message: String, refs: String) -> Res<String> {
    app.act(&path, |p| gitops::commit_checked(p, &files, &message, &refs))
}

#[tauri::command(async)]
fn create_branch(app: State<'_, App>, path: String, name: String, from: String, refs: String) -> Res<String> {
    app.act(&path, |p| gitops::create_branch(p, &name, &from, &refs))
}

#[tauri::command(async)]
fn switch(app: State<'_, App>, path: String, name: String, refs: String) -> Res<String> {
    app.act(&path, |p| gitops::switch(p, &name, &refs))
}

#[tauri::command(async)]
fn merge(app: State<'_, App>, path: String, source: String, target: String, refs: String) -> Res<String> {
    app.act(&path, |p| gitops::merge(p, &source, &target, &refs))
}

#[tauri::command(async)]
fn restore(app: State<'_, App>, path: String, rev: String, refs: String) -> Res<String> {
    app.act(&path, |p| gitops::restore(p, &rev, &refs))
}

#[tauri::command(async)]
fn diff(app: State<'_, App>, path: String, file: String, rev: String, base: String) -> Res<Response> {
    gitops::diff(&app.repo(&path)?, &file, &rev, &base).map(Response::new)
}

#[tauri::command(async)]
fn blob(app: State<'_, App>, path: String, file: String, rev: String, before: bool) -> Res<Response> {
    gitops::blob(&app.repo(&path)?, &file, &rev, before).map(Response::new)
}

/// 弹出系统的选文件夹窗口
#[tauri::command(async)]
fn pick_folder(window: tauri::WebviewWindow, title: String) -> Option<String> {
    let d = rfd::FileDialog::new().set_title(title).set_parent(&window);
    d.pick_folder().map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command(async)]
fn folder_preview(path: String) -> Res<folder::Preview> {
    if gitops::trial(){return Err("请在发现与整理中登记已有项目".into())}
    folder::preview(&path)
}

/// 开始用 Git，并保证它出现在项目列表里
#[tauri::command(async)]
fn folder_start(app: State<'_, App>, path: String, on: Vec<String>) -> Res<String> {
    if app.book.is_some(){return Err("请在发现与整理中登记已有项目".into())}
    let _one = app.op.lock().unwrap_or_else(|e| e.into_inner());
    remember_project(&app, folder::start(&path, &on)?)
}

#[tauri::command(async)]
fn recover_backup(app: State<'_, App>, source: String, parent: String) -> Res<String> {
    if app.book.is_some(){return Err("请在发现与整理中登记已有项目".into())}
    let _one = lock(&app.op);
    remember_project(&app, safety::recover(Path::new(&source), Path::new(&parent))?)
}

fn remember_project(app: &App, p: PathBuf) -> Res<String> {
    let mut roots = app.roots.lock().unwrap_or_else(|e| e.into_inner());
    let me = p.to_string_lossy().to_lowercase();
    if !gitops::find_repos(&roots).iter().any(|r| r.to_string_lossy().to_lowercase() == me) {
        let file = list_file().ok_or("没找到扫描目录.txt")?;
        append_root(&file, &p).map_err(|e| format!("项目已就绪，但无法保存扫描目录。请确认文件使用 UTF-8 且目录可写。（{e}）"))?;
        roots.push(p.clone());
    }
    Ok(p.to_string_lossy().into_owned())
}

#[tauri::command(async)]
fn take(app: State<'_, App>, path: String, file: String, rev: String, before: bool) -> Res<String> {
    app.act(&path, |p| safety::take(p, &file, &rev, before))
}

#[tauri::command(async)]
fn flag(app: State<'_, App>, path: String, rev: String, name: String) -> Res<String> {
    app.act(&path, |p| extra::flag(p, &rev, &name))
}

#[tauri::command(async)]
fn unflag(app: State<'_, App>, path: String, name: String) -> Res<String> {
    app.act(&path, |p| extra::unflag(p, &name))
}

#[tauri::command(async)]
fn story(app: State<'_, App>, path: String, file: String) -> Res<Vec<extra::Version>> {
    extra::story(&app.repo(&path)?, &file)
}

#[tauri::command(async)]
fn files(app: State<'_, App>, path: String) -> Res<extra::Files> {
    extra::files(&app.repo(&path)?)
}

#[tauri::command(async)]
fn plan(app: State<'_, App>, path: String, source: String, target: String) -> Res<extra::Plan> {
    extra::plan(&app.repo(&path)?, &source, &target)
}

/// 刚刚有没有别人（多半是 AI）在改这个项目
#[tauri::command(async)]
fn fresh(app: State<'_, App>, path: String) -> Res<Option<(String, u64)>> {
    let p = app.repo(&path)?;
    let since = lock(&app.touched).get(&p).copied().unwrap_or(0);
    safety::fresh(&p, since)
}

fn explorer(p: &Path, select: bool) -> Res<()> {
    use std::os::windows::process::CommandExt;
    let arg = format!("{}\"{}\"", if select { "/select," } else { "" }, p.display());
    std::process::Command::new("explorer").raw_arg(arg).spawn().map(|_| ()).map_err(|e| format!("没能打开资源管理器。（{e}）"))
}

/// 在资源管理器里打开项目，或者选中里面的一个文件
#[tauri::command(async)]
fn show(app: State<'_, App>, path: String, file: String) -> Res<()> {
    let p = app.repo(&path)?;
    if file.is_empty() {
        return explorer(&p, false);
    }
    gitops::inside(&file)?;
    let f = p.join(file.replace('/', "\\"));
    if f.exists() { explorer(&f, true) } else { Err("这个文件现在不在了，可能被删掉或改了名。".into()) }
}

/// 把一版放到临时文件夹里并打开
#[tauri::command(async)]
fn peek(app: State<'_, App>, path: String, rev: String) -> Res<String> {
    let d = extra::peek(&app.repo(&path)?, &rev)?;
    explorer(&d, false)?;
    Ok(d.to_string_lossy().into_owned())
}

/// 每个项目用过哪些 AI
#[tauri::command(async)]
fn origins(app: State<'_, App>) -> HashMap<String, origin::Origin> {
    if app.book.is_some(){return HashMap::new()}
    let known = lock(&app.known).clone();
    if known.is_empty() { return HashMap::new(); }
    let talks = origin::talks(&origin::Homes::find(), &mut lock(&app.heads));
    origin::sort(&known, &talks)
}

#[derive(Serialize)]
struct Safe {
    on: bool,
    dir: String,
    /// 备份位置现在能不能用
    there: bool,
    same_disk: Option<bool>,
    copied: u64,
    trouble: Option<String>,
    size: u64,
    /// 开了自动备份的项目有几个
    total: usize,
}

#[tauri::command(async)]
fn safe(app: State<'_, App>, path: String) -> Res<Safe> {
    let p = app.repo(&path)?;
    let s = lock(&app.set).automatic(&trial::executable_dir());
    let dir = PathBuf::from(&s.dir);
    Ok(Safe {
        on: s.auto.contains(&path),
        there: !s.dir.is_empty() && dir.is_dir(),
        same_disk: if s.dir.is_empty() { None } else { safety::same_disk(&p, &dir) },
        copied: s.copied.get(&path).copied().unwrap_or(0),
        trouble: lock(&app.set).warning.clone().or_else(||lock(&app.trouble).get(&path).cloned()),
        size: safety::weight(&p),
        total: s.auto.len(),
        dir: s.dir,
    })
}

/// 哪些项目开着自动备份
#[tauri::command(async)]
fn guarded(app: State<'_, App>) -> Vec<String> {
    lock(&app.set).automatic(&trial::executable_dir()).auto.into_iter().collect()
}

#[tauri::command(async)]
fn set_auto(app: State<'_, App>, paths: Vec<String>, on: bool) -> Res<()> {
    for p in &paths {
        app.repo(p)?;
    }
    app.change(|s| for p in paths { if on { s.auto.insert(p); } else { s.auto.remove(&p); } })?;
    app.wake();
    Ok(())
}

#[tauri::command(async)]
fn set_dir(app: State<'_, App>, dir: String) -> Res<()> {
    if app.book.is_some(){return Err("请使用备份与恢复页面管理备份位置".into())}
    let d = PathBuf::from(dir.trim().trim_matches('"'));
    if !dir.is_empty() {
        if !d.is_absolute() || !d.is_dir() {
            return Err("没找到这个文件夹，看看位置有没有写错。".into());
        }
        if let Some(a) = d.ancestors().find(|a| a.join(".git").exists()) {
            return Err(format!("这个位置在「{}」这个项目里面，换一个项目外面的文件夹。", a.display()));
        }
    }
    app.change(|s| { s.dir = d.to_string_lossy().into_owned(); s.copied.clear(); })?;
    lock(&app.trouble).clear();
    app.wake();
    Ok(())
}

/// 马上留一个备份点，再抄一份
#[tauri::command(async)]
fn backup_now(app: State<'_, App>, path: String) -> Res<String> {
    let (id, new, skipped) = app.act(&path, |p| safety::snapshot_report(p, "手动备份", None))?;
    let dir = lock(&app.set).current.dir.clone();
    let copying = !dir.is_empty() && (!id.is_empty() || !safety::source_refs(&app.repo(&path)?)?.is_empty());
    if copying {
        safety::mirror(&app.repo(&path)?, Path::new(&dir))?;
        app.change(|s| { if s.dir == dir { s.copied.insert(path.clone(), safety::now()); } })?;
        lock(&app.trouble).remove(&path);
    }
    if skipped > 0 {
        let what = if new { "已留备份点" } else { "没有生成新备份点" };
        return Ok(format!("{what}，跳过 {skipped} 个文件。请查看“没被保护的”清单。"));
    }
    Ok(match (new, !copying) {
        (true, true) => "留好了一个备份点",
        (false, true) => "没有新的改动，不用再留",
        (true, false) => "留好了备份点，也抄到备份位置了",
        (false, false) => "没有新的改动，存档已经抄到备份位置",
    }.into())
}

#[tauri::command(async)]
fn bare(app: State<'_, App>, path: String) -> Res<safety::Bare> {
    safety::bare(&app.repo(&path)?)
}

/// 唤醒只提前检查异盘复制。快照的到期时间不受其他仓库操作影响。
fn next_tick(bell: &mpsc::Receiver<()>, next: &mut Instant, beat: Duration) -> Option<bool> {
    let wait = next.saturating_duration_since(Instant::now());
    if let Err(mpsc::RecvTimeoutError::Disconnected) = bell.recv_timeout(wait) { return None; }
    for _ in bell.try_iter().take(64) {}
    let t = Instant::now();
    let due = t >= *next;
    if due { *next = t + beat; }
    Some(due)
}

fn watch(app: App, bell: mpsc::Receiver<()>) {
    let beat = std::env::var("CANVAS_BEAT").ok().and_then(|v| v.parse().ok()).unwrap_or(60_000u64);
    watch_period(app, bell, Duration::from_millis(beat.clamp(50, 3_600_000)));
}

fn watch_period(app: App, bell: mpsc::Receiver<()>, beat: Duration) {
    #[derive(Default)]
    struct Seen {
        print: Option<u64>, kept: Option<u64>, since: Option<Instant>,
        refs: String, tried: Option<Instant>, dir: String,
    }
    let mut next = Instant::now() + beat;
    let mut all: HashMap<String, Seen> = HashMap::new();
    while let Some(due) = next_tick(&bell, &mut next, beat) {
        let _busy = lock(&app.work);
        let set = lock(&app.set).automatic(&trial::executable_dir());
        all.retain(|k,_| set.auto.contains(k));
        for path in &set.auto {
            let repo = PathBuf::from(path);
            let fail = |e: String| { lock(&app.trouble).insert(path.clone(), e); };
            if let Some(b)=&app.book{if let Err(e)=trial::validate(&lock(b).root,&repo){fail(e);continue}}
            if !repo.join(".git").exists() {
                fail("找不到项目，备份已暂停。".into());
                continue;
            }
            if gitops::busy(&repo) { continue; }
            let s = all.entry(path.clone()).or_default();
            if s.dir != set.dir {
                s.dir = set.dir.clone();
                s.tried = None;
                s.refs.clear();
            }
            if due {
                let p = match safety::print(&repo) {
                    Ok(v) => v,
                    Err(e) => { fail(e); continue; }
                };
                if p.is_none() {
                    s.since = None;
                    s.kept = None;
                } else if p != s.kept {
                    let age = s.since.get_or_insert_with(Instant::now).elapsed();
                    if p == s.print || age >= beat * 10 {
                        let _one = lock(&app.op);
                        match safety::snapshot(&repo, "自动备份", None) {
                            Ok(_) => { s.kept = p; s.since = None; }
                            Err(e) => { fail(e); continue; }
                        }
                    }
                }
                s.print = p;
            }
            if !set.dir.is_empty() {
                let t = match safety::source_refs(&repo) {
                    Ok(t) => t,
                    Err(e) => { fail(e); continue; }
                };
                let refs = format!("{t:?}");
                if refs != s.refs && !t.is_empty() {
                    if s.tried.is_some_and(|at| at.elapsed() < beat * 5) { continue; }
                    if let Err(e) = safety::mirror(&repo, Path::new(&set.dir)) {
                        s.tried = Some(Instant::now());
                        fail(e);
                        continue;
                    }
                    if let Err(e) = app.change(|x| if x.dir == set.dir { x.copied.insert(path.clone(), safety::now()); }) {
                        fail(e);
                        continue;
                    }
                    s.refs = refs;
                    s.tried = None;
                }
            }
            if due { lock(&app.trouble).remove(path); }
        }
    }
}

#[cfg(test)]
mod watch_tests {
    use super::*;

    #[test]
    fn 连续唤醒时仍定时生成快照() {
        let t = gitops::tests::Dir::new();
        t.w("draft.md","base");
        t.save("base");
        t.w("draft.md","draft");
        let mut settings = Settings::default();
        settings.auto.insert(t.0.to_string_lossy().into_owned());
        let (tx, rx) = mpsc::channel();
        let app = Arc::new(Inner {
            protection:None, library:None, book:None, roots: Default::default(), known: Mutex::new(vec![t.0.clone()]), op: Default::default(),
            set: Mutex::new(config::Config::for_test(settings)), touched: Default::default(), trouble: Default::default(),
            wake: Mutex::new(mpsc::channel().0), heads: Default::default(), one: one::One::start().unwrap(),
            work: Default::default(), bell: Default::default(), note: Default::default(),
        });
        let watch = std::thread::spawn(move || watch_period(app,rx,Duration::from_millis(180)));
        let until = Instant::now()+Duration::from_secs(8);
        let mut made=false;
        while Instant::now() < until {
            tx.send(()).unwrap();
            if !gitops::tips(&t.0).points.is_empty() { made = true; break; }
            std::thread::sleep(Duration::from_millis(25));
        }
        drop(tx);
        watch.join().unwrap();
        assert!(made);
    }
}

/// 界面画好第一眼后问一句：平常打开没有话；接班的在这里等旧版让位
#[tauri::command(async)]
fn arrive(app: State<'_, App>) -> Option<serde_json::Value> {
    if !app.one.heir {
        return None;
    }
    let mut note = app.one.take_seat();
    *lock(&app.set) = settings(); // 等的时候旧版可能改过
    let state = note.as_mut().map(|n| {
        *lock(&app.touched) = std::mem::take(&mut n.touched);
        n.state.take()
    });
    *lock(&app.note) = note;
    Some(state.unwrap_or_default())
}

/// 接班的摆好画面了，露面，开始干活
#[tauri::command(async)]
fn arrived(app: State<'_, App>, window: WebviewWindow) {
    app.one.appear(&window, lock(&app.note).take().as_ref());
    begin(&app, window.app_handle().clone());
}

#[tauri::command(async)]
fn newer(app: State<'_, App>) -> Res<Option<String>> {
    if app.book.is_some(){return Ok(None)}
    app.one.newer()
}

#[tauri::command(async)]
fn prepare(app: State<'_, App>) -> Res<()> {
    if app.book.is_some(){return Err("请使用软件更新页面核对新版本".into())}
    app.one.prepare()
}

#[tauri::command(async)]
fn not_now(app: State<'_, App>) {
    app.one.cancel()
}

/// 换到新版。正在存档或备份就返回 false，下次再说；成了这个程序就退出
#[tauri::command(async)]
fn hand_over(app: State<'_, App>, handle: AppHandle, window: WebviewWindow, state: serde_json::Value) -> Res<bool> {
    if app.book.is_some(){return Ok(false)}
    let (Ok(op), Ok(work)) = (app.op.try_lock(), app.work.try_lock()) else { return Ok(false) };
    let touched = lock(&app.touched).clone();
    app.one.hand_over(&window, state, touched)?;
    std::mem::forget((op, work)); // 到退出为止都不再动任何项目
    handle.exit(0);
    Ok(true)
}

/// 占到位置之后才做的事：答应再点图标的人、后台备份
fn begin(app: &App, handle: AppHandle) {
    if let Some(bell) = lock(&app.bell).take() {
        let (a, b) = (app.clone(), app.clone());
        std::thread::spawn(move || a.one.listen(&handle));
        std::thread::spawn(move || watch(b, bell));
    }
}

fn settings() -> config::Config {
    config::Config::open(&trial::executable_dir())
}

#[tauri::command(async)]
fn backup_preferences_status(app:State<'_,App>)->Option<String>{
    lock(&app.set).warning.clone()
}

#[tauri::command(async)]
fn studio(app:State<'_,App>,request:serde_json::Value)->Res<serde_json::Value>{
    library::studio::call(&app,&request,true)
}
#[tauri::command(async)]
fn preview_bytes(app:State<'_,App>,project:String,file:String,limit:Option<u64>)->Res<Response>{
    lock(app.library.as_ref().ok_or("未连接项目库")?).media_capped(&project,&file,limit).map(Response::new)
}
#[tauri::command(async)]
fn protect(app:State<'_,App>,request:serde_json::Value)->Res<serde_json::Value>{
    protection::call(&app,&request,true)
}
#[tauri::command(async)]
fn library(app:State<'_,App>,request:serde_json::Value)->Res<serde_json::Value>{
    lock(app.library.as_ref().ok_or("项目库未连接")?).call(&request,true)
}

#[tauri::command(async)]
fn activity(app:State<'_,App>,request:serde_json::Value)->Res<serde_json::Value>{
    if request["action"] == "pendingRevision" {return Ok(serde_json::json!(ledger::pending_revision()))}
    let _op=lock(&app.op);
    lock(app.book.as_ref().ok_or("本机后台未连接")?).call(&request,true)
}

fn main(){
    let arg=std::env::args().nth(1);
    if std::env::args_os().len()>2 { std::process::exit(2); }
    if let Some(arg)=arg.as_ref(){
        if arg=="--version" {println!("{}",crate::update::VERSION);return;}
        if arg=="--identity" {
            println!("{}",serde_json::json!({"version":update::VERSION,"channel":update::CHANNEL,
                "marker":trial::LOCK,"lab":cfg!(feature="lab"),"data":trial::DATA,"trust":update::public_key(),
                "identifier":env!("VC_IDENTIFIER"),"title":trial::TITLE,"generation":2,"arch":std::env::consts::ARCH}));
            return
        }
        if matches!(arg.as_str(),"--control"|"--hook-codex"|"--hook-claude"){
            std::process::exit(bridge::command(arg));
        }
        if arg=="--apply-update" {
            std::process::exit(if update::handoff::helper().is_ok(){0}else{1});
        }
        if arg=="--check-update" {
            let result=update::handoff::candidate().and_then(|ticket|run_trial(ticket.tray,Some(ticket)));
            std::process::exit(if result.is_ok(){0}else{1});
        }
        if arg!="--tray" {return;}
    }
    if let Err(e)=run_trial(arg.is_some(),None){
        rfd::MessageDialog::new().set_title(trial::TITLE).set_description(e).show();
    }
}

fn run_trial(tray_only:bool,candidate:Option<update::handoff::Ticket>)->Res<()> {
    let root=trial::init_env()?;
    let registry=places::init(&trial::executable_dir());
    // 恢复页也要等更新交接释放程序和数据。候选启动只能报告失败，不能打开修复入口。
    if candidate.is_none()&&!update::handoff::normal_start(&trial::executable_dir())?{return Ok(())}
    if let Err(reason)=registry{
        if candidate.is_some() || !places::ACTIVE {return Err(reason)}
        let Some(one)=one::One::start() else {return Ok(())};
        return places::recovery::window(one,tray_only)
    }
    let Some(one) = one::One::start() else { return Ok(()) };
    let db=trial::executable_dir().join(trial::DATA).join("项目.sqlite3");
    // 原练习仓离线仍允许核对与恢复历史。不自动重建同名项目。
    if !places::ACTIVE && (!db.exists() || root.join(trial::SEED).is_dir()){
        let fresh=!root.join(trial::SEED).exists();
        let seed=trial::bootstrap(&root)?;
        if fresh{library::studio::seed(&seed)?;}
    }
    let home=trial::executable_dir();
    if !places::ACTIVE{samples::init(&home)?;}
    let catalog=library::Library::open(&home)?;
    catalog.start_studio()?;
    let center=protection::Center::open(&home)?;
    let book=ledger::Ledger::open(root.clone(),&db)?;
    let (ring, bell) = mpsc::channel();
    let app: App = Arc::new(Inner {
        protection:Some(Mutex::new(center)),library:Some(Mutex::new(catalog)),book:Some(Mutex::new(book)),roots: Mutex::new(vec![root]), known: Mutex::new(vec![]), op: Mutex::new(()), set: Mutex::new(settings()),
        touched: Default::default(), trouble: Default::default(), wake: Mutex::new(ring), heads: Default::default(),
        one, work: Mutex::new(()), bell: Mutex::new(Some(bell)), note: Default::default(),
    });
    let ready=Arc::new(std::sync::atomic::AtomicBool::new(false));
    bridge::start(app.clone(),ready.clone())?;
    let me = app.clone();
    let updates = update::from_home();
    let windows=Arc::new(window_life::Lifetime::default());
    let application=tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("canvas-stream",|ctx,request,responder|{
            library::stream::dispatch(ctx.webview_label(),request,responder)
        })
        .manage(app)
        .manage(updates.clone())
        .manage(windows.clone())
        .setup(move |t| {
            trial::tray(t,me.clone())?;
            windows.watch(t.handle().clone());
            if let Some(ticket)=&candidate{
                if let Err(e)=update::handoff::healthy(t.handle(),ticket){
                    // 失败不能进入常规错误对话框或后台任务。
                    #[cfg(feature="lab")]
                    let _=std::fs::write(trial::executable_dir().join("回归失败原因.txt"),&e);
                    return Err(e.into())
                }
            }
            let _=lock(me.book.as_ref().unwrap()).import_offline();
            ready.store(true,std::sync::atomic::Ordering::Release);
            trial::monitor(me.clone());
            library::run(me.clone());
            updates.schedule(t.handle());
            #[cfg(feature = "lab")]
            lab::watch(t.handle(),me.clone());
            if !tray_only || me.one.heir {
                trial::window(t.handle(), !me.one.heir, trial::Page::Home)?;
            }
            if !me.one.heir {
                begin(&me, t.handle().clone());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![studio,preview_bytes,protect,library,activity,scan, read, signature, changes, commit, create_branch, switch, merge, restore, diff, blob, pick_folder, folder_preview, folder_start, recover_backup,
            take, flag, unflag, story, files, plan, fresh, show, peek, safe, guarded, set_auto, set_dir, backup_now, bare, origins,
            library::stream::open_stream,library::stream::release_stream,window_life::recall_window, window_life::park_window, commit_route, backup_preferences_status, arrive, arrived, newer, prepare, not_now, hand_over, update::software_update, places::places])
        .build(tauri::generate_context!())
        .map_err(|e|e.to_string())?;
    application.run(|h,event|{
        if let tauri::RunEvent::ExitRequested{code:None,api,..}=event{
            if h.state::<Arc<window_life::Lifetime>>().parked(){api.prevent_exit()}
        }
    });
    Ok(())
}
