use crate::{
    catalog::{Catalog, Visit, locale},
    io::{Source, check, list},
    nbt, pack,
};
use anyhow::{Context, Result, ensure};
use bedrock_leveldb::{Db, LevelDbOpenOptions, ReadOptions, VisitorControl, WriteOptions};
use std::{collections::BTreeMap, fs, path::Path, sync::atomic::AtomicBool};
fn keys(k: &[u8]) -> bool {
    (k.starts_with(b"actorprefix") && k.len() == 19)
        || ((k.len() == 9 || k.len() == 13) && matches!(k.last(), Some(0x31 | 0x32)))
}
pub fn process(
    root: &Path,
    from: &str,
    to: &str,
    c: &AtomicBool,
    catalog: Option<&Catalog>,
) -> Result<Catalog> {
    ensure!(
        (locale(from) || from == "auto")
            && locale(to)
            && to != "auto"
            && !from.eq_ignore_ascii_case(to),
        "请选择不同的有效源语言和目标语言"
    );
    let write = catalog.is_some();
    let mut vis = Visit::new(catalog)?;
    let all = list(root, c)?;
    let mut recognized = false;
    let mut selected = BTreeMap::new();
    if from == "auto" {
        for rel in &all {
            let p = root.join(rel);
            if p.is_file()
                && p.parent().is_some_and(|parent| parent.ends_with("texts"))
                && p.extension().is_some_and(|e| e == "lang")
            {
                let code = p.file_stem().and_then(|x| x.to_str()).unwrap_or("");
                if !locale(code) || code.eq_ignore_ascii_case(to) {
                    continue;
                }
                let parent = p.parent().unwrap();
                selected
                    .entry(parent.to_path_buf())
                    .and_modify(|old: &mut String| {
                        if code == "en_US" || (*old != "en_US" && code < old.as_str()) {
                            *old = code.into();
                        }
                    })
                    .or_insert_with(|| code.to_owned());
            }
        }
    }
    for rel in all {
        check(c)?;
        let p = root.join(&rel);
        let r = rel.to_str().context("无效文件名")?.replace('\\', "/");
        let filename = p.file_name().and_then(|x| x.to_str()).unwrap_or("");
        if filename == "db" && p.is_dir() && p.join("CURRENT").is_file() {
            recognized = true;
            let db = Db::open(
                &p,
                LevelDbOpenOptions {
                    read_only: !write,
                    create_if_missing: false,
                    ..Default::default()
                },
            )?;
            let mut ks = vec![];
            let mut cap = false;
            db.for_each_key(ReadOptions::default(), |k| {
                if c.load(std::sync::atomic::Ordering::Relaxed) {
                    return Ok(VisitorControl::Stop);
                }
                if keys(k) {
                    if ks.len() >= 500_000 {
                        cap = true;
                        return Ok(VisitorControl::Stop);
                    }
                    ks.push(k.to_vec());
                }
                Ok(VisitorControl::Continue)
            })?;
            check(c)?;
            ensure!(!cap, "可翻译的区块或实体记录过多");
            let mut changed = false;
            for k in ks {
                check(c)?;
                if let Some(data) = db.get(&k)? {
                    let loc = format!(
                        "{r}:{}",
                        k.iter().map(|b| format!("{b:02x}")).collect::<String>()
                    );
                    if let Some(out) = nbt::record(&data, &loc, &mut vis)
                        .with_context(|| format!("无效 NBT：{loc}"))?
                    {
                        changed = true;
                        db.put(k, out, WriteOptions::default())?
                    }
                }
            }
            if changed {
                db.flush()?
            }
            continue;
        }
        if !p.is_file() {
            continue;
        }
        let active_from = if from == "auto" {
            p.parent()
                .and_then(|d| selected.get(d))
                .map(|s| s.as_str())
                .unwrap_or("")
        } else {
            from
        };
        let islang = !active_from.is_empty()
            && filename == format!("{active_from}.lang")
            && p.parent().is_some_and(|d| d.ends_with("texts"));
        let isjson = filename == "manifest.json"
            || ((r.starts_with("dialogue/") || r.contains("/dialogue/"))
                && filename.ends_with(".json"));
        let islevel = filename == "level.dat";
        let isstruct = filename.ends_with(".mcstructure");
        if !(islang || isjson || islevel || isstruct) {
            continue;
        }
        ensure!(fs::metadata(&p)?.len() <= 32 * 1024 * 1024, "{r} 文件过大");
        if islang {
            recognized = true;
            pack::lang(&p, &r, to, write, &mut vis)?
        } else if isjson {
            recognized = true;
            pack::json(&p, &r, write, &mut vis)?
        } else {
            recognized = true;
            let b = fs::read(&p)?;
            let off = if islevel {
                ensure!(
                    b.len() >= 8 && u32::from_le_bytes(b[4..8].try_into()?) as usize == b.len() - 8,
                    "{r} 头长度不符"
                );
                8
            } else {
                0
            };
            if let Some(out) = nbt::record(&b[off..], &r, &mut vis)? {
                if islevel {
                    let mut new = b[..4].to_vec();
                    new.extend_from_slice(&(out.len() as u32).to_le_bytes());
                    new.extend_from_slice(&out);
                    fs::write(&p, new)?;
                    let lf = p.with_file_name("levelname.txt");
                    if lf.is_file() {
                        if let bedrock_nbt::NbtTag::Compound(ref m) = bedrock_nbt::parse_root(&out)?
                        {
                            if let Some(bedrock_nbt::NbtTag::String(s)) = m.get("LevelName") {
                                fs::write(lf, s)?
                            }
                        }
                    }
                } else {
                    fs::write(&p, out)?
                }
            }
        }
    }
    ensure!(recognized, "没有识别到基岩世界或资源包");
    vis.finish()?;
    vis.rows.sort_by(|a, b| a.location.cmp(&b.location));
    Ok(Catalog {
        schema: 1,
        from: from.to_owned(),
        to: to.to_owned(),
        rows: vis.rows,
        warnings: vis.warnings,
    })
}
pub fn scan(src: &Source, from: &str, to: &str, c: &AtomicBool) -> Result<Catalog> {
    process(&src.root, from, to, c, None)
}
pub fn export(src: &Source, dest: &Path, catalog: &Catalog, c: &AtomicBool) -> Result<()> {
    ensure!(
        catalog.rows.iter().any(|r| r.translation.is_some()),
        "没有已确认译文"
    );
    crate::io::export(src, dest, c, |folder| {
        process(folder, &catalog.from, &catalog.to, c, Some(catalog))?;
        Ok(())
    })
}
