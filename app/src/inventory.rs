//! 工作树内容以 Git 和磁盘为准。Windows 通知只携带失效范围，不记录原始文件名。
use crate::{folder::BIG_ONE, gitops, managed};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::{
    fs::{MetadataExt, OpenOptionsExt},
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    Storage::FileSystem::{
        ReadDirectoryChangesW, FILE_ACTION_MODIFIED, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
        FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
        FILE_NOTIFY_CHANGE_SIZE,
    },
    System::{
        Threading::{CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, INFINITE},
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
    },
};

const INCOMPLETE: &str = "文件清单不完整，可能正在变化、占用或不可读。保留上次结果，稍后重试。";

fn read_git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let raw = gitops::run(repo, args, None)?;
    // Git 在读不到某个目录时也可能以成功退出。不能把这种结果当成空清单。
    if raw.code != 0 || !raw.err.trim().is_empty() {
        return Err(INCOMPLETE.into());
    }
    String::from_utf8(raw.out).map_err(|_| INCOMPLETE.to_string())
}

fn restricted(m: &fs::Metadata) -> bool {
    m.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE) != 0
}

// 逐级检查，不能只看最后一段。缓存已检查的目录，避免大目录反复查同一条路径。
fn local_parent(repo: &Path, path: &str, seen: &mut BTreeMap<PathBuf, bool>) -> Result<bool, String> {
    let mut dir = repo.to_owned();
    let Some((parent, _)) = path.rsplit_once('/') else {
        return Ok(true);
    };
    for part in parent.split('/') {
        dir.push(part);
        if let Some(&ok) = seen.get(&dir) {
            if !ok {
                return Ok(false);
            }
            continue;
        }
        let ok = match dir.symlink_metadata() {
            Ok(m) => {
                m.is_dir()
                    && !restricted(&m)
                    && match dir.join(".git").symlink_metadata() {
                        Ok(_) => false,
                        Err(e) if e.kind() == io::ErrorKind::NotFound => true,
                        Err(_) => return Err(INCOMPLETE.into()),
                    }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
            Err(_) => return Err(INCOMPLETE.into()),
        };
        seen.insert(dir.clone(), ok);
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}

// 默认试用版不批量读取大文件。meta 标志明确区分仅核过大小和时间的记录。
fn fingerprint(file: &Path, before: &fs::Metadata, skipped: &mut usize) -> io::Result<String> {
    if before.len() > BIG_ONE {
        *skipped += 1;
        return Ok(format!("meta:{}:{}", before.len(), before.last_write_time()));
    }
    let mut source = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(file)?;
    let opened = source.metadata()?;
    if restricted(&opened) || !opened.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut sum = Sha256::new();
    let mut reader = (&mut source).take(BIG_ONE + 1);
    let mut buf = [0u8; 32768];
    let mut bytes = 0;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sum.update(&buf[..n]);
        bytes += n as u64;
    }
    let after = file.symlink_metadata()?;
    if bytes > BIG_ONE
        || [opened, after].iter().any(|m| {
            restricted(m)
                || bytes != m.len()
                || before.len() != m.len()
                || before.last_write_time() != m.last_write_time()
                || before.creation_time() != m.creation_time()
        })
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    use std::fmt::Write;
    let mut stamp = String::with_capacity(71);
    stamp.push_str("sha256:");
    for b in sum.finalize() {
        write!(stamp, "{b:02x}").unwrap();
    }
    Ok(stamp)
}

/// HEAD、支线和变化路径来自同一份 porcelain v2 状态。-uall 能看见已有未跟踪目录内的新文件。
pub fn inspect(repo: &Path) -> Result<Value, String> {
    let root = repo.symlink_metadata().map_err(|_| INCOMPLETE)?;
    let dot = repo.join(".git").symlink_metadata().map_err(|_| INCOMPLETE)?;
    if !root.is_dir() || restricted(&root) || restricted(&dot) {
        return Err(INCOMPLETE.into());
    }
    let status = read_git(
        repo,
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--no-ahead-behind",
            "--no-renames",
            "--untracked-files=all",
            "--ignore-submodules=all",
        ],
    )?;
    let mut head = None;
    let mut branch = None;
    let mut changes = BTreeMap::new();
    for item in status.split_terminator('\0') {
        if let Some(id) = item.strip_prefix("# branch.oid ") {
            head = Some(if id == "(initial)" { "" } else { id });
        } else if let Some(name) = item.strip_prefix("# branch.head ") {
            branch = Some(if name == "(detached)" { "" } else { name });
        } else if let Some(file) = item.strip_prefix("? ") {
            changes.insert(file, false);
        } else if item.starts_with("1 ") || item.starts_with("u ") {
            let count = if item.starts_with("1 ") { 9 } else { 11 };
            let file = item.splitn(count, ' ').nth(count - 1).ok_or(INCOMPLETE)?;
            changes
                .entry(file)
                .or_insert(item.as_bytes()[2..4].contains(&b'D'));
        } else if !item.starts_with("# ") {
            return Err(INCOMPLETE.into());
        }
    }
    let mut paths = BTreeMap::new();
    let index = read_git(repo, &["ls-files", "--stage", "-z"])?;
    for entry in index.split_terminator('\0') {
        let (meta, file) = entry.split_once('\t').ok_or(INCOMPLETE)?;
        let mut fields = meta.split(' ');
        let mode = fields.next().ok_or(INCOMPLETE)?;
        let hash = fields.next().ok_or(INCOMPLETE)?;
        paths.insert(file, (mode, hash));
    }
    for &file in changes.keys() {
        paths.entry(file).or_insert(("", ""));
    }

    let mut files = BTreeMap::new();
    let mut dirty = BTreeSet::new();
    let mut skipped = 0;
    let mut seen = BTreeMap::new();
    for (file, (mode, hash)) in paths {
        if !matches!(mode, "" | "100644" | "100755")
            || managed::safe_name(file).is_err()
            || !local_parent(repo, file, &mut seen)?
        {
            skipped += 1;
            continue;
        }
        let path = repo.join(file);
        let info = match path.symlink_metadata() {
            Ok(m) if restricted(&m) || !m.is_file() => {
                skipped += 1;
                continue;
            }
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound && changes.get(file) == Some(&true) => {
                dirty.insert(file);
                continue;
            }
            Err(_) => return Err(INCOMPLETE.into()),
        };
        let stamp = if changes.contains_key(file) {
            dirty.insert(file);
            fingerprint(&path, &info, &mut skipped).map_err(|_| INCOMPLETE)?
        } else {
            // 无改动的老文件复用索引内容 ID，避免每次唤醒都重读素材。
            format!("git:{hash}")
        };
        files.insert(file, stamp);
    }
    Ok(json!({
        "head": head.ok_or(INCOMPLETE)?,
        "branch": branch.ok_or(INCOMPLETE)?,
        "files": files, "dirty": dirty, "skipped": skipped
    }))
}

// 仅记录目录、Git 工作树编号或分支，不把 64 KiB 的通知或文件列表逐条传给后台。
#[derive(Default, Debug)]
struct Changes {
    roots: BTreeSet<String>,
    admins: BTreeSet<String>,
    branches: BTreeSet<String>,
    discover: bool,
    all: bool,
}

impl Changes {
    fn empty(&self) -> bool {
        !self.all
            && !self.discover
            && self.roots.is_empty()
            && self.admins.is_empty()
            && self.branches.is_empty()
    }
    fn record(&mut self, name: &str, action: u32) {
        if self.all {
            return;
        }
        let path = name.replace('\\', "/").to_lowercase();
        // Windows 还会为父目录发修改通知，例如写一条分支会附带 refs/heads 的时间变化。
        // 只在增删或改名时重查这些目录，否则任一提交都会误触全盘核对。
        let modified = action == FILE_ACTION_MODIFIED;
        let Some((tree, file)) = path.split_once('/') else {
            if modified {
                return;
            }
            // 一棵树出现、丢失或改名，仅重新列出合法的工作树。
            self.discover = true;
            self.roots.insert(path);
            return;
        };
        if file == ".git" {
            if !crate::places::ACTIVE && modified && tree == crate::trial::SEED.to_lowercase() {
                return;
            }
            self.discover = true;
            self.roots.insert(tree.to_owned());
        } else if let Some(git) = file.strip_prefix(".git/") {
            match git {
                "head" | "index" => {
                    self.roots.insert(tree.to_owned());
                }
                "config" | "commondir" | "info/exclude" | "info/attributes" | "packed-refs" => {
                    self.all = true
                }
                "refs/heads" if !modified => self.all = true,
                "worktrees" if !modified => self.discover = true,
                _ if git.starts_with("refs/heads/") && !git.ends_with(".lock") => {
                    self.branches.insert(git["refs/heads/".len()..].to_owned());
                }
                _ if git.starts_with("worktrees/") => {
                    let sub = &git["worktrees/".len()..];
                    if let Some((admin, entry)) = sub.split_once('/') {
                        if matches!(entry, "head" | "index" | "gitdir" | "commondir") {
                            self.admins.insert(admin.to_owned());
                            if matches!(entry, "gitdir" | "commondir") {
                                self.discover = true
                            }
                        }
                    } else if !modified {
                        self.discover = true;
                    }
                }
                _ => {} // Git 对象、日志、临时锁和画布备份引用没有改变工作文件。
            }
        } else if file.ends_with("/.git") || !managed::excluded(file) {
            self.roots.insert(tree.to_owned());
        }
        // 外部批量改写期间封顶，转为分批对账，避免内存随事件数增长。
        if self.roots.len() + self.admins.len() + self.branches.len() > 1024 {
            self.all = true;
        }
    }
    // FILE_NOTIFY_INFORMATION 是三个 DWORD 和变长 UTF-16 文件名。
    // 长度 0 表示通知队列溢出。不可解码、截断或异常偏移都退回完整核对。
    fn parse(&mut self, words: &[u32], used: usize) {
        let mut pos = 0;
        while pos + 12 <= used && used <= std::mem::size_of_val(words) {
            let next = words[pos / 4] as usize;
            let size = words[pos / 4 + 2] as usize;
            if size == 0 || size % 2 != 0 || size > used - pos - 12 {
                break;
            }
            let text: Vec<u16> = words[pos / 4 + 3..]
                .iter()
                .flat_map(|&w| [w as u16, (w >> 16) as u16])
                .take(size / 2)
                .collect();
            let Ok(name) = String::from_utf16(&text) else {
                break;
            };
            if crate::places::ACTIVE {
                // 便携模式只监听明确连接的树，从根开始的文件也必须可见。
                self.record(&format!("workspace/{name}"),words[pos/4+1]);
            }else{
                self.record(&name, words[pos / 4 + 1]);
            }
            if next == 0 || self.all {
                return;
            }
            if next < 12 + size || next % 4 != 0 || next > used - pos {
                break;
            }
            pos += next;
        }
        self.all = true;
    }
}

fn event() -> io::Result<OwnedHandle> {
    // SAFETY: 进程私有、手动复位、初始未触发，OwnedHandle 独占新句柄。
    let handle = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

struct Watcher {
    changes: Arc<Mutex<Changes>>,
    stop: Arc<OwnedHandle>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Watcher {
    pub fn finished(&self) -> bool {
        self.thread.as_ref().is_none_or(|worker| worker.is_finished())
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // SAFETY: 当前对象与监控线程共享 stop 的所有权。
        unsafe {
            SetEvent(self.stop.as_raw_handle());
        }
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}

fn wait_change(
    dir: &File,
    stop: &OwnedHandle,
    ready: &OwnedHandle,
    data: &mut [u32],
    first: &mut Option<mpsc::Sender<()>>,
) -> io::Result<Option<usize>> {
    let events = [stop.as_raw_handle(), ready.as_raw_handle()];
    let mut op = OVERLAPPED {
        hEvent: events[1],
        ..Default::default()
    };
    let mut size = 0;
    let mask = FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_LAST_WRITE
        | FILE_NOTIFY_CHANGE_SIZE;
    let h = dir.as_raw_handle();
    // SAFETY: 文件在异步模式打开，data 按 DWORD 对齐，op 和缓冲区在取回结果前均不移动。
    // 取消路径同样等待 I/O 完成，退出后内核不再持有 data 或 op 的指针。
    unsafe {
        if ResetEvent(events[1]) == 0
            || ReadDirectoryChangesW(
                h,
                data.as_mut_ptr().cast(),
                std::mem::size_of_val(data) as u32,
                1,
                mask,
                std::ptr::null_mut(),
                &mut op,
                None,
            ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        if let Some(init) = first.take() {
            let _ = init.send(());
        }
        let result = WaitForMultipleObjects(2, events.as_ptr(), 0, INFINITE);
        if result == WAIT_OBJECT_0 + 1 {
            if GetOverlappedResult(h, &op, &mut size, 1) == 0 {
                return Err(io::Error::last_os_error());
            }
            return Ok(Some(size as usize));
        }
        CancelIoEx(h, &op);
        GetOverlappedResult(h, &op, &mut size, 1);
    }
    Ok(None)
}

/// 通知线程只合并失效范围。单格信号避免大批写入期间重复排队，并能立刻看见被弄脏的工作树。
fn watch(root: &Path, signal: mpsc::SyncSender<()>) -> Result<Watcher, String> {
    let mut options = OpenOptions::new();
    options
        .access_mode(FILE_LIST_DIRECTORY)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED | FILE_FLAG_OPEN_REPARSE_POINT);
    let dir = options.open(root).map_err(|_| "无法监控试验目录")?;
    let metadata = dir.metadata().map_err(|_| "无法检查试验目录")?;
    if !metadata.is_dir() || restricted(&metadata) {
        return Err("不能监控链接目录或离线目录".into());
    }
    let stop = Arc::new(event().map_err(|e| e.to_string())?);
    let ready = event().map_err(|e| e.to_string())?;
    let cancel = stop.clone();
    let changes = Arc::new(Mutex::new(Changes::default()));
    let pending = changes.clone();
    let (started, init) = mpsc::channel();
    let worker = thread::Builder::new()
        .name("canvas-directory-watch".into())
        .spawn(move || {
            let mut started = Some(started);
            let mut data = vec![0u32; 16384];
            loop {
                let read = wait_change(&dir, &cancel, &ready, &mut data, &mut started);
                let mut updates = crate::lock(&pending);
                match read {
                    Ok(Some(n)) => updates.parse(&data, n),
                    Ok(None) => break,
                    Err(_) => updates.all = true,
                }
                if !updates.empty()
                    && matches!(signal.try_send(()), Err(mpsc::TrySendError::Disconnected(())))
                {
                    break;
                }
                if read.is_err() {
                    break;
                }
            }
        })
        .map_err(|e| e.to_string())?;
    let watcher = Watcher {
        stop,
        thread: Some(worker),
        changes,
    };
    init.recv_timeout(Duration::from_secs(5))
        .map_err(|_| "没有收到试验目录监控启动确认")?;
    Ok(watcher)
}

const QUIET: Duration = Duration::from_millis(350);
const MAX_DELAY: Duration = Duration::from_secs(2);
const BATCH: usize = 4;
const BREATH: Duration = Duration::from_millis(200);
const RETRY: Duration = Duration::from_secs(15);
const PERIOD: Duration = Duration::from_secs(300);
const FALLBACK: Duration = Duration::from_secs(60);
const CHECK_ERROR: &str = "目录核对未完成，将重试。";

#[derive(Default)]
struct Queue {
    roots: BTreeMap<String, PathBuf>,
    admins: BTreeMap<String, PathBuf>,
    branches: BTreeMap<PathBuf, String>,
    pending: BTreeMap<PathBuf, (Instant, Instant)>, // 下次检查时间、这一轮最晚派发时间
}

impl Queue {
    // 收到通知的名字一律只做查表，不直接拼到磁盘路径上。
    fn discover(&mut self, root: &Path) -> BTreeSet<PathBuf> {
        let mut added = BTreeSet::new();
        let mut roots = BTreeMap::new();
        self.admins.clear();
        for p in crate::trial::known(root) {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            if self.roots.get(&name) != Some(&p) {
                added.insert(p.clone());
            }
            if p.join(".git").is_file() {
                if let Ok(pointer) = fs::read_to_string(p.join(".git")) {
                    if let Some(admin) = Path::new(pointer.trim()).file_name() {
                        self.admins
                            .insert(admin.to_string_lossy().to_lowercase(), p.clone());
                    }
                }
            }
            roots.insert(name, p);
        }
        let live: BTreeSet<_> = roots.values().collect();
        self.pending.retain(|p, _| live.contains(p));
        self.branches.retain(|p, _| live.contains(p));
        self.roots = roots;
        added
    }

    fn select(&mut self, root: &Path, updates: &Changes) -> BTreeSet<PathBuf> {
        let mut selected =
            if updates.discover || updates.all || updates.admins.iter().any(|a| !self.admins.contains_key(a))
            {
                self.discover(root)
            } else {
                BTreeSet::new()
            };
        if updates.all {
            return self.roots.values().cloned().collect();
        }
        for name in &updates.roots {
            if let Some(p) = self.roots.get(name) {
                selected.insert(p.clone());
            }
        }
        for admin in &updates.admins {
            if let Some(p) = self.admins.get(admin) {
                selected.insert(p.clone());
            }
        }
        if !updates.branches.is_empty() {
            for (p, branch) in &self.branches {
                if updates.branches.contains(branch) {
                    selected.insert(p.clone());
                }
            }
        }
        selected
    }

    fn changed(&mut self, p: PathBuf, now: Instant) {
        let due = self.pending.entry(p).or_insert((now, now + MAX_DELAY));
        due.1 = due.1.min(now + MAX_DELAY);
        due.0 = (now + QUIET).min(due.1);
    }

    fn batch(&mut self, now: Instant) -> Vec<PathBuf> {
        let mut ready: Vec<_> = self
            .pending
            .iter()
            .filter(|(_, &(when, _))| when <= now)
            .map(|(p, &(when, _))| (when, p.clone()))
            .collect();
        ready.sort_unstable();
        ready
            .into_iter()
            .take(BATCH)
            .map(|(_, p)| {
                self.pending.remove(&p);
                p
            })
            .collect()
    }
}

/// 分批后台核对。稳定时仅处理命中的目录；失败保留上次结果并重试，休眠和通知丢失后全量兜底。
mod workspaces;
pub fn monitor(app: crate::App) {
    if crate::places::ACTIVE{return workspaces::start(app)}
    use crate::lock;
    use std::time::SystemTime;
    let root = lock(&app.roots)[0].clone();
    thread::spawn(move || {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut watcher: Option<Watcher> = None;
        let book = app.book.as_ref().unwrap();
        let mut queue = Queue::default();
        let mut restart = Instant::now();
        let mut audit = restart;
        let mut next_batch = restart;
        let mut clock = SystemTime::now();
        loop {
            let now = Instant::now();
            let mut changes = Changes::default();
            let resumed = clock.elapsed().map_or(true, |elapsed| elapsed > RETRY);
            if resumed || watcher.as_ref().is_some_and(Watcher::finished) {
                lock(book).set_watching(false);
                watcher = None;
                // 恢复时立即重连；无监听能力的卷不能因异步启动后立刻失败而空转。
                if resumed {
                    restart = now;
                }
                changes.all = true;
            }
            if watcher.is_none() && now >= restart {
                watcher = watch(&root, tx.clone()).ok();
                restart = now + RETRY;
                changes.all |= watcher.is_some();
            }
            if let Some(w) = &watcher {
                let full = changes.all;
                changes = std::mem::take(&mut *lock(&w.changes));
                changes.all |= full;
            }
            if !changes.empty() {
                let paths = queue.select(&root, &changes);
                let db = lock(book);
                if changes.all {
                    db.mark_all_dirty();
                    db.set_watching(watcher.is_some());
                }
                for p in paths {
                    if !changes.all {
                        db.mark_dirty(&p)
                    }
                    queue.changed(p, now);
                }
            }
            if now >= audit || changes.all {
                if !changes.all {
                    queue.discover(&root);
                }
                // 轮询不会把所有缓存同时标脏，以免读摘要时又触发全量扫描。
                for p in queue.roots.values() {
                    queue.pending.entry(p.clone()).or_insert((now, now));
                }
                audit = now + if watcher.is_some() { PERIOD } else { FALLBACK };
            }
            if now >= next_batch {
                let ready = queue.batch(now);
                for p in &ready {
                    let _op = lock(&app.op);
                    let result = lock(book).check(p);
                    let mut trouble = lock(&app.trouble);
                    let path = p.display().to_string();
                    if let Ok(snap) = result {
                        if let Some(branch) = snap["branch"].as_str() {
                            queue.branches.insert(p.clone(), branch.to_lowercase());
                        }
                        if trouble.get(&path).is_some_and(|s| s == CHECK_ERROR) {
                            trouble.remove(&path);
                        }
                    } else {
                        trouble.entry(path).or_insert_with(|| CHECK_ERROR.into());
                        let when = Instant::now() + RETRY;
                        queue.pending.insert(p.clone(), (when, when));
                    }
                }
                if !ready.is_empty() {
                    next_batch = Instant::now() + BREATH;
                }
            }
            let mut wake = audit.min(Instant::now() + Duration::from_secs(5));
            if watcher.is_none() {
                wake = wake.min(restart)
            }
            if let Some(when) = queue.pending.values().map(|(when, _)| *when).min() {
                wake = wake.min(when.max(next_batch));
            }
            clock = SystemTime::now();
            let _ = rx.recv_timeout(wake.saturating_duration_since(Instant::now()));
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::tests::Dir;

    #[test]
    fn 已跟踪文件连续同长度修改和更换起点() {
        let t = Dir::new();
        t.w("note", "1111");
        let old = t.save("原始");
        let before = inspect(&t.0).unwrap();
        t.w("note", "2222");
        let second = inspect(&t.0).unwrap();
        t.w("note", "3333");
        let third = inspect(&t.0).unwrap();
        assert_ne!(before["files"]["note"], second["files"]["note"]);
        assert_ne!(second["files"]["note"], third["files"]["note"]);
        let head = t.save("更新");
        let saved = inspect(&t.0).unwrap();
        assert_ne!(head, old);
        assert_eq!(saved["head"], head);
        assert_eq!(saved["dirty"], json!([]));
        gitops::must(&t.0, &["switch", "-c", "试验", &old], None).unwrap();
        let back = inspect(&t.0).unwrap();
        assert_eq!(back["branch"], "试验");
        assert_eq!(back["head"], old);
        assert_eq!(back["files"], before["files"]);
    }

    #[test]
    fn 大文件明确只记指纹不误称已校验() {
        let t = Dir::new();
        File::create(t.0.join("长镜头"))
            .unwrap()
            .set_len(BIG_ONE + 1)
            .unwrap();
        let state = inspect(&t.0).unwrap();
        assert_eq!(state["skipped"], 1);
        assert!(state["files"]["长镜头"].as_str().unwrap().starts_with("meta:"));
        assert_eq!(state["dirty"], json!(["长镜头"]));
    }

    #[test]
    fn 完整识别未跟踪目录内部的新增改名和同长度变化() {
        let t = Dir::new();
        let empty = inspect(&t.0).unwrap();
        assert_eq!(empty["head"], "");
        assert_eq!(empty["branch"], "main");
        t.w("基线.txt", "original");
        let first = t.save("初始");
        t.w("七审/首图.png", "a");
        let a = inspect(&t.0).unwrap();
        assert_eq!(a["head"], first);
        assert_eq!(a["dirty"], json!(["七审/首图.png"]));
        t.w("七审/全景/收尾 1.png", "foo");
        let b = inspect(&t.0).unwrap();
        assert_eq!(b["dirty"].as_array().unwrap().len(), 2);
        t.w("七审/全景/收尾 1.png", "bar");
        let c = inspect(&t.0).unwrap();
        assert_eq!(b["dirty"], c["dirty"]);
        assert_ne!(
            b["files"]["七审/全景/收尾 1.png"],
            c["files"]["七审/全景/收尾 1.png"]
        );
        fs::rename(t.0.join("基线.txt"), t.0.join("新名.txt")).unwrap();
        let d = inspect(&t.0).unwrap();
        assert!(d["files"].get("基线.txt").is_none());
        assert!(d["dirty"].as_array().unwrap().contains(&json!("基线.txt")));
        assert!(d["files"]["新名.txt"].is_string());
    }

    #[test]
    fn 不纳入凭证缓存和嵌套仓库() {
        let t = Dir::new();
        t.w("正常.txt", "hello");
        t.w(".env", "TEST_ONLY_NOT_A_SECRET");
        t.w("my/credentials.json", "{}");
        t.w("node_modules/dep/package.json", "{}");
        t.w("模板/.gitignore", "ignore*");
        t.w("模板/ignore.txt", "hello");
        t.w("独立/inside.md", "content");
        gitops::must(&t.0.join("独立"), &["init", "-q"], None).unwrap();
        let state = inspect(&t.0).unwrap();
        assert_eq!(state["dirty"], json!(["模板/.gitignore", "正常.txt"]));
        assert_eq!(state["files"].as_object().unwrap().len(), 2);
        assert!(state["skipped"].as_u64().unwrap() >= 3);
        assert!(!local_parent(&t.0, "独立/inside.md", &mut BTreeMap::new()).unwrap());
    }

    #[test]
    fn 检查工作树未暂存修改且不改变暂存区() {
        let t = Dir::new();
        t.w("有 空格.txt", "a");
        t.save("初始");
        t.w("有 空格.txt", "b");
        gitops::must(&t.0, &["add", "有 空格.txt"], None).unwrap();
        let idx = t.0.join(".git/index");
        let before = fs::read(&idx).unwrap();
        t.w("有 空格.txt", "c");
        let a = inspect(&t.0).unwrap();
        assert_eq!(a["dirty"], json!(["有 空格.txt"]));
        assert_eq!(fs::read(idx).unwrap(), before);
        let _lock = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(t.0.join("有 空格.txt"))
            .unwrap();
        assert!(inspect(&t.0).is_err());
    }

    #[test]
    fn 失效只命中匹配的目录和关联分支() {
        let mut q = Queue::default();
        let one = PathBuf::from("主目录");
        let two = PathBuf::from("支线甲");
        let three = PathBuf::from("支线乙");
        for (p, b) in [(&one, "main"), (&two, "特性/明"), (&three, "试-dOT-暗")] {
            q.roots.insert(p.display().to_string(), p.clone());
            q.branches.insert(p.clone(), b.to_lowercase());
        }
        q.admins.insert("甲2".into(), two.clone());
        let select = |queue: &mut Queue, path: &str| {
            let mut updates = Changes::default();
            updates.record(path, FILE_ACTION_MODIFIED);
            queue.select(Path::new(""), &updates)
        };
        assert_eq!(
            select(&mut q, r"支线乙\素材\多层\文件.txt"),
            [three.clone()].into()
        );
        assert_eq!(
            select(&mut q, r"主目录\.git\worktrees\甲2\index"),
            [two.clone()].into()
        );
        assert_eq!(
            select(&mut q, r"主目录\.git\worktrees\甲2\HEAD"),
            [two.clone()].into()
        );
        assert_eq!(select(&mut q, r"主目录\.git\refs\heads\特性\明"), [two].into());
        assert_eq!(
            select(&mut q, r"主目录\.git\refs\heads\试-Dot-暗"),
            [three].into()
        );
        assert_eq!(select(&mut q, r"主目录\.git\refs\heads\main"), [one].into());
        for p in [
            r"主目录\.git\objects\aa\ff",
            r"主目录\.git\refs\heads\main.lock",
            r"支线甲\缓存\临时.bin",
            r"支线乙\.env",
            r"未登记\文件.txt",
        ] {
            assert!(select(&mut q, p).is_empty(), "{p}");
        }
    }

    #[test]
    fn 实际工作树的普通修改和分支推进都只派发目标() {
        let base = Dir::plain();
        let root = base.0.as_path();
        let seed = crate::trial::bootstrap(root).unwrap();
        let linked = root.join("试-Dot-光影");
        let other = root.join("试-Codex-排版");
        let head = gitops::line(&seed, &["rev-parse", "HEAD"]);
        for dir in [&linked, &other] {
            managed::fork(&seed, &head, dir.file_name().unwrap().to_str().unwrap(), dir).unwrap();
        }
        let mut q = Queue::default();
        assert_eq!(q.discover(root).len(), 3);
        for dir in [&seed, &linked, &other] {
            q.branches.insert(
                dir.clone(),
                gitops::line(dir, &["branch", "--show-current"]).to_lowercase(),
            );
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let watcher = watch(root, tx).unwrap();
        fs::write(linked.join("细节.txt"), "新稿").unwrap();
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let changes = std::mem::take(&mut *crate::lock(&watcher.changes));
        assert_eq!(q.select(root, &changes), [linked.clone()].into());
        gitops::must(&linked, &["add", "--", "细节.txt"], None).unwrap();
        gitops::must(&linked, &["commit", "-m", "补一项细节"], None).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            let updates = crate::lock(&watcher.changes);
            if !updates.branches.is_empty() && !updates.admins.is_empty() {
                break;
            }
        }
        let updates = std::mem::take(&mut *crate::lock(&watcher.changes));
        assert!(!updates.all);
        assert_eq!(q.select(root, &updates), [linked].into());
    }

    #[test]
    fn 一批通知的所有记录都要读取且限制单批目录数() {
        let mut raw = Vec::<u32>::new();
        for (i, name) in [
            r"种子\.git\objects\aa",
            r"试-Dot-甲\资料\图.txt",
            r"试-Dot-乙\项目.md",
        ]
        .iter()
        .enumerate()
        {
            let utf16: Vec<_> = name.encode_utf16().collect();
            let bytes = (utf16.len() * 2) as u32;
            let next = if i == 2 { 0 } else { (12 + bytes + 3) & !3 };
            raw.extend([next, 3, bytes]);
            raw.extend(
                utf16
                    .chunks(2)
                    .map(|pair| pair[0] as u32 | ((pair.get(1).copied().unwrap_or(0) as u32) << 16)),
            );
        }
        let mut change = Changes::default();
        change.parse(&raw, 4 * raw.len());
        assert!(!change.all);
        assert_eq!(
            change.roots,
            ["试-dot-甲".to_owned(), "试-dot-乙".to_owned()].into()
        );
        for i in 0..1500 {
            change.record(&format!("工作树{i}/说明.txt"), FILE_ACTION_MODIFIED);
        }
        assert!(change.all);
        assert!(change.roots.len() <= 1025);
    }

    #[test]
    fn 通知溢出和损坏都必须完整核对() {
        for (words, n) in [
            (&[][..], 0),
            (&[0, 0, 100], 12),
            (&[1, 0, 2, 64], 16),
            (&[0, 0, 2, 0xd800], 16),
            (&[0, 0, 2, 0], 40),
        ] {
            let mut c = Changes::default();
            c.parse(words, n);
            assert!(c.all);
        }
    }

    #[test]
    fn 大批连续变更按工作树去抖并分批() {
        let mut queue = Queue::default();
        let t = Instant::now();
        for i in 0..100 {
            queue.changed(format!("区{i}").into(), t);
        }
        for i in 1..=8 {
            queue.changed("区0".into(), t + Duration::from_millis(220 * i));
        }
        assert_eq!(queue.pending[Path::new("区0")].0, t + MAX_DELAY);
        assert!(queue.batch(t + QUIET - Duration::from_millis(1)).is_empty());
        let batch = queue.batch(t + QUIET);
        assert_eq!(batch.len(), BATCH);
        assert!(!batch.contains(&Path::new("区0").to_owned()));
        assert_eq!(queue.pending.len(), 100 - BATCH);
        let mut all: BTreeSet<_> = batch.into_iter().collect();
        while !queue.pending.is_empty() {
            let batch = queue.batch(t + MAX_DELAY);
            assert!(!batch.is_empty() && batch.len() <= BATCH);
            all.extend(batch);
        }
        assert_eq!(all.len(), 100);
    }

    #[test]
    fn 真实通知归属和跨目录改名() {
        let t = Dir::plain();
        t.w("甲/旧.txt", "内容");
        t.w("乙/旧.txt", "内容");
        let (tx, rx) = mpsc::sync_channel(1);
        let w = watch(&t.0, tx).unwrap();
        assert!(!w.finished());
        t.w("甲/.git/objects/噪声", "a");
        // 建立 .git 目录本身会触发一次发现，后续仅对象变化时不应重扫。
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        thread::sleep(Duration::from_millis(120));
        while rx.try_recv().is_ok() {}
        std::mem::take(&mut *crate::lock(&w.changes));
        t.w("甲/.git/objects/噪声", "b");
        assert!(matches!(
            rx.recv_timeout(Duration::from_millis(500)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        fs::rename(t.0.join("甲/旧.txt"), t.0.join("乙/新.txt")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap();
            if crate::lock(&w.changes).roots.len() >= 2 {
                break;
            }
        }
        assert_eq!(
            crate::lock(&w.changes).roots,
            ["甲".to_owned(), "乙".to_owned()].into()
        );
        drop(w);
    }

    #[test]
    fn 接收端已关时安全结束并允许重新连接() {
        let t = Dir::plain();
        t.w("甲/示例.md", "a");
        let (tx, rx) = mpsc::sync_channel(1);
        let watcher = watch(&t.0, tx).unwrap();
        drop(rx);
        t.w("甲/示例.md", "offline");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !watcher.finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(30));
        }
        assert!(watcher.finished());
        let (tx, rx) = mpsc::sync_channel(1);
        let _next = watch(&t.0, tx).unwrap();
        fs::rename(t.0.join("甲/示例.md"), t.0.join("甲/已重连.md")).unwrap();
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
    }
}
