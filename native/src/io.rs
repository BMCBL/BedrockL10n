use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use tempfile::{NamedTempFile, TempDir};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
pub fn check(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Relaxed), "已取消");
    Ok(())
}
fn checked(p: &Path) -> Result<fs::Metadata> {
    let m = fs::symlink_metadata(p)?;
    ensure!(!m.file_type().is_symlink(), "拒绝符号链接：{}", p.display());
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "不支持重解析点：{}",
            p.display()
        );
    }
    ensure!(m.is_dir() || m.is_file(), "非普通文件");
    Ok(m)
}
const LIMIT: u64 = 32 * 1024 * 1024 * 1024;
const SINGLE: u64 = 2 * 1024 * 1024 * 1024;
const FILES: usize = 200_000;
fn valid(name: &str) -> bool {
    let x = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    !name.is_empty()
        && name.len() < 255
        && name != "."
        && name != ".."
        && !name.ends_with([' ', '.'])
        && !name
            .chars()
            .any(|c| c.is_control() || "\\/:*?\"<>|".contains(c))
        && !matches!(
            x.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !(x.len() == 4
            && (x.starts_with("COM") || x.starts_with("LPT"))
            && x.as_bytes()[3].is_ascii_digit())
}
pub fn list(root: &Path, c: &AtomicBool) -> Result<Vec<PathBuf>> {
    fn step(
        root: &Path,
        p: &Path,
        out: &mut Vec<PathBuf>,
        total: &mut u64,
        c: &AtomicBool,
        d: usize,
    ) -> Result<()> {
        ensure!(d < 64, "目录嵌套过深");
        for e in fs::read_dir(p)? {
            check(c)?;
            let path = e?.path();
            let name = path
                .file_name()
                .and_then(|x| x.to_str())
                .context("文件名不是 Unicode")?;
            ensure!(valid(name), "不支持文件名 {name}");
            let m = checked(&path)?;
            let r = path.strip_prefix(root)?.to_owned();
            ensure!(out.len() < FILES, "文件过多");
            out.push(r);
            if m.is_dir() {
                step(root, &path, out, total, c, d + 1)?
            } else {
                *total += m.len();
                ensure!(*total <= LIMIT && m.len() <= SINGLE, "文件超过项目大小限制");
            }
        }
        Ok(())
    }
    let mut out = vec![];
    checked(root)?;
    step(root, root, &mut out, &mut 0, c, 0)?;
    out.sort();
    Ok(out)
}
pub struct Source {
    pub origin: PathBuf,
    pub root: PathBuf,
    _tmp: Option<TempDir>,
}
impl Source {
    pub fn open(p: &Path, c: &AtomicBool) -> Result<Self> {
        checked(p)?;
        let origin = p.canonicalize()?;
        if origin.is_dir() {
            return Ok(Self {
                root: origin.clone(),
                origin,
                _tmp: None,
            });
        }
        let extension = origin
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_lowercase();
        ensure!(
            matches!(extension.as_str(), "mcworld" | "mcpack" | "zip"),
            "请选择解包目录或 .mcworld/.mcpack/.zip"
        );
        let tmp = TempDir::new()?;
        let mut zip = ZipArchive::new(fs::File::open(&origin)?)?;
        ensure!(zip.len() <= FILES, "归档文件过多");
        let mut seen = HashSet::new();
        let mut total = 0;
        for i in 0..zip.len() {
            check(c)?;
            let mut item = zip.by_index(i)?;
            let name = item.name()?.trim_end_matches('/').to_owned();
            ensure!(
                name.len() < 4096
                    && name.split('/').count() < 64
                    && name.split('/').all(valid)
                    && seen.insert(name.to_lowercase()),
                "归档路径不安全或重复：{name}"
            );
            ensure!(
                item.unix_mode().is_none_or(|m| m & 0o170000 != 0o120000),
                "归档含符号链接"
            );
            let dest = tmp.path().join(name);
            if item.is_dir() {
                fs::create_dir_all(dest)?;
                continue;
            }
            let size = item.size();
            ensure!(size <= SINGLE && size <= LIMIT - total, "归档过大");
            total += size;
            fs::create_dir_all(dest.parent().unwrap())?;
            let mut out = fs::File::create_new(&dest)?;
            let written = io::copy(&mut (&mut item).take(size + 1), &mut out)?;
            ensure!(written == size, "归档声明大小不符")
        }
        Ok(Self {
            root: tmp.path().into(),
            origin,
            _tmp: Some(tmp),
        })
    }
}
pub fn export(
    src: &Source,
    to: &Path,
    c: &AtomicBool,
    apply: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let name = to
        .file_name()
        .and_then(|n| n.to_str())
        .context("输出名不合法")?;
    ensure!(valid(name), "输出名不合法");
    let parent = to.parent().context("没有父目录")?.canonicalize()?;
    let dest = parent.join(name);
    ensure!(
        !dest.exists() && !parent.starts_with(&src.root) && dest != src.origin,
        "必须选择源目录以外尚不存在的新目标"
    );
    let stage = tempfile::Builder::new()
        .prefix(".bedrock-l10n-")
        .tempdir_in(&parent)?;
    let files = list(&src.root, c)?;
    let mut stamps = Vec::new();
    for r in &files {
        check(c)?;
        let orig = src.root.join(r);
        let out = stage.path().join(r);
        let m = checked(&orig)?;
        if m.is_dir() {
            fs::create_dir_all(out)?
        } else {
            fs::create_dir_all(out.parent().unwrap())?;
            stamps.push((orig.clone(), m.len(), m.modified()?));
            fs::copy(&orig, &out)?;
            let post = checked(&orig)?;
            ensure!(
                m.len() == post.len() && m.modified()? == post.modified()?,
                "复制时原地图发生变化，请关闭游戏"
            )
        }
    }
    ensure!(files == list(&src.root, c)?, "复制时文件清单发生变化");
    for (path, len, time) in stamps {
        check(c)?;
        let m = checked(&path)?;
        ensure!(
            m.len() == len && m.modified()? == time,
            "源存档在复制过程中已修改；请关闭游戏后重试"
        );
    }
    apply(stage.path())?;
    check(c)?;
    let ext = dest
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    if matches!(ext.as_str(), "zip" | "mcworld" | "mcpack") {
        let mut tmp = NamedTempFile::new_in(&parent)?;
        {
            let mut z = ZipWriter::new(tmp.as_file_mut());
            for r in list(stage.path(), c)? {
                check(c)?;
                let p = stage.path().join(&r);
                let n = r.to_str().unwrap().replace('\\', "/");
                if p.is_dir() {
                    z.add_directory(n, SimpleFileOptions::default())?
                } else {
                    z.start_file(
                        n,
                        SimpleFileOptions::default()
                            .compression_method(zip::CompressionMethod::Deflated)
                            .large_file(true),
                    )?;
                    io::copy(&mut fs::File::open(p)?, &mut z)?;
                }
            }
            z.finish()?;
        }
        tmp.as_file_mut().flush()?;
        tmp.persist_noclobber(dest)?;
    } else {
        if dest.exists() {
            bail!("输出已存在")
        }
        fs::rename(stage.path(), dest)?;
    }
    Ok(())
}
