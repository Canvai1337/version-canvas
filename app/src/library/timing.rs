//! 从单路、非分片 MP4 样本表取得呈现时间。无法证明时不输出估算帧号。
use crate::lock;
use mp4parse::{TimeOffsetVersion, TrackType};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

const MAX_FRAMES: usize = 120_000;
const MAX_CACHED: usize = 8;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Timing {
    pub duration: f64,
    pub has_audio: bool,
    pub frame_count: usize,
    pub fps: Option<f64>,
    pub vfr: bool,
    pub width: u32,
    pub height: u32,
    pub frame_times: Vec<f64>,
}
impl Timing {
    pub fn frame(&self, time: f64) -> Option<usize> {
        if time < 0.0 || time >= self.duration || !time.is_finite() {
            return None;
        }
        self.frame_times
            .partition_point(|t| *t <= time + 0.000001)
            .checked_sub(1)
    }
}
type Entry = (String, Arc<Timing>);
static RECENT: Mutex<VecDeque<Entry>> = Mutex::new(VecDeque::new());
pub(super) fn cached(fingerprint: &str) -> Option<Arc<Timing>> {
    lock(&RECENT)
        .iter()
        .find(|(id, _)| id == fingerprint)
        .map(|(_, t)| t.clone())
}
pub(super) fn fingerprint(raw: &[u8]) -> String {
    Sha256::digest(raw)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
pub(super) fn measure(raw: &[u8]) -> Option<Entry> {
    let hash = fingerprint(raw);
    if let Some(previous) = cached(&hash) {
        return Some((hash, previous));
    }
    let info = record(&hash, raw)?;
    Some((hash, info))
}
pub(super) fn record(hash: &str, raw: &[u8]) -> Option<Arc<Timing>> {
    let info = Arc::new(parse(raw)?);
    let mut cache = lock(&RECENT);
    if cache.len() >= MAX_CACHED {
        cache.pop_front();
    }
    cache.push_back((hash.to_owned(), info.clone()));
    Some(info)
}
fn parse(mut raw: &[u8]) -> Option<Timing> {
    if raw.get(4..8)? != b"ftyp" {
        return None;
    }
    let movie = mp4parse::read_mp4(&mut raw).ok()?;
    if movie.mvex.is_some() || !movie.psshs.is_empty() {
        return None;
    }
    let mut videos = movie
        .tracks
        .iter()
        .filter(|t| t.track_type == TrackType::Video);
    let v = videos.next()?;
    if videos.next().is_some()
        || v.looped == Some(true)
        || v.empty_duration.as_ref().is_some_and(|d| d.0 > 0)
    {
        return None;
    }
    let clock = v.timescale.as_ref()?.0;
    if clock == 0 {
        return None;
    }
    let header = v.tkhd.as_ref()?;
    let mut offsets = vec![];
    if let Some(ref ctts) = v.ctts {
        for entry in ctts.samples.iter() {
            let n = offsets.len().checked_add(entry.sample_count as usize)?;
            if n > MAX_FRAMES {
                return None;
            }
            let offset = match entry.time_offset {
                TimeOffsetVersion::Version0(n) => i64::from(n),
                TimeOffsetVersion::Version1(n) => i64::from(n),
            };
            offsets.resize(n, offset)
        }
    }
    let origin = i64::try_from(v.media_time.as_ref().map_or(0, |t| t.0)).ok()?;
    let mut ticks = vec![];
    let mut decode = 0i64;
    for row in v.stts.as_ref()?.samples.iter() {
        if row.sample_delta == 0 || ticks.len().checked_add(row.sample_count as usize)? > MAX_FRAMES
        {
            return None;
        }
        for _ in 0..row.sample_count {
            let offset = if v.ctts.is_some() {
                *offsets.get(ticks.len())?
            } else {
                0
            };
            ticks.push(decode.checked_add(offset)?.checked_sub(origin)?);
            decode = decode.checked_add(i64::from(row.sample_delta))?;
        }
    }
    if v.ctts.is_some() && offsets.len() != ticks.len() {
        return None;
    }
    let samples = v.stsz.as_ref()?;
    if samples.sample_size == 0 && samples.sample_sizes.len() != ticks.len() {
        return None;
    }
    let duration = if let Some(ref d) = v.edited_duration {
        d.0 as f64 / movie.timescale.as_ref()?.0 as f64
    } else {
        decode as f64 / clock as f64
    };
    let (frame_times, fps) = present(ticks, clock, duration)?;
    Some(Timing {
        duration,
        has_audio: movie
            .tracks
            .iter()
            .any(|t| t.track_type == TrackType::Audio),
        frame_count: frame_times.len(),
        vfr: fps.is_none(),
        fps,
        frame_times,
        width: header.width >> 16,
        height: header.height >> 16,
    })
}
fn present(mut ticks: Vec<i64>, clock: u64, duration: f64) -> Option<(Vec<f64>, Option<f64>)> {
    if clock == 0
        || ticks.len() < 2
        || ticks.len() > MAX_FRAMES
        || !duration.is_finite()
        || !(0.0..=86400.0).contains(&duration)
    {
        return None;
    }
    ticks.sort_unstable();
    if ticks[0] != 0
        || ticks.windows(2).any(|p| p[0] >= p[1])
        || *ticks.last()? as f64 / clock as f64 >= duration
    {
        return None;
    }
    let step = ticks[1];
    let fps = ticks
        .windows(2)
        .all(|p| p[1] - p[0] == step)
        .then_some(clock as f64 / step as f64);
    Some((
        ticks.into_iter().map(|n| n as f64 / clock as f64).collect(),
        fps,
    ))
}
#[cfg(test)]
#[path = "../../../.code/timing_tests.rs"]
mod tests;
