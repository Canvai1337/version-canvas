//! 视频只以短期随机标识在当前 WebView 和本机处理器间传送。没有 TCP 端口或文件路径参数。
use super::{timing, Library};
use crate::{discovery, gitops::Res, lock, vault, App};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{mpsc, Mutex, OnceLock},
};
use tauri::{
    http::{Request, Response},
    State, UriSchemeResponder,
};
use uuid::Uuid;

const MAX_BLOCK: u64 = 1024 * 1024;
const CHANGED: &str = "原视频已变化、位置不可用或文件正在写入，请刷新版本。";
type Req = Request<Vec<u8>>;
type Reply = Response<Vec<u8>>;
#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    volume: u32,
    index: u64,
    length: u64,
    modified: u64,
}
fn stamp(file: &File) -> Res<Stamp> {
    let s = vault::info(file, false)?;
    let pair = |a: u32, b: u32| (a as u64) << 32 | b as u64;
    Ok(Stamp {
        volume: s.dwVolumeSerialNumber,
        index: pair(s.nFileIndexHigh, s.nFileIndexLow),
        length: pair(s.nFileSizeHigh, s.nFileSizeLow),
        modified: pair(
            s.ftLastWriteTime.dwHighDateTime,
            s.ftLastWriteTime.dwLowDateTime,
        ),
    })
}

// 只拼接容器头和元数据供 mp4parse 核对，直接越过 mdat，不把整段视频放进内存。
fn movie_header(f: &mut File, len: u64) -> Option<Vec<u8>> {
    const MAX_META: u64 = 16 * 1024 * 1024;
    let mut header = Vec::new();
    let mut pos = 0u64;
    for _ in 0..4096 {
        if pos == len {
            break;
        }
        f.seek(SeekFrom::Start(pos)).ok()?;
        let mut raw = [0u8; 8];
        f.read_exact(&mut raw).ok()?;
        let mut n = u64::from(u32::from_be_bytes(raw[..4].try_into().ok()?));
        let kind = &raw[4..];
        if pos == 0 && kind != b"ftyp" {
            return None;
        }
        if n == 0 {
            n = len.checked_sub(pos)?
        } else if n == 1 {
            let mut size = [0u8; 8];
            f.read_exact(&mut size).ok()?;
            n = u64::from_be_bytes(size);
            if n < 16 {
                return None;
            }
        }
        let end = pos.checked_add(n)?;
        if n < 8 || end > len || kind == b"moof" {
            return None;
        }
        if kind == b"ftyp" || kind == b"moov" {
            if n > MAX_META || header.len() as u64 + n > MAX_META {
                return None;
            }
            f.seek(SeekFrom::Start(pos)).ok()?;
            let start = header.len();
            header.resize(start + n as usize, 0);
            f.read_exact(&mut header[start..]).ok()?;
        }
        pos = end;
    }
    (pos == len && !header.is_empty()).then_some(header)
}
pub(super) struct Evidence {
    pub hash: String,
    pub info: Option<std::sync::Arc<timing::Timing>>,
    stamp: Stamp,
}
pub(super) fn evidence(root: &Path, relative: &str) -> Res<Evidence> {
    use sha2::{Digest, Sha256};
    if !relative.to_ascii_lowercase().ends_with(".mp4") {
        return Err("请选择 MP4 文件。".into());
    }
    let mut input = discovery::safe_file(root, relative)?;
    let before = stamp(&input)?;
    let mut hash = Sha256::new();
    let mut count = 0;
    let mut block = vec![0; MAX_BLOCK as usize];
    loop {
        let n = input.read(&mut block).map_err(|_| CHANGED)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > before.length {
            return Err(CHANGED.into());
        }
        hash.update(&block[..n])
    }
    if count != before.length {
        return Err(CHANGED.into());
    }
    let hash = hash
        .finalize()
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect::<String>();
    let info = timing::cached(&hash).or_else(|| {
        let meta = movie_header(&mut input, count)?;
        timing::record(&hash, &meta)
    });
    if before != stamp(&input)? || before != stamp(&discovery::safe_file(root, relative)?)? {
        return Err(CHANGED.into());
    }
    Ok(Evidence {
        hash,
        info,
        stamp: before,
    })
}
#[derive(Clone)]
struct Source {
    token: String,
    root: PathBuf,
    file: String,
    stamp: Stamp,
}
static SOURCES: Mutex<VecDeque<Source>> = Mutex::new(VecDeque::new());
impl Library {
    fn video_root(&self, project: &str, file: &str) -> Res<PathBuf> {
        if !crate::places::ACTIVE || !file.to_ascii_lowercase().ends_with(".mp4") {
            return Err(CHANGED.into());
        }
        self.member(project, file).map_err(|_| CHANGED)?;
        Ok(self.root.clone())
    }
}
#[tauri::command]
pub(crate) async fn open_stream(app: State<'_, App>, project: String, file: String) -> Res<Value> {
    let root = lock(app.library.as_ref().ok_or(CHANGED)?).video_root(&project, &file)?;
    let src_root = root.clone();
    let input = file.clone();
    let proof = tauri::async_runtime::spawn_blocking(move || evidence(&src_root, &input))
        .await
        .map_err(|_| CHANGED)??;
    let token = Uuid::new_v4().to_string();
    let mut sources = lock(&SOURCES);
    if sources.len() >= 12 {
        sources.pop_front();
    }
    sources.push_back(Source {
        token: token.clone(),
        root,
        file,
        stamp: proof.stamp,
    });
    Ok(
        json!({"token":token,"fingerprint":proof.hash,"timing":proof.info,"size":proof.stamp.length}),
    )
}
#[tauri::command]
pub(crate) fn release_stream(token: String) {
    lock(&SOURCES).retain(|s| s.token != token);
}
pub(crate) fn clear() {
    lock(&SOURCES).clear()
}

fn range(field: &str, len: u64) -> Option<(u64, u64)> {
    let (first, last) = field.strip_prefix("bytes=")?.split_once('-')?;
    if len == 0
        || last.contains('-')
        || ![first, last]
            .iter()
            .all(|part| part.bytes().all(|v| v.is_ascii_digit()))
    {
        return None;
    }
    let (start, end) = if first.is_empty() {
        let suffix = last.parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        (len.saturating_sub(suffix), len - 1)
    } else {
        let start = first.parse::<u64>().ok()?;
        let end = if last.is_empty() {
            len - 1
        } else {
            last.parse::<u64>().ok()?.min(len - 1)
        };
        (start, end)
    };
    if start >= len || end < start {
        return None;
    }
    Some((start, end.min(start.saturating_add(MAX_BLOCK - 1))))
}
fn response(
    req: &Req,
    code: u16,
    bytes: Vec<u8>,
    position: Option<String>,
    full: Option<u64>,
) -> Reply {
    let origin = match req.headers().get("origin").and_then(|s| s.to_str().ok()) {
        Some("https://tauri.localhost") => "https://tauri.localhost",
        _ => "http://tauri.localhost",
    };
    let mut res = Response::builder()
        .status(code)
        .header("Access-Control-Allow-Origin", origin)
        .header("Access-Control-Allow-Methods", "GET, HEAD")
        .header("Access-Control-Allow-Headers", "Range")
        .header(
            "Access-Control-Expose-Headers",
            "Content-Range, Content-Length, Accept-Ranges",
        )
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Accept-Ranges", "bytes")
        .header("Content-Type", "video/mp4")
        .header("Content-Length", full.unwrap_or(bytes.len() as u64));
    if let Some(value) = position {
        res = res.header("Content-Range", value);
    }
    res.body(bytes).expect("fixed response headers")
}
fn read_chunk(req: &Req, source: &Source) -> Res<Reply> {
    let mut input = discovery::safe_file(&source.root, &source.file)?;
    if source.stamp != stamp(&input)? {
        return Err(CHANGED.into());
    }
    let n = source.stamp.length;
    if req.method() == "HEAD" {
        return Ok(response(req, 200, vec![], None, Some(n)));
    }
    let Some((a, b)) = req
        .headers()
        .get("range")
        .and_then(|s| s.to_str().ok())
        .and_then(|v| range(v, n))
    else {
        return Ok(response(
            req,
            416,
            vec![],
            Some(format!("bytes */{n}")),
            None,
        ));
    };
    let mut bytes = vec![0; (b - a + 1) as usize];
    input
        .seek(SeekFrom::Start(a))
        .and_then(|_| input.read_exact(&mut bytes))
        .map_err(|_| CHANGED)?;
    if source.stamp != stamp(&input)? {
        return Err(CHANGED.into());
    }
    Ok(response(
        req,
        206,
        bytes,
        Some(format!("bytes {a}-{b}/{n}")),
        None,
    ))
}
fn serve(req: &Req) -> Reply {
    if !matches!(req.method().as_str(), "GET" | "HEAD" | "OPTIONS")
        || req.uri().query().is_some()
        || req
            .headers()
            .get("origin")
            .is_some_and(|o| o != "http://tauri.localhost" && o != "https://tauri.localhost")
    {
        return response(req, 403, vec![], None, None);
    }
    let token = req.uri().path().strip_prefix('/').unwrap_or_default();
    let source = lock(&SOURCES).iter().find(|s| s.token == token).cloned();
    let Some(source) = source else {
        return response(req, 404, vec![], None, None);
    };
    if req.method() == "OPTIONS" {
        let preflight = req
            .headers()
            .get("access-control-request-method")
            .is_some_and(|v| v == "GET" || v == "HEAD")
            && req
                .headers()
                .get("access-control-request-headers")
                .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"range"));
        return response(req, if preflight { 204 } else { 403 }, vec![], None, None);
    }
    read_chunk(req, &source).unwrap_or_else(|_| response(req, 410, vec![], None, None))
}
pub(crate) fn dispatch(label: &str, req: Req, responder: UriSchemeResponder) {
    if label != "main" {
        responder.respond(response(&req, 403, vec![], None, None));
        return;
    }
    static QUEUE: OnceLock<mpsc::SyncSender<(Req, UriSchemeResponder)>> = OnceLock::new();
    let send = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<(Req, UriSchemeResponder)>(12);
        std::thread::spawn(move || {
            while let Ok((req, reply)) = rx.recv() {
                reply.respond(serve(&req))
            }
        });
        tx
    });
    if let Err(mpsc::TrySendError::Full((q, r)) | mpsc::TrySendError::Disconnected((q, r))) =
        send.try_send((req, responder))
    {
        r.respond(response(&q, 503, vec![], None, None))
    }
}
#[cfg(test)]
#[path = "../../../.code/stream_tests.rs"]
mod tests;
