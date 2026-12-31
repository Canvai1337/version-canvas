//! 一仓可以有多棵树。只监听已确认的工作目录，不为了共用监听器扩大到它们的父目录。
use super::*;
use crate::{
    lock,
    places::workspaces::{group, known, REVISION},
    App,
};
use std::sync::atomic::Ordering;
const MAX_WATCH: usize = 16;

pub(super) fn start(app: App) {
    thread::spawn(move || {
        let book = app.book.as_ref().unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        let mut watchers: BTreeMap<PathBuf, Watcher> = BTreeMap::new();
        let mut roster: BTreeMap<PathBuf, String> = BTreeMap::new();
        let mut queue = Queue::default();
        let mut revision = 0;
        let mut refresh = Instant::now();
        let mut audit = refresh;
        let mut fallback = refresh;
        let mut batch = refresh;
        let mut wall = std::time::SystemTime::now();
        loop {
            let now = Instant::now();
            let resumed = wall.elapsed().map_or(true, |t| t > RETRY);
            let latest = REVISION.load(Ordering::Acquire);
            if resumed || latest != revision || now >= refresh {
                let fresh = known()
                    .into_iter()
                    .filter_map(|p| Some((p.clone(), group(&p)?)))
                    .collect::<BTreeMap<_, _>>();
                watchers.retain(|p, w| !resumed && fresh.contains_key(p) && !w.finished());
                queue.pending.retain(|p, _| fresh.contains_key(p));
                for (p, id) in &fresh {
                    let mut dirty = roster.get(p) != Some(id);
                    if watchers.len() < MAX_WATCH && !watchers.contains_key(p) {
                        if let Ok(w) = watch(p, tx.clone()) {
                            watchers.insert(p.clone(), w);
                            dirty = true;
                        }
                    }
                    if dirty || resumed {
                        lock(book).mark_dirty(p);
                        queue.changed(p.clone(), now)
                    }
                }
                roster = fresh;
                // 独立树的 Git 元数据在主仓可能不在线，摘要仍采用短缓存。
                lock(book).set_watching(false);
                refresh = now + RETRY;
                revision = latest;
            }
            let mut modified = BTreeSet::new();
            let mut groups = BTreeSet::new();
            for (p, w) in &watchers {
                let change = std::mem::take(&mut *lock(&w.changes));
                if !change.empty() || w.finished() {
                    modified.insert(p.clone());
                    if change.all
                        || change.discover
                        || !change.admins.is_empty()
                        || !change.branches.is_empty()
                    {
                        if let Some(id) = roster.get(p) {
                            groups.insert(id.clone());
                        }
                    }
                }
            }
            for (path, id) in &roster {
                if modified.contains(path) || groups.contains(id) {
                    lock(book).mark_dirty(path);
                    queue.changed(path.clone(), now);
                } else if now >= audit || now >= fallback && !watchers.contains_key(path) {
                    queue.pending.entry(path.clone()).or_insert((now, now));
                }
            }
            if now >= audit {
                audit = now + PERIOD;
            }
            if now >= fallback {
                fallback = now + FALLBACK;
            }
            if now >= batch {
                let ready = queue.batch(now);
                for p in &ready {
                    let _op = lock(&app.op);
                    if REVISION.load(Ordering::Acquire) != revision {
                        queue.changed(p.clone(), now);
                        continue;
                    }
                    let result = lock(book).check(p);
                    let path = p.display().to_string();
                    let mut trouble = lock(&app.trouble);
                    if result.is_err() {
                        trouble.insert(path, CHECK_ERROR.into());
                        let due = Instant::now() + RETRY;
                        queue.pending.insert(p.clone(), (due, due));
                    } else if trouble.get(&path).is_some_and(|t| t == CHECK_ERROR) {
                        trouble.remove(&path);
                    }
                }
                if !ready.is_empty() {
                    batch = Instant::now() + BREATH;
                }
            }
            let mut wake = refresh
                .min(audit)
                .min(fallback)
                .min(Instant::now() + Duration::from_secs(2));
            if let Some(due) = queue.pending.values().map(|v| v.0).min() {
                wake = wake.min(due.max(batch));
            }
            wall = std::time::SystemTime::now();
            let _ = rx.recv_timeout(wake.saturating_duration_since(Instant::now()));
        }
    });
}
