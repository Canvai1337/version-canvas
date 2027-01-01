//! 位置归属来自共同 Git 目录、明确的父工程或用户决定。文件名相似只能建议，不会合并。
use super::*;
use sha2::{Digest, Sha256};
const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_BUDGET: u64 = 64 * 1024 * 1024;
fn digest(root: &Path, file: &V) -> Option<String> {
    let f = discovery::safe_file(root, txt(file, "path")).ok()?;
    let m = f.metadata().ok()?;
    if !m.is_file()
        || m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0
        || Some(m.len()) != file["size"].as_u64()
    {
        return None;
    }
    let mut h = Sha256::new();
    let mut n = 0u64;
    let mut bytes = [0; 65536];
    let mut input = (&f).take(MAX_FILE + 1);
    loop {
        let read = input.read(&mut bytes).ok()?;
        if read == 0 {
            break;
        }
        h.update(&bytes[..read]);
        n += read as u64;
    }
    if n != m.len() || n > MAX_FILE || m.modified().ok()? != f.metadata().ok()?.modified().ok()? {
        return None;
    }
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
pub(super) fn fingerprint(root: &Path, all: &mut BTreeMap<String, V>, selected: &[String]) {
    let mut sizes = BTreeMap::new();
    for v in all.values().filter(|v| v["missing"] != true) {
        for file in list(&v["files"]).filter(|f| f["missing"] != true) {
            *sizes.entry(file["size"].as_u64().unwrap_or(0)).or_insert(0usize) += 1;
        }
    }
    let mut budget = MAX_BUDGET;
    for (path, v) in all.iter_mut() {
        if v["missing"] == true
            || !selected
                .iter()
                .any(|c| path == c || path.starts_with(&(c.to_owned() + "/")))
        {
            continue;
        }
        let Some(files) = v["files"].as_array_mut() else {
            continue;
        };
        for file in files {
            let n = file["size"].as_u64().unwrap_or(0);
            if file["missing"] == true
                || n == 0
                || n > MAX_FILE
                || n > budget
                || sizes.get(&n).copied().unwrap_or_default() < 2
            {
                continue;
            }
            budget -= n;
            if let Some(sig) = digest(root, file) {
                file["digest"] = json!(sig);
            }
        }
    }
}
pub(super) struct Catalog {
    pub projects: BTreeMap<String, V>,
    pub suggestions: Vec<V>,
    pub truncated: bool,
    pub shared: Vec<V>,
    pub notes: Vec<V>,
    locations: BTreeMap<String, V>,
}
fn project_id(name: &str) -> String {
    format!("P{}", &ledger::hash(name)[..16])
}
fn family(name: &str) -> String {
    const SUFFIXES: &[&str] = &[
        "备份",
        "旧版",
        "旧稿",
        "最终版",
        "导出",
        "副本",
        "拆件",
        "原稿",
        "草稿",
        "初稿",
        "成品",
        "渲染",
        "归档",
    ];
    let lower = name.trim().to_lowercase();
    let separators = [' ', '-', '_'];
    let mut key = lower.as_str();
    // 年份、集数和项目编号属于名称。只在明确的版本标识或副本说明之后忽略数字。
    let prefix = key.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    let number = &key[prefix.len()..];
    if number.split('.').all(|part| !part.is_empty()) {
        let stem = prefix.trim_end_matches(separators);
        let version = stem.strip_suffix("版本").or_else(|| {
            stem.strip_suffix('v').filter(|s| !s.ends_with(|c: char| c.is_ascii_alphabetic()))
        });
        if let Some(title) = version {
            key = title.trim_end_matches(separators);
        } else if SUFFIXES.iter().any(|suffix| stem.ends_with(suffix)) {
            key = stem;
        }
    }
    for suffix in SUFFIXES {
        if let Some(head) = key.strip_suffix(suffix) {
            key = head.trim_end_matches([' ', '-', '_']);
        }
    }
    key.to_owned()
}
#[cfg(test)]
#[path = "../../../.code/grouping_tests.rs"]
mod grouping_tests;
// 历史文件收在最近的工程入口或仓库下面。源码、分镜、贴图等子目录不能冒充工作树。
fn fold(raw: BTreeMap<String, V>) -> BTreeMap<String, V> {
    let anchors: BTreeSet<_> = raw
        .iter()
        .filter(|(_, loc)| {
            loc["gitMarker"] == true
                || list(&loc["files"])
                    .any(|f| matches!(txt(f, "role"), "工程" | "工程入口" | "运行模型" | "清单"))
        })
        .map(|(p, _)| p.clone())
        .collect();
    let mut out: BTreeMap<String, V> = BTreeMap::new();
    for (path, mut v) in raw {
        let mut parent = path.as_str();
        while !anchors.contains(parent) {
            let Some((up, _)) = parent.rsplit_once('/') else {
                break;
            };
            parent = up;
        }
        if let Some(root) = out.get_mut(parent).filter(|_| anchors.contains(parent)) {
            let children = v["files"].take();
            for mut f in list(&children).cloned() {
                if v["missing"] == true {
                    f["missing"] = json!(true)
                }
                if let Some(list) = root["files"].as_array_mut() {
                    list.push(f)
                }
            }
            if let Some(proof) = root["evidence"].as_array_mut() {
                proof.push(json!(format!(
                    "含子目录 {} · {} 条文件线索",
                    path.trim_start_matches(parent).trim_start_matches('/'),
                    list(&children).count()
                )))
            }
        } else {
            out.insert(path, v);
        }
    }
    out
}
fn pair(a: &str, b: &str) -> (String, String) {
    if a < b {
        (a.into(), b.into())
    } else {
        (b.into(), a.into())
    }
}
impl Catalog {
    pub fn build(locations: BTreeMap<String, V>, edits: Vec<V>, mut notes: Vec<V>) -> Self {
        let locations = fold(locations);
        let mut owner = BTreeMap::new();
        for (p, v) in &locations {
            let k = match v["git"].as_str().or(v["knownGit"].as_str()) {
                Some(common) => format!("git:{common}"),
                None => format!("loc:{p}"),
            };
            owner.insert(p.clone(), project_id(&k));
        }
        let mut locked = BTreeSet::new();
        let mut ignored = BTreeSet::new();
        let mut rejected = BTreeSet::new();
        let mut labels = BTreeMap::new();
        let mut preferred: BTreeMap<String, String> = BTreeMap::new();
        for e in edits {
            let id = txt(&e, "project").to_string();
            let other = txt(&e, "other");
            for (key, group) in [("retained", id.as_str()), ("otherLocations", other)] {
                for p in names(&e[key]) {
                    if let Some(member) = owner.get_mut(&p) {
                        *member = group.to_owned()
                    }
                }
            }
            match txt(&e, "op") {
                "merge" => {
                    if let Some(path) = names(&e["retained"]).first() {
                        preferred.insert(id.clone(), path.clone());
                    }
                    for group in owner.values_mut() {
                        if group == other {
                            *group = id.clone()
                        }
                    }
                    for n in &mut notes {
                        if n["project"] == other {
                            n["project"] = json!(id)
                        }
                    }
                }
                "split" => {
                    let new = txt(&e, "new").to_string();
                    if let Some(slot) = owner.get_mut(txt(&e, "location")) {
                        *slot = new.clone()
                    }
                    rejected.insert(pair(&new, &id));
                    locked.insert(new);
                }
                "rename" => {
                    labels.insert(id.clone(), txt(&e, "name").to_owned());
                }
                "ignore" => {
                    ignored.insert(id.clone());
                }
                "restore" => {
                    ignored.remove(&id);
                }
                "dismiss" => {
                    rejected.insert(pair(other, &id));
                    locked.insert(other.to_owned());
                }
                _ => {}
            }
            locked.insert(id);
        }
        let mut members: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (p, id) in &owner {
            members.entry(id.clone()).or_default().push(p.clone())
        }
        let mut projects = BTreeMap::new();
        // 名称只作检索线索。只在同一父目录和类型下查找唯一原名，不展开同名组合。
        let mut families: BTreeMap<(String, String, String), Vec<String>> = BTreeMap::new();
        let mut identical: BTreeMap<String, Vec<(String, String, u64)>> = BTreeMap::new();
        for (id, mut roots) in members {
            roots.sort_by_key(|v| {
                let l = &locations[v];
                (
                    preferred.get(&id).is_some_and(|base| base != v),
                    l["missing"] == true,
                    txt(l, "git") != format!("{v}/.git"),
                    v.matches('/').count(),
                    v.clone(),
                )
            });
            let base = &locations[&roots[0]];
            let mut latest = String::new();
            let mut changed = 0;
            let mut words = BTreeSet::new();
            let mut count = 0;
            let mut lost = 0;
            let mut is_git = false;
            let mut holes = false;
            let mut uncertain = false;
            for p in &roots {
                let v = &locations[p];
                let missing = v["missing"] == true;
                if missing {
                    lost += 1
                }
                is_git |= v["git"].is_string();
                uncertain |= v["gitMarker"] == true && !v["git"].is_string();
                holes |= list(&v["missingRefs"]).next().is_some();
                for f in list(&v["files"]) {
                    if f["missing"] == true || missing {
                        holes = true;
                        continue;
                    }
                    count += 1;
                    let time = f["modified"].as_u64().unwrap_or_default();
                    let path = txt(f, "path");
                    if words.len() < 128 {
                        words.insert(txt(f, "name").to_owned());
                    }
                    if let Some(sig) = f["digest"].as_str().filter(|_| !ignored.contains(&id)) {
                        identical.entry(sig.into()).or_default().push((
                            id.clone(),
                            path.to_owned(),
                            f["size"].as_u64().unwrap_or_default(),
                        ));
                    }
                    if time > changed || latest.is_empty() {
                        changed = time;
                        latest = path.to_owned()
                    }
                }
            }
            let missing = lost == roots.len();
            let name = labels.get(&id).map(String::as_str).unwrap_or(txt(base, "name"));
            let level = if missing || holes || lost > 0 || uncertain {
                "C"
            } else if is_git {
                "A"
            } else {
                "B"
            };
            projects.insert(id.clone(),json!({"id":id,"name":name,"kind":base["kind"],"level":level,"locations":roots,"count":count,"lastModifiedFile":latest,"latestMeaning":"仅按修改时间，非采用或验收依据","keywords":words,"modified":changed,"git":is_git,"ignored":ignored.contains(&id),"locked":locked.contains(&id),"missing":missing,"hasMissingRefs":holes||lost>0}));
            if !ignored.contains(&id) && !locked.contains(&id) && !missing && !is_git
                && !uncertain && !holes && roots.len() == 1
            {
                let Some((parent, _)) = roots[0].rsplit_once('/') else { continue };
                let mut path = Some(parent);
                let mut in_repo = false;
                while let Some(dir) = path {
                    if locations.get(dir).is_some_and(|p| p["gitMarker"] == true || p["git"].is_string()) {
                        in_repo = true;
                        break;
                    }
                    path = dir.rsplit_once('/').map(|(up, _)| up);
                }
                let key = family(name);
                if !in_repo && key.chars().count() >= 2 {
                    families.entry((parent.to_owned(), txt(base, "kind").to_owned(), key))
                        .or_default().push(id)
                }
            }
        }
        let mut shared = vec![];
        for (hash, rows) in identical {
            let ids: BTreeSet<_> = rows.iter().map(|(id, _, _)| id.clone()).collect();
            if ids.len() < 2 {
                continue;
            }
            shared.push(json!({"projects":ids,"paths":rows.iter().map(|(_,p,_)|p).collect::<Vec<_>>(),"size":rows[0].2,"digest":hash}));
        }
        let mut suggestions = vec![];
        let mut truncated = false;
        'groups: for ((_, _, key), ids) in families {
            if ids.len() < 2 { continue }
            let mut bases = ids.iter().filter(|id| txt(&projects[*id], "name").trim().to_lowercase() == key);
            let Some(left) = bases.next() else { continue };
            if bases.next().is_some() { continue }
            for right in &ids {
                if left == right || rejected.contains(&pair(left, right)) { continue }
                if suggestions.len() == 300 {
                    truncated = true;
                    break 'groups;
                }
                suggestions.push(json!({"id":format!("{left}-{right}"),"left":left,"right":right,
                    "reason":"同一目录下有版本或副本标记，已分别保留。","level":"B"}));
            }
        }
        Self {
            projects,
            suggestions,
            truncated,
            shared,
            notes,
            locations,
        }
    }
    pub fn detail(&self, id: &str) -> R<V> {
        let project = self.projects.get(id).ok_or("未找到这个项目")?;
        let mut locations = vec![];
        let mut files = vec![];
        for path in names(&project["locations"]) {
            let mut entry = self.locations[&path].clone();
            let missing = entry["missing"] == true;
            for file in list(&entry["files"]) {
                let mut f = file.clone();
                let lost = missing || f["missing"] == true;
                f["missing"] = json!(lost);
                f["level"] = json!(if lost {
                    "C"
                } else if !txt(&f, "version").is_empty() {
                    "B"
                } else {
                    "A"
                });
                f["evidence"] = json!(if lost {
                    "本轮未见，保留上次位置。"
                } else if !txt(&f, "version").is_empty() {
                    "版本线索来自文件名，先后与验收均未确认。"
                } else {
                    "扫描时文件存在，未做内容或验收检查。"
                });
                files.push(f)
            }
            for r in list(&entry["missingRefs"]) {
                let s = r.as_str().unwrap_or_default();
                files.push(json!({"path":s,"name":s.rsplit('/').next().unwrap_or(s),"missing":true,"size":0,"modified":0,"version":"","level":"C","role":"引用缺件","evidence":"运行清单引用了本目录的模型，本次未找到。"}))
            }
            entry.as_object_mut().unwrap().remove("files");
            entry["missing"] = json!(missing);
            locations.push(entry);
        }
        files.sort_by(|a, b| {
            b["modified"]
                .as_u64()
                .cmp(&a["modified"].as_u64())
                .then(txt(a, "path").cmp(txt(b, "path")))
        });
        let notes = self
            .notes
            .iter()
            .filter(|v| v["project"] == id)
            .collect::<Vec<_>>();
        Ok(json!({"project":project,"history":files,"locations":locations,"notes":notes}))
    }
}
