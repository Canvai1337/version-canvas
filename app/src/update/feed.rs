//! GitHub 只负责发现候选。这里的字段都不构成安装授权。
use super::*;
use semver::Version;
use std::io::Read;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

pub(super) const REPO: &str = "https://github.com/Canvai1337/version-canvas";
const LIST: &str = "https://api.github.com/repos/Canvai1337/version-canvas/releases?per_page=100";
pub(super) const MAX_PACKAGE: u64 = 96 * 1024 * 1024;
const MAX_FEED: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Failure {
    Offline,
    Timeout,
    Limited(u64),
    Invalid,
    Ambiguous,
    Signature,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Candidate {
    pub version: String,
    pub tag: String,
    pub size: u64,
    pub published: String,
    pub notes: String,
    pub package: String,
    pub manifest: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "candidate", rename_all = "camelCase")]
pub(super) enum Outcome {
    Empty,
    NoPackage,
    Latest,
    Available(Candidate),
}

pub(super) fn stem(channel: &str, version: &str) -> String {
    format!("version-canvas-g2-{channel}-v{version}-windows-x64")
}
fn matching(release: &V, channel: &str) -> Option<(Version, Candidate)> {
    let tag = release["tag_name"].as_str()?;
    let value = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    if value.len() > 64 {
        return None;
    }
    let ver = Version::parse(value).ok()?;
    let dev = channel == "dev";
    if !matches!(channel, "stable" | "dev")
        || !ver.build.is_empty()
        || release["draft"] != false
        || release["prerelease"] != dev
        || if dev {
            !ver.pre
                .as_str()
                .strip_prefix("dev.")
                .is_some_and(|id| id.parse::<u32>().is_ok())
        } else {
            !ver.pre.is_empty()
        }
        || release["html_url"] != format!("{REPO}/releases/tag/{tag}")
    {
        return None;
    }
    let assets = release["assets"].as_array()?;
    let stem = stem(channel, value);
    let asset = |extension: &str, max: u64| -> Option<(String, u64)> {
        let name = format!("{stem}.{extension}");
        let mut found = assets.iter().filter(|a| {
            a["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(&name))
        });
        let a = found.next()?;
        let size = a["size"].as_u64()?;
        if found.next().is_some()
            || a["name"] != name
            || a["state"] != "uploaded"
            || !(1..=max).contains(&size)
            || a["browser_download_url"] != format!("{REPO}/releases/download/{tag}/{name}")
        {
            return None;
        }
        Some((name, size))
    };
    let (package, size) = asset("zip", MAX_PACKAGE)?;
    let (manifest, _) = asset("json", 32768)?;
    let published = release["published_at"].as_str()?;
    if published.len() != 20
        || !published.ends_with('Z')
        || !published
            .bytes()
            .all(|b| b.is_ascii_digit() || b"-TZ:".contains(&b))
    {
        return None;
    }
    let notes = release["body"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| {
            *c == '\n'
                || !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(600)
        .collect();
    Some((
        ver,
        Candidate {
            version: value.into(),
            tag: tag.into(),
            size,
            notes,
            published: published.into(),
            package,
            manifest,
        },
    ))
}

pub(super) fn decode(data: &[u8], channel: &str, own: &str) -> Result<Outcome, Failure> {
    let current = Version::parse(own).map_err(|_| Failure::Invalid)?;
    let list: Vec<V> = serde_json::from_slice(data).map_err(|_| Failure::Invalid)?;
    if list.is_empty() {
        return Ok(Outcome::Empty);
    }
    let mut versions = std::collections::BTreeMap::new();
    for (ver, candidate) in list.iter().filter_map(|r| matching(r, channel)) {
        if versions.insert(ver, candidate).is_some() {
            return Err(Failure::Ambiguous);
        }
    }
    Ok(match versions.pop_last() {
        None => Outcome::NoPackage,
        Some((v, _)) if v <= current => Outcome::Latest,
        Some((_, c)) => Outcome::Available(c),
    })
}

pub(super) fn agent(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent("Version-Canvas-Updater")
        .timeout_global(Some(Duration::from_secs(seconds)))
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_per_read(Some(Duration::from_secs(15)))
        .build()
        .into()
}
pub(super) fn http_status(code: u16, retry: Option<u64>) -> Result<(), Failure> {
    match code {
        200 => Ok(()),
        403 | 429 => Err(Failure::Limited(retry.unwrap_or(3600).clamp(60, 86400))),
        408 | 504 => Err(Failure::Timeout),
        500..=599 => Err(Failure::Offline),
        _ => Err(Failure::Invalid),
    }
}
pub(super) fn net_error(error: ureq::Error) -> Failure {
    match error {
        ureq::Error::Timeout(_) => Failure::Timeout,
        _ => Failure::Offline,
    }
}
pub(super) fn check() -> Result<Outcome, Failure> {
    #[cfg(feature = "lab")]
    if crate::lab::fixtures() {
        let bytes = crate::lab::feed().map_err(|_| Failure::Offline)?;
        return decode(&bytes, CHANNEL, VERSION);
    }
    let response = agent(25)
        .get(LIST)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(net_error)?;
    let header = |key: &str| {
        response
            .headers()
            .get(key)?
            .to_str()
            .ok()?
            .parse::<u64>()
            .ok()
    };
    http_status(
        response.status().as_u16(),
        header("retry-after")
            .or_else(|| header("x-ratelimit-reset").map(|n| n.saturating_sub(now()))),
    )?;
    let mut bytes = vec![];
    response
        .into_body()
        .into_reader()
        .take(MAX_FEED + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::TimedOut {
                Failure::Timeout
            } else {
                Failure::Offline
            }
        })?;
    if bytes.len() > MAX_FEED as usize {
        return Err(Failure::Invalid);
    }
    decode(&bytes, CHANNEL, VERSION)
}
