//! 隔离试用的内容对象库。对象在同卷原位续传，通过哈希校验后无覆盖发布。
//! 调用方持有试用包内的写锁并落版本清单。这个模块不修改来源、不清理旧对象。
use crate::{discovery, gitops::Res, managed};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Component, Path, PathBuf, Prefix},
};
use uuid::Uuid;
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetFileInformationByHandle, MoveFileExW, BY_HANDLE_FILE_INFORMATION,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
    FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_UNPINNED,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, MOVEFILE_WRITE_THROUGH,
};

const LABEL: &str = ".canvas-vault-id";
const CHUNK: usize = 256 * 1024;
// 残片和成品原位改名，载荷只占一份。另留目录和清单的空间。
pub const OVERHEAD: u64 = 1024 * 1024;
const REJECT: u32 = FILE_ATTRIBUTE_OFFLINE
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
    | FILE_ATTRIBUTE_RECALL_ON_OPEN
    | FILE_ATTRIBUTE_REPARSE_POINT
    | FILE_ATTRIBUTE_UNPINNED;
const DIR: &str = "目录不可用、离线或经过链接，未写入。";
const FILE: &str = "文件缺失、被占用或不是普通本地文件。";
const ID: &str = "备份库或卷身份已变化，停止读写，请重新核对原位置。";
const DAMAGE: &str = "副本大小或内容校验失败，已保留原有文件。";
const PART: &str = "已有续传片段和目标内容不一致，已保留片段，未覆盖。";
const CHANGE: &str = "源文件已发生变化，需重新盘点。";
const SPACE: &str = "卷可用空间不足或无法核对，已停止新增写入。";
const IO: &str = "复制未完成，保留现场，检查存储设备和空间后重试。";

pub(crate) fn info(f: &File, dir: bool) -> Res<BY_HANDLE_FILE_INFORMATION> {
    let mut data = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: 文件对象持续拥有句柄，data 是可写的完整 Win32 结构。
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut data) } == 0
        || data.dwFileAttributes & REJECT != 0
        || (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != dir
        || (!dir && data.nNumberOfLinks != 1)
    {
        return Err(if dir { DIR } else { FILE }.into());
    }
    Ok(data)
}
/// 逐层打开且不共享删除许可，校验与读写之间不让同名联接替换父目录。
pub(crate) struct Tree {
    path: PathBuf,
    pins: Vec<File>,
}
impl Tree {
    pub(crate) fn new(root: &Path) -> Res<Self> {
        if !root.is_absolute()
            || !matches!(root.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
        {
            return Err(DIR.into());
        }
        let mut t = Self {
            path: PathBuf::new(),
            pins: Vec::new(),
        };
        for c in root.components() {
            match c {
                Component::Prefix(_) | Component::RootDir => t.path.push(c),
                Component::Normal(n) => t.descend(n.to_str().ok_or(DIR)?, false)?,
                _ => return Err(DIR.into()),
            }
        }
        if t.pins.is_empty() {
            return Err(DIR.into());
        }
        Ok(t)
    }
    pub(crate) fn descend(&mut self, name: &str, create: bool) -> Res<()> {
        if name.is_empty() || name.ends_with([' ', '.']) || name.contains(['/', '\\', ':', '\0']) {
            return Err(DIR.into());
        }
        self.path.push(name);
        if create {
            match fs::create_dir(&self.path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err(DIR.into()),
            }
        }
        let h = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&self.path)
            .map_err(|_| DIR)?;
        info(&h, true)?;
        self.pins.push(h);
        Ok(())
    }
    pub(crate) fn identity(&self) -> Res<String> {
        let i = info(self.pins.last().ok_or(DIR)?, true)?;
        Ok(format!(
            "vc19-{:08x}-{:08x}{:08x}",
            i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow
        ))
    }
    fn file(&mut self, rel: &str, create: bool) -> Res<PathBuf> {
        let mut parts = rel.split('/').peekable();
        while let Some(part) = parts.next() {
            if !discovery::allowed(part) {
                return Err("文件名涉及敏感项或路径越界。".into());
            }
            if parts.peek().is_none() {
                return Ok(self.path.join(part));
            }
            self.descend(part, create)?;
        }
        Err(FILE.into())
    }
    fn object(&mut self, hash: &str, create: bool) -> Res<PathBuf> {
        validate_hash(hash)?;
        self.descend("objects", create)?;
        self.descend(&hash[..2], create)?;
        Ok(self.path.join(hash))
    }
}
pub(crate) fn file(path: &Path) -> Res<File> {
    let f = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| FILE)?;
    info(&f, false)?;
    Ok(f)
}
/// 核对已由 SQLite 打开的文件。允许数据库写入，持有期间禁止改名和链接替换。
pub(crate) fn pin_data(path:&Path)->Res<File>{
    let f=OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).map_err(|_|FILE)?;
    info(&f,false)?;
    Ok(f)
}
fn present(p: &Path) -> Res<bool> {
    match p.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(FILE.into()),
    }
}
fn create(p: &Path) -> Res<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(p)
        .map_err(|_| "目标已存在或不可写，不覆盖。".into())
}
fn label(t: &Tree) -> Res<String> {
    let mut text = String::new();
    file(&t.path.join(LABEL))
        .map_err(|_| ID)?
        .take(151)
        .read_to_string(&mut text)
        .map_err(|_| ID)?;
    let suffix = text.strip_prefix(&format!("{}:", t.identity()?)).ok_or(ID)?;
    if text.len() > 150 || Uuid::parse_str(suffix).is_err() {
        return Err(ID.into());
    }
    Ok(text)
}
fn opened(dir: &Path) -> Res<Tree> {
    let t = Tree::new(dir)?;
    label(&t)?;
    Ok(t)
}
pub fn init(dir: &Path) -> Res<String> {
    let t = Tree::new(dir)?;
    let path = dir.join(LABEL);
    if !present(&path)? {
        if fs::read_dir(dir).map_err(|_| DIR)?.next().is_some() {
            return Err("目录非空且没有可信标记，拒绝接管。".into());
        }
        let id = format!("{}:{}", t.identity()?, Uuid::new_v4());
        let mut f = create(&path)?;
        f.write_all(id.as_bytes())
            .and_then(|_| f.sync_all())
            .map_err(|_| IO)?;
    }
    label(&t)
}
pub fn check(dir: &Path, marker: &str) -> Res<()> {
    if label(&Tree::new(dir)?)? != marker {
        return Err(ID.into());
    }
    Ok(())
}
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
pub fn free(dir: &Path) -> Res<u64> {
    let _pin = Tree::new(dir)?;
    let mut available = 0;
    // SAFETY: 本地路径以零结尾；只查询调用者可用容量，省略其余两个输出参数。
    if unsafe {
        GetDiskFreeSpaceExW(
            wide(dir).as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(SPACE.into());
    }
    Ok(available)
}
pub fn budget(
    used: u64,
    project_used: u64,
    free: u64,
    additional: u64,
    project_additional: u64,
    total: u64,
    project_limit: u64,
    reserve: u64,
) -> Res<()> {
    if used.checked_add(additional).is_none_or(|n| n > total) {
        return Err("备份总量将超出上限，未清理已有副本。".into());
    }
    if project_used
        .checked_add(project_additional)
        .is_none_or(|n| n > project_limit)
    {
        return Err("项目占用将超出上限，请核对项目预算。".into());
    }
    if additional
        .checked_add(reserve)
        .and_then(|n| n.checked_add(OVERHEAD))
        .is_none_or(|n| n > free)
    {
        return Err(SPACE.into());
    }
    Ok(())
}
fn validate_hash(s: &str) -> Res<()> {
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')) {
        return Err("内容摘要无效，停止操作。".into());
    }
    Ok(())
}
fn used_files(t: &Tree) -> Res<u64> {
    let mut sum = 0u64;
    for entry in fs::read_dir(&t.path).map_err(|_| DIR)? {
        let path = entry.map_err(|_| DIR)?.path();
        let len = file(&path)?.metadata().map_err(|_| FILE)?.len();
        sum = sum.checked_add(len).ok_or(SPACE)?;
    }
    Ok(sum)
}
pub fn usage(dir: &Path) -> Res<u64> {
    let _tree = opened(dir)?;
    let mut sum = 0u64;
    if present(&dir.join("parts"))? {
        sum = used_files(&Tree::new(&dir.join("parts"))?)?;
    }
    let objects = dir.join("objects");
    if present(&objects)? {
        let parent = Tree::new(&objects)?;
        for entry in fs::read_dir(&parent.path).map_err(|_| DIR)? {
            let child = Tree::new(&entry.map_err(|_| DIR)?.path())?;
            sum = sum.checked_add(used_files(&child)?).ok_or(SPACE)?;
        }
    }
    Ok(sum)
}
pub fn exists(dir: &Path, hash: &str) -> Res<bool> {
    validate_hash(hash)?;
    let mut tree = opened(dir)?;
    for part in ["objects", &hash[..2]] {
        if !present(&tree.path.join(part))? {
            return Ok(false);
        }
        tree.descend(part, false)?;
    }
    let p = tree.path.join(hash);
    if !present(&p)? {
        return Ok(false);
    }
    file(&p)?;
    Ok(true)
}
pub fn remaining(dir: &Path, hash: &str, size: u64) -> Res<u64> {
    if exists(dir, hash)? {
        let mut tree = opened(dir)?;
        if file(&tree.object(hash, false)?)?
            .metadata()
            .map_err(|_| FILE)?
            .len()
            != size
        {
            return Err(DAMAGE.into());
        }
        return Ok(0);
    }
    let mut tree = opened(dir)?;
    if !present(&tree.path.join("parts"))? {
        return Ok(size);
    }
    tree.descend("parts", false)?;
    let path = tree.path.join(format!("{hash}.part"));
    if !present(&path)? {
        return Ok(size);
    }
    let bytes = file(&path)?.metadata().map_err(|_| FILE)?.len();
    size.checked_sub(bytes).ok_or_else(|| PART.into())
}

// 对普通文本按窗口审查。跨块保留前缀，避免凭证特征恰好在块边界被拆开。
pub(crate) fn inspect(buf: &[u8], tail: &mut Vec<u8>) -> Res<()> {
    for bytes in buf.chunks(2048) {
        tail.extend_from_slice(bytes);
        let window = String::from_utf8_lossy(tail);
        if window.contains('\0') {
            // 包括只含基本字符的 UTF-16。二进制数据不作格式解析。
            if window.chars().any(|c| c.is_ascii_alphabetic()) {
                managed::check_message(&window.replace('\0', ""))?;
            }
        } else {
            managed::check_message(&window)?;
        }
        let len = tail.len();
        if len > 256 {
            tail.copy_within(len - 256.., 0);
            tail.truncate(256);
        }
    }
    Ok(())
}
fn hex(h: Sha256) -> String {
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}
fn hash_file(f: &mut File, inspect_text: bool) -> Res<(String, u64)> {
    let before = f.metadata().map_err(|_| FILE)?;
    f.rewind().map_err(|_| FILE)?;
    let mut sum = Sha256::new();
    let mut buf = vec![0; CHUNK];
    let mut tail = vec![];
    let mut size = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(|_| FILE)?;
        if n == 0 {
            break;
        }
        size = size.checked_add(n as u64).ok_or(CHANGE)?;
        if size > before.len() {
            return Err(CHANGE.into());
        }
        if inspect_text {
            inspect(&buf[..n], &mut tail)?;
        }
        sum.update(&buf[..n]);
    }
    let after = f.metadata().map_err(|_| FILE)?;
    if size != before.len()
        || after.len() != size
        || before.modified().map_err(|_| FILE)? != after.modified().map_err(|_| FILE)?
    {
        return Err(CHANGE.into());
    }
    Ok((hex(sum), size))
}

fn source(root: &Path, relative: &str) -> Res<(Tree, File)> {
    let (physical,relative)=crate::places::resolve(root,relative)?;
    let mut tree = Tree::new(&physical)?;
    let path = tree.file(relative, false)?;
    let f = file(&path)?;
    Ok((tree, f))
}
pub fn fingerprint(root: &Path, relative: &str) -> Res<(String, u64)> {
    let (_pin, mut f) = source(root, relative)?;
    hash_file(&mut f, true)
}
fn compare(f: &mut File, hash: &str, size: u64) -> Res<()> {
    if f.metadata().map_err(|_| FILE)?.len() != size || hash_file(f, false)?.0 != hash {
        return Err(DAMAGE.into());
    }
    Ok(())
}
pub fn verify(dir: &Path, hash: &str, size: u64) -> Res<()> {
    let mut tree = opened(dir)?;
    let mut f = file(&tree.object(hash, false)?)?;
    compare(&mut f, hash, size)
}
/// 从最后一次成功写入的位置继续。前缀与源不符即停，不截断或覆盖受损片段。
fn append_from(src: &mut impl Read, piece: &mut File, size: u64) -> Res<()> {
    let mut prefix = piece.metadata().map_err(|_| FILE)?.len();
    if prefix > size {
        return Err(PART.into());
    }
    let mut have = vec![0; CHUNK];
    let mut next = vec![0; CHUNK];
    let mut left = size;
    while left != 0 {
        let n = left.min(CHUNK as u64) as usize;
        src.read_exact(&mut next[..n]).map_err(|_| IO)?;
        let k = prefix.min(n as u64) as usize;
        if k != 0 {
            piece.read_exact(&mut have[..k]).map_err(|_| PART)?;
            if have[..k] != next[..k] {
                return Err(PART.into());
            }
            prefix -= k as u64;
        }
        if k < n {
            piece.write_all(&next[k..n]).map_err(|_| IO)?
        }
        left -= n as u64;
    }
    piece.sync_all().map_err(|_| IO)?;
    Ok(())
}
fn publish(dir: &Path, marker: &str, src: &mut impl Read, hash: &str, size: u64) -> Res<bool> {
    let mut target = Tree::new(dir)?;
    if label(&target)? != marker {
        return Err(ID.into());
    }
    let dest = target.object(hash, true)?;
    if present(&dest)? {
        compare(&mut file(&dest)?, hash, size)?;
        return Ok(false);
    }
    let mut parts = Tree::new(dir)?;
    parts.descend("parts", true)?;
    let path = parts.path.join(format!("{hash}.part"));
    let mut opt = OpenOptions::new();
    opt.read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    if !present(&path)? {
        opt.create_new(true);
    }
    let mut piece = opt.open(&path).map_err(|_| IO)?;
    info(&piece, false)?;
    append_from(src, &mut piece, size)?;
    compare(&mut piece, hash, size)?;
    drop(piece);
    check(dir, marker)?;
    // SAFETY: 两个路径均位于本次持有的同卷目录句柄下。无 REPLACE_EXISTING，不覆盖成品。
    if unsafe { MoveFileExW(wide(&path).as_ptr(), wide(&dest).as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err("副本未发布。请确认目录、文件占用和同名对象，未替换原件。".into());
    }
    verify(dir, hash, size)?;
    Ok(true)
}
pub fn store(dir: &Path, marker: &str, root: &Path, relative: &str, hash: &str, size: u64) -> Res<bool> {
    check(dir, marker)?;
    validate_hash(hash)?;
    // 打开时拒绝共享写入和删除；先核对本轮计划及敏感内容，核过的句柄持续到复制完成。
    let (_pin, mut f) = source(root, relative)?;
    let (digest, len) = hash_file(&mut f, true)?;
    if hash != digest || size != len {
        return Err(CHANGE.into());
    }
    f.rewind().map_err(|_| FILE)?;
    publish(dir, marker, &mut f, hash, size)
}
/// 限可信内部生成的 Git bundle、数据库快照，不可开放给任意文件调用。
pub fn store_bytes(dir: &Path, marker: &str, bytes: &[u8], hash: &str) -> Res<bool> {
    validate_hash(hash)?;
    let mut h = Sha256::new();
    h.update(bytes);
    if hex(h) != hash {
        return Err(CHANGE.into());
    }
    publish(dir, marker, &mut &bytes[..], hash, bytes.len() as u64)
}
pub fn export(dir: &Path, hash: &str, size: u64, dest_root: &Path, relative: &str) -> Res<()> {
    let mut objects = opened(dir)?;
    let mut stored = file(&objects.object(hash, false)?)?;
    compare(&mut stored, hash, size)?;
    stored.rewind().map_err(|_| FILE)?;
    let mut output = Tree::new(dest_root)?;
    if dir.starts_with(dest_root) || dest_root.starts_with(dir) {
        return Err("恢复目录必须与备份库分开。".into());
    }
    if !relative.split('/').all(discovery::allowed) {
        return Err("恢复路径越界或涉及敏感文件。".into());
    }
    let path = output.file(relative, true)?;
    let mut out = create(&path)?;
    let count = std::io::copy(&mut stored, &mut out).map_err(|_| IO)?;
    out.sync_all().map_err(|_| IO)?;
    drop(out);
    if count != size {
        return Err(DAMAGE.into());
    }
    compare(&mut file(&path)?, hash, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gitops::tests::Dir;

    fn setup() -> (Dir, PathBuf, String) {
        let d = Dir::plain();
        let root = d.0.join("模拟独立盘");
        fs::create_dir(&root).unwrap();
        let marker = init(&root).unwrap();
        assert_eq!(init(&root).unwrap(), marker);
        assert!(free(&root).unwrap() > 0);
        (d, root, marker)
    }

    #[test]
    fn 相同内容跨项目去重并离线还原两版() {
        let (d, v, m) = setup();
        let a = "项目一/贴图/墙面.png";
        let b = "项目二/副本.png";
        d.w(a, "第一版素材");
        d.w(b, "第一版素材");
        let (hash, bytes) = fingerprint(&d.0, a).unwrap();
        assert_eq!(remaining(&v, &hash, bytes).unwrap(), bytes);
        assert!(store(&v, &m, &d.0, a, &hash, bytes).unwrap());
        assert!(!store(&v, &m, &d.0, b, &hash, bytes).unwrap());
        assert_eq!(usage(&v).unwrap(), bytes);
        assert_eq!(remaining(&v, &hash, bytes).unwrap(), 0);
        d.w(a, "第二版素材");
        assert!(store(&v, &m, &d.0, a, &hash, bytes).is_err());
        let (latest, n) = fingerprint(&d.0, a).unwrap();
        assert!(store(&v, &m, &d.0, a, &latest, n).unwrap());
        assert_eq!(usage(&v).unwrap(), bytes + n);
        fs::rename(d.0.join("项目一"), d.0.join("盘符离线")).unwrap();
        let output = d.0.join("恢复查看");
        fs::create_dir(&output).unwrap();
        export(&v, &hash, bytes, &output, a).unwrap();
        export(&v, &latest, n, &output, b).unwrap();
        assert_eq!(fs::read_to_string(output.join(a)).unwrap(), "第一版素材");
        assert_eq!(fs::read_to_string(output.join(b)).unwrap(), "第二版素材");
        assert!(export(&v, &latest, n, &output, a).is_err());
        assert_eq!(fs::read_to_string(output.join(a)).unwrap(), "第一版素材");
    }

    #[test]
    fn 更换目标盘拒写并保留现场() {
        let (d, v, m) = setup();
        fs::rename(&v, d.0.join("旧目标")).unwrap();
        fs::create_dir(&v).unwrap();
        assert!(check(&v, &m).is_err());
        fs::write(v.join(LABEL), &m).unwrap();
        assert!(check(&v, &m).is_err()); // 即使复印原标记也不是原目录。
        assert!(init(&v).is_err());
        assert!(store_bytes(&v, &m, b"", &format!("{:064}", 0)).is_err());
        assert!(!v.join("objects").exists());
        assert!(check(&d.0.join("旧目标"), &m).is_ok());
        let foreign = d.0.join("其他目录");
        fs::create_dir(&foreign).unwrap();
        fs::write(foreign.join("已有文件"), "保留").unwrap();
        assert!(init(&foreign).is_err());
        assert!(!foreign.join(LABEL).exists());
    }

    #[test]
    fn 模拟流中断续传与受损片段拒绝覆盖() {
        let (d, v, m) = setup();
        let bytes = vec![233; CHUNK * 2 + 723];
        let mut h = Sha256::new();
        h.update(&bytes);
        let sig = hex(h);
        let len = bytes.len() as u64;
        assert!(publish(&v, &m, &mut &bytes[..CHUNK + 123], &sig, len).is_err());
        assert_eq!(usage(&v).unwrap(), CHUNK as u64);
        assert!(!exists(&v, &sig).unwrap());
        assert_eq!(remaining(&v, &sig, len).unwrap(), len - CHUNK as u64);
        assert!(store_bytes(&v, &m, &bytes, &sig).unwrap());
        assert!(!store_bytes(&v, &m, &bytes, &sig).unwrap());
        verify(&v, &sig, len).unwrap();
        assert_eq!(usage(&v).unwrap(), len);
        let mut h = Sha256::new();
        h.update(b"real");
        let sig = hex(h);
        let part = v.join("parts").join(format!("{sig}.part"));
        fs::write(&part, b"BAD").unwrap();
        assert!(store_bytes(&v, &m, b"real", &sig).is_err());
        assert_eq!(fs::read(part).unwrap(), b"BAD");
        assert!(v.starts_with(&d.0));
    }

    #[test]
    fn 同长度损坏可发现不覆盖不导出() {
        let (d, v, m) = setup();
        d.w("例子.md", "1234");
        let (h, n) = fingerprint(&d.0, "例子.md").unwrap();
        store(&v, &m, &d.0, "例子.md", &h, n).unwrap();
        let obj = v.join("objects").join(&h[..2]).join(&h);
        fs::write(&obj, b"4321").unwrap();
        assert!(verify(&v, &h, n).is_err());
        assert!(store(&v, &m, &d.0, "例子.md", &h, n).is_err());
        let dst = d.0.join("查看");
        fs::create_dir(&dst).unwrap();
        assert!(export(&v, &h, n, &dst, "例子.md").is_err());
        assert!(!dst.join("例子.md").exists());
        assert_eq!(fs::read(obj).unwrap(), b"4321");
    }

    #[test]
    fn 大于二十兆二进制和跨分块敏感占位() {
        let (d, v, m) = setup();
        let path = d.0.join("超大.blend");
        let size = 21 << 20;
        let mut f = File::create_new(path).unwrap();
        f.write_all(b"\x01\0\xFE\xFD").unwrap();
        f.set_len(size).unwrap();
        drop(f);
        let (sig, n) = fingerprint(&d.0, "超大.blend").unwrap();
        assert_eq!(n, size);
        assert!(store(&v, &m, &d.0, "超大.blend", &sig, size).unwrap());
        let mut sample = "a".repeat(CHUNK - 4);
        sample.push_str("TEST_ONLY_NOT_A_SECRET");
        d.w("正常名字.ini", &sample);
        let mut h = Sha256::new();
        h.update(sample.as_bytes());
        assert!(fingerprint(&d.0, "正常名字.ini").is_err());
        assert!(store(&v, &m, &d.0, "正常名字.ini", &hex(h), sample.len() as u64).is_err());
        assert_eq!(usage(&v).unwrap(), size);
    }

    #[test]
    fn 文件名链接路径和对象标识校验() {
        let (d, v, m) = setup();
        d.w("内容.md", "abc");
        let (h, n) = fingerprint(&d.0, "内容.md").unwrap();
        assert_eq!(
            h,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        store(&v, &m, &d.0, "内容.md", &h, n).unwrap();
        let out = d.0.join("目标");
        fs::create_dir(&out).unwrap();
        for invalid in [
            "../越界",
            "文稿/../越界",
            "C:/abc",
            "NUL",
            "私钥.txt",
            "a:stream",
            "仓库/.git/config",
            "目录\\另存.md",
            ".env",
            "abc.",
        ] {
            assert!(export(&v, &h, n, &out, invalid).is_err(), "{invalid}");
        }
        assert!(!d.0.join("越界").exists());
        assert!(verify(&v, "../../越界", n).is_err());
        assert!(exists(&v, "",).is_err());
        let alias = d.0.join("别名.md");
        fs::hard_link(d.0.join("内容.md"), &alias).unwrap();
        assert!(fingerprint(&d.0, "别名.md").is_err());
        let other = v.join("parts").join(format!("{:064}.part", 0));
        fs::hard_link(&alias, &other).unwrap();
        assert!(remaining(&v, &format!("{:064}", 0), n).is_err());
    }

    #[test]
    fn 写入中的源文件拒绝复制也不留残片() {
        let (d, v, m) = setup();
        d.w("正在保存.md", "预览内容");
        let (hash, n) = fingerprint(&d.0, "正在保存.md").unwrap();
        let handle = OpenOptions::new()
            .write(true)
            .open(d.0.join("正在保存.md"))
            .unwrap();
        assert!(store(&v, &m, &d.0, "正在保存.md", &hash, n).is_err());
        assert_eq!(usage(&v).unwrap(), 0);
        drop(handle);
        assert!(store(&v, &m, &d.0, "正在保存.md", &hash, n).unwrap());
    }

    #[test]
    fn 程序生成的二进制快照和空文件均能独立导出() {
        let (d, v, m) = setup();
        let output = d.0.join("恢复");
        fs::create_dir(&output).unwrap();
        for (name, data) in [
            ("索引/项目库.sqlite3", &b"SQLite format 3\0\xfe"[..]),
            ("仓库/各版本.bundle", &b"# v3 git bundle\n\0\xff"[..]),
            ("空.md", &b""[..]),
        ] {
            let mut h = Sha256::new();
            h.update(data);
            let hash = hex(h);
            let len = data.len() as u64;
            assert!(store_bytes(&v, &m, data, &hash).unwrap());
            export(&v, &hash, len, &output, name).unwrap();
            assert_eq!(fs::read(output.join(name)).unwrap(), data);
        }
    }

    #[test]
    fn 预算边界独立计算与防溢出() {
        let fits = OVERHEAD + 15;
        assert!(budget(8, 3, fits, 5, 6, 13, 9, 10).is_ok());
        assert!(budget(8, 3, fits, 5, 6, 12, 9, 10).is_err());
        assert!(budget(8, 3, fits, 5, 6, 13, 8, 10).is_err());
        assert!(budget(8, 3, fits - 1, 5, 6, 13, 9, 10).is_err());
        assert!(budget(u64::MAX, 0, u64::MAX, 1, 0, u64::MAX, 0, 0).is_err());
        assert!(budget(0, 0, u64::MAX, 1, 0, 5, 5, u64::MAX).is_err());
    }
}
