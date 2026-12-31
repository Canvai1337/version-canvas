//! 签名清单与单文件载荷。清单本身来自不可信传输，不从它取公钥、URL、输出路径或执行参数。
use super::*;
use crate::vault;
use ring::signature;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};
use url::Url;
use uuid::Uuid;

const PRODUCT: &str = "Canvai1337/version-canvas";
const PLATFORM: &str = "windows-x64";
const ENTRY: &str = "version-canvas.exe";
const CHUNK: usize = 128 * 1024;
const MAX_EXE: u64 = 128 * 1024 * 1024;
const LIMIT: u64 = 32768;
const INVALID: &str = "签名校验失败。请重新检查更新。";
const BROKEN: &str = "更新包损坏或与清单不符，未替换程序。";
const UNSAFE: &str = "更新包不属于本版本或包含不允许的文件。";
const NETWORK: &str = "无法下载更新。请检查网络后重试。";
const DISK: &str = "无法写入暂存区。请检查可用空间、权限或文件占用。";
const UNAVAILABLE: &str = "本构建没有启用可信安装。";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub product: String,
    pub generation: u32,
    pub channel: String,
    pub platform: String,
    pub version: String,
    pub package: String,
    pub size: u64,
    pub sha256: String,
    pub exe_size: u64,
    pub exe_sha256: String,
}
pub(super) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, v| {
            write!(out, "{v:02x}").unwrap();
            out
        })
}
fn parse<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 || !s.is_ascii() {
        return None;
    }
    let mut buf = [0; N];
    for (i, b) in buf.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(buf)
}
pub(super) fn key() -> Option<[u8; 32]> {
    // 正式信任根须独立审定。非 lab 不读取环境变量、可写目录或同一发布页上的密钥。
    #[cfg(feature = "lab")]
    {
        parse(&std::env::var("VC_LAB_PUBLIC").ok()?)
    }
    #[cfg(not(feature = "lab"))]
    {
        // 只有经单独核对的正式公钥可以写入此常量，不提供运行时替换入口。
        const OFFICIAL_KEY: Option<[u8; 32]> = None;
        if crate::places::PUBLIC {
            OFFICIAL_KEY
        } else {
            None
        }
    }
}
pub(super) fn eligible(c: &Candidate) -> Res<()> {
    let version = semver::Version::parse(&c.version).map_err(|_| UNSAFE)?;
    let current = semver::Version::parse(VERSION).map_err(|_| UNSAFE)?;
    let base = stem(CHANNEL, &c.version);
    if !cfg!(all(target_os = "windows", target_arch = "x86_64"))
        || version <= current
        || !version.build.is_empty()
        || c.version.len() > 64
        || !matches!(CHANNEL, "dev" | "stable")
        || (CHANNEL == "stable" && !version.pre.is_empty())
        || (CHANNEL == "dev"
            && !version
                .pre
                .as_str()
                .strip_prefix("dev.")
                .is_some_and(|n| n.parse::<u32>().is_ok()))
        || !(1..=MAX_PACKAGE).contains(&c.size)
        || c.package != format!("{base}.zip")
        || c.manifest != format!("{base}.json")
        || c.tag.strip_prefix(['v', 'V']).unwrap_or(&c.tag) != c.version
    {
        return Err(UNSAFE.into());
    }
    Ok(())
}
pub(super) fn verify(raw: &[u8], c: &Candidate, public: &[u8]) -> Res<Manifest> {
    eligible(c)?;
    if raw.len() as u64 > LIMIT {
        return Err(INVALID.into());
    }
    let e: Envelope = serde_json::from_slice(raw).map_err(|_| INVALID)?;
    let sig = parse::<64>(&e.signature).ok_or(INVALID)?;
    signature::UnparsedPublicKey::new(&signature::ED25519, public)
        .verify(e.payload.as_bytes(), &sig)
        .map_err(|_| INVALID)?;
    let m: Manifest = serde_json::from_str(&e.payload).map_err(|_| INVALID)?;
    if m.product != PRODUCT
        || m.generation != 2
        || m.channel != CHANNEL
        || m.platform != PLATFORM
        || m.version != c.version
        || m.package != c.package
        || m.size != c.size
        || !(1..=MAX_EXE).contains(&m.exe_size)
        || parse::<32>(&m.sha256).is_none()
        || parse::<32>(&m.exe_sha256).is_none()
    {
        return Err(UNSAFE.into());
    }
    Ok(m)
}
fn redirect(dest: &str) -> bool {
    Url::parse(dest).is_ok_and(|u| {
        u.scheme() == "https"
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
            && u.fragment().is_none()
            && matches!(
                u.host_str(),
                Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
            )
    })
}
fn asset(c: &Candidate, name: &str, limit: u64) -> Res<Box<dyn Read>> {
    eligible(c)?;
    if name != c.package && name != c.manifest {
        return Err(UNSAFE.into());
    }
    #[cfg(feature = "lab")]
    if crate::lab::fixtures() {
        return crate::lab::asset(name);
    }
    let http = agent(if limit <= LIMIT { 25 } else { 180 });
    let mut url = format!("{REPO}/releases/download/{}/{name}", c.tag);
    for _ in 0..=3 {
        let res = http
            .get(&url)
            .header("Accept", "application/octet-stream")
            .call()
            .map_err(|_| NETWORK)?;
        let header = |k: &str| res.headers().get(k)?.to_str().ok();
        match res.status().as_u16() {
            301 | 302 | 303 | 307 | 308 => {
                let to = header("location").ok_or(UNSAFE)?;
                if !redirect(to) {
                    return Err(UNSAFE.into());
                }
                url = to.to_owned();
            }
            200 => {
                let ty = header("content-type")
                    .unwrap_or("")
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim();
                if !matches!(
                    ty,
                    "application/octet-stream"
                        | "application/zip"
                        | "application/x-zip-compressed"
                        | "application/json"
                        | "text/plain"
                ) || (name == c.package && matches!(ty, "application/json" | "text/plain"))
                    || header("content-length")
                        .is_some_and(|v| v.parse::<u64>().map_or(true, |n| n > limit))
                {
                    return Err(UNSAFE.into());
                }
                return Ok(Box::new(res.into_body().into_reader()));
            }
            403 | 429 => return Err("GitHub 暂时限制了下载频率，请稍后重试。".into()),
            _ => return Err(NETWORK.into()),
        }
    }
    Err(UNSAFE.into())
}
fn signed(c: &Candidate) -> Res<(Vec<u8>, Manifest)> {
    let public = key().ok_or(UNAVAILABLE)?;
    let mut bytes = vec![];
    asset(c, &c.manifest, LIMIT)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| NETWORK)?;
    let m = verify(&bytes, c, &public)?;
    Ok((bytes, m))
}
pub(super) fn check_signature(c: &Candidate) -> Result<(), Failure> {
    signed(c).map(|_| ()).map_err(|why| match why.as_str() {
        NETWORK => Failure::Offline,
        INVALID | UNSAFE => Failure::Signature,
        _ => Failure::Invalid,
    })
}
pub(super) fn space(available: u64, zip: u64, exe: u64) -> Res<()> {
    if zip
        .checked_add(exe)
        .and_then(|n| n.checked_add(64 * 1024 * 1024))
        .is_none_or(|n| n > available)
    {
        return Err("磁盘可用空间不足，已暂停更新。".into());
    }
    Ok(())
}
fn transfer(
    mut src: impl Read,
    mut dst: impl Write,
    limit: u64,
    check: &mut impl FnMut(u64) -> Res<()>,
) -> Res<String> {
    let mut buf = vec![0; CHUNK];
    let mut hash = Sha256::new();
    let mut copied = 0u64;
    loop {
        check(copied)?;
        let n = src.read(&mut buf).map_err(|_| BROKEN)?;
        if n == 0 {
            break;
        }
        copied = copied.checked_add(n as u64).ok_or(BROKEN)?;
        if copied > limit {
            return Err(BROKEN.into());
        }
        hash.update(&buf[..n]);
        dst.write_all(&buf[..n]).map_err(|_| DISK)?;
    }
    if copied != limit {
        return Err(BROKEN.into());
    }
    Ok(hex(&hash.finalize()))
}
pub(super) fn digest_file(path: &Path, size: u64, expected: &str) -> Res<File> {
    let mut f = vault::file(path)?;
    let actual = transfer(&mut f, std::io::sink(), size, &mut |_| Ok(()))?;
    if actual != expected {
        return Err(BROKEN.into());
    }
    f.rewind().map_err(|_| BROKEN)?;
    Ok(f)
}

// 只接收约定的普通单文件 ZIP。限定中央目录、局部文件名与实际输出上限。
// 不使用归档中的任何名称拼接目标路径，不还原权限、链接、流或额外内容。
fn extract(
    mut file: impl Read + Seek,
    out: &Manifest,
    dst: impl Write,
    poll: &mut impl FnMut() -> Res<()>,
) -> Res<()> {
    let mut tail = [0u8; 22];
    let pos = file.seek(SeekFrom::End(-22)).map_err(|_| BROKEN)?;
    file.read_exact(&mut tail).map_err(|_| BROKEN)?;
    if &tail[..12] != b"PK\x05\x06\0\0\0\0\x01\0\x01\0"
        || tail[20..] != [0, 0]
        || pos + 22 != out.size
        || u32::from_le_bytes(tail[12..16].try_into().unwrap()) > 4096
    {
        return Err(UNSAFE.into());
    }
    file.rewind().map_err(|_| BROKEN)?;
    let mut header = [0u8; 30];
    file.read_exact(&mut header).map_err(|_| BROKEN)?;
    let mut local = [0u8; ENTRY.len()];
    file.read_exact(&mut local).map_err(|_| BROKEN)?;
    if &header[..4] != b"PK\x03\x04"
        || u16::from_le_bytes([header[26], header[27]]) as usize != ENTRY.len()
        || local != ENTRY.as_bytes()
    {
        return Err(UNSAFE.into());
    }
    file.rewind().map_err(|_| BROKEN)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| BROKEN)?;
    if zip.len() != 1 || zip.offset() != 0 {
        return Err(UNSAFE.into());
    }
    let entry = zip.by_index(0).map_err(|_| BROKEN)?;
    if entry.name_raw() != ENTRY.as_bytes()
        || !entry.is_file()
        || entry.is_symlink()
        || entry.encrypted()
        || entry.size() != out.exe_size
        || entry.size() > MAX_EXE
        || entry
            .unix_mode()
            .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
        || entry.external_attributes() & 0x410 != 0
        || !matches!(
            entry.compression(),
            zip::CompressionMethod::Deflated | zip::CompressionMethod::Stored
        )
    {
        return Err(UNSAFE.into());
    }
    let digest = transfer(entry, dst, out.exe_size, &mut |_| poll())?;
    if digest != out.exe_sha256 {
        return Err(BROKEN.into());
    }
    Ok(())
}
pub(super) const STAGES: &str = "更新暂存";
pub(super) const PAYLOAD: &str = "程序.bin";
pub(super) const PROOF: &str = "签名.json";
pub(super) fn stage(
    dir: &Path,
    c: &Candidate,
    progress: &mut impl FnMut(u64) -> Res<()>,
) -> Res<Uuid> {
    progress(0)?;
    let (raw, manifest) = signed(c)?;
    progress(0)?;
    let mut pins = vault::Tree::new(dir)?;
    space(vault::free(dir)?, manifest.size, manifest.exe_size)?;
    pins.descend(STAGES, true)?;
    let id = Uuid::new_v4();
    let work = dir.join(STAGES).join(id.to_string());
    fs::create_dir(&work).map_err(|_| DISK)?;
    pins.descend(&id.to_string(), false)?;
    let write = |name: &str| File::create_new(work.join(name)).map_err(|_| DISK.to_string());
    let mut proof = write(PROOF)?;
    proof
        .write_all(&raw)
        .and_then(|_| proof.sync_all())
        .map_err(|_| DISK)?;
    drop(proof);
    let mut zip = write("下载.zip")?;
    let digest = transfer(asset(c, &c.package, c.size)?, &mut zip, c.size, progress)?;
    if digest != manifest.sha256 {
        return Err(BROKEN.into());
    }
    zip.sync_all().map_err(|_| DISK)?;
    drop(zip);
    let file = digest_file(&work.join("下载.zip"), manifest.size, &manifest.sha256)?;
    let mut out = write(PAYLOAD)?;
    extract(file, &manifest, &mut out, &mut || progress(c.size))?;
    out.sync_all().map_err(|_| DISK)?;
    drop(out);
    digest_file(&work.join(PAYLOAD), manifest.exe_size, &manifest.exe_sha256)?;
    progress(c.size)?;
    Ok(id)
}

#[cfg(test)]
#[path = "../../../.code/package_tests.rs"]
mod tests;
