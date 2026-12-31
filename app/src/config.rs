//! 运行时可用的备份策略和磁盘原文分开。读不到、读坏或被其他程序更新时只读。
use crate::{gitops::Res, trial, vault, Settings};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, ReplaceFileW, MOVEFILE_WRITE_THROUGH};

const BAD: &str = "本机备份设置无法读取，已保留原文件。请核对设置.json 后重启。";
const STALE: &str = "本机备份设置被其他程序修改。请重启并核对，未写入。";
const IO: &str = "备份设置未保存。请检查文件占用、目录权限和磁盘空间。";
const LIMIT: u64 = 4 * 1024 * 1024;
type Stamp = Option<[u8; 32]>;
#[derive(Default)]
pub struct Config {
    pub current: Settings,
    pub warning: Option<String>,
    stamp: Stamp,
}
fn read(file: &Path) -> Res<(Value, Settings, Stamp)> {
    if matches!(file.symlink_metadata(),Err(ref e) if e.kind()==std::io::ErrorKind::NotFound) {
        return Ok((json!({}), Settings::default(), None));
    }
    let mut raw = vec![];
    vault::file(file)
        .map_err(|_| BAD)?
        .take(LIMIT + 1)
        .read_to_end(&mut raw)
        .map_err(|_| BAD)?;
    if raw.len() as u64 > LIMIT {
        return Err(BAD.into());
    }
    let text = raw.strip_prefix(&[239, 187, 191]).unwrap_or(&raw);
    let parsed = serde_json::from_slice::<Settings>(text).map_err(|_| BAD)?;
    let doc = serde_json::from_slice::<Value>(text).map_err(|_| BAD)?;
    if !doc.is_object() {
        return Err(BAD.into());
    }
    Ok((doc, parsed, Some(Sha256::digest(&raw).into())))
}
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn publish(file: &Path, part: &Path, stamp: Stamp) -> Res<Option<PathBuf>> {
    if read(file)?.2 != stamp {
        return Err(STALE.into());
    }
    let (from, to) = (wide(part), wide(file));
    if stamp.is_none() {
        // SAFETY: 路径有效且以 NUL 结尾。没有 REPLACE_EXISTING，不覆盖并发创建的配置。
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
            return Err(IO.into());
        }
        return Ok(None);
    }
    let data = file.parent().ok_or(IO)?.join(trial::DATA);
    let mut pins = vault::Tree::new(&data)?;
    pins.descend("设置历史", true)?;
    let old = data.join("设置历史").join(format!(
        "{}-{}.json",
        crate::safety::now(),
        uuid::Uuid::new_v4()
    ));
    // SAFETY: 替换和保留上一份配置由系统在同一卷内完成，不借用固定的 .new 文件。
    if unsafe {
        ReplaceFileW(
            to.as_ptr(),
            from.as_ptr(),
            wide(&old).as_ptr(),
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    } == 0
    {
        return Err(IO.into());
    }
    Ok(Some(old))
}
impl Config {
    pub fn automatic(&mut self, home: &Path) -> Settings {
        if !self.current.auto.is_empty() && self.warning.is_none() {
            match read(&home.join("设置.json")) {
                Ok((_, _, stamp)) if stamp == self.stamp => (),
                Ok(_) => self.warning = Some(STALE.into()),
                Err(e) => self.warning = Some(e),
            }
        }
        if self.warning.is_some() {
            Settings::default()
        } else {
            self.current.clone()
        }
    }
    #[cfg(test)]
    pub fn for_test(current: Settings) -> Self {
        Self {
            current,
            ..Default::default()
        }
    }
    pub fn open(home: &Path) -> Self {
        match read(&home.join("设置.json")) {
            Ok((_, mut current, stamp)) => {
                let root = home.join(trial::ZONE);
                current
                    .auto
                    .retain(|p| trial::validate(&root, Path::new(p)).is_ok());
                current.dir.clear();
                current.copied.clear();
                Self {
                    current,
                    stamp,
                    warning: None,
                }
            }
            Err(e) => Self {
                warning: Some(e),
                ..Self::default()
            },
        }
    }
    pub fn change(&mut self, home: &Path, f: impl FnOnce(&mut Settings)) -> Res<()> {
        if let Some(error) = &self.warning {
            return Err(error.clone());
        }
        let result = self.write(home, f);
        if let Err(why) = &result {
            if why == BAD || why == STALE {
                self.warning = Some(why.clone());
            }
        }
        result
    }
    fn write(&mut self, home: &Path, f: impl FnOnce(&mut Settings)) -> Res<()> {
        let _pin = vault::Tree::new(home)?;
        let file = home.join("设置.json");
        let (mut doc, stored, stamp) = read(&file)?;
        if self.stamp != stamp {
            return Err(STALE.into());
        }
        let mut next = self.current.clone();
        f(&mut next);
        // 仅写这次更改的字段，未挂载位置、旧复制记录和未识别字段仍保留。
        if next.auto != self.current.auto {
            let mut enabled = stored.auto;
            for p in self.current.auto.difference(&next.auto) {
                enabled.remove(p);
            }
            enabled.extend(next.auto.difference(&self.current.auto).cloned());
            doc["auto"] = json!(enabled)
        }
        if next.dir != self.current.dir {
            doc["dir"] = json!(next.dir)
        }
        if next.copied != self.current.copied {
            doc["copied"] = json!(next.copied)
        }
        let bytes = serde_json::to_vec_pretty(&doc).map_err(|_| IO)?;
        if bytes.len() as u64 > LIMIT {
            return Err(IO.into());
        }
        let part = home.join(format!(".settings-{}.part", uuid::Uuid::new_v4()));
        let mut out = File::create_new(&part).map_err(|_| IO)?;
        out.write_all(&bytes)
            .and_then(|_| out.sync_all())
            .map_err(|_| IO)?;
        drop(out);
        if let Some(old) = publish(&file, &part, stamp)? {
            if read(&old).map(|r| r.2).ok() != Some(stamp) {
                return Err("设置更新时发生冲突，变动原文保留在设置历史中，请核对后重启。".into());
            }
        }
        let new_stamp = Some(Sha256::digest(bytes).into());
        if read(&file)?.2 != new_stamp {
            return Err(STALE.into());
        }
        self.stamp = new_stamp;
        self.current = next;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../.code/config_tests.rs"]
mod tests;
