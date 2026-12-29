//! Local regression helper for authorized public Bedrock resource-pack fixtures.
//! Does not fetch archives, submit data to providers, or overwrite resources.
use anyhow::{Context, Result, ensure};
use bedrock_l10n_native::{
    catalog::{self, Catalog},
    engine,
    io::Source,
};
use serde::Deserialize;
use std::{collections::BTreeMap, env, fs, path::PathBuf, sync::atomic::AtomicBool};

#[derive(Deserialize)]
struct ManualEdit {
    original: String,
    translation: String,
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let mode = args.next().context("mode: scan or export")?;
    let input = PathBuf::from(args.next().context("pack input")?);
    let output = PathBuf::from(args.next().context("catalog or export output")?);
    let cancel = AtomicBool::new(false);
    let before = catalog::digest(&fs::read(&input)?);
    let src = Source::open(&input, &cancel)?;
    let mut catalog = engine::scan(&src, "auto", "zh_CN", &cancel)?;
    let mut counts = BTreeMap::new();
    for e in &catalog.rows {
        *counts.entry(&e.kind).or_insert(0u32) += 1;
    }
    println!(
        "{}: {} found; kinds={counts:?}; warnings={}",
        input.display(),
        catalog.rows.len(),
        catalog.warnings.len()
    );
    if mode == "scan" {
        ensure!(!output.exists(), "do not overwrite catalog");
        fs::write(&output, serde_json::to_vec_pretty(&catalog)?)?;
    } else if mode == "export" {
        let mapping = PathBuf::from(args.next().context("reviewed translation mapping")?);
        let mut reviewed: BTreeMap<String, ManualEdit> =
            serde_json::from_slice(&fs::read(mapping)?)?;
        ensure!(!reviewed.is_empty(), "no reviewed translations");
        let mut expected = BTreeMap::new();
        for row in &mut catalog.rows {
            if let Some(edit) = reviewed.remove(&row.id) {
                ensure!(edit.original == row.original, "original changed");
                catalog::validate(&row.original, &edit.translation)?;
                expected.insert(
                    row.id.clone(),
                    (
                        row.kind.clone(),
                        row.original.clone(),
                        edit.translation.clone(),
                    ),
                );
                row.translation = Some(edit.translation);
            }
        }
        ensure!(reviewed.is_empty(), "unknown translation row(s)");
        engine::export(&src, &output, &catalog, &cancel)?;
        let copy = Source::open(&output, &cancel)?;
        let after: Catalog = engine::scan(&copy, "auto", "zh_CN", &cancel)?;
        let mut verified = 0;
        for row in &after.rows {
            if let Some((kind, original, translation)) = expected.get(&row.id) {
                if kind == "语言条目" {
                    ensure!(
                        &row.original == original && row.existing.as_ref() == Some(translation),
                        "language value mismatch: {}",
                        row.location
                    );
                } else {
                    ensure!(
                        &row.original == translation,
                        "translated value mismatch: {}",
                        row.location
                    );
                }
                verified += 1;
            }
        }
        ensure!(verified == expected.len(), "not all edits verified");
        println!("Verified {verified} reviewed translations from re-opened archive.");
    } else {
        anyhow::bail!("unknown mode");
    }
    ensure!(
        before == catalog::digest(&fs::read(&input)?),
        "source changed"
    );
    println!("Unchanged source SHA256 {before}");
    Ok(())
}
