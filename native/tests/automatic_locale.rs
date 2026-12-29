use anyhow::Result;
use bedrock_l10n_native::{engine, io::Source};
use std::{fs, sync::atomic::AtomicBool};
#[test]
fn selects_per_pack_source_without_overwriting_other_languages() -> Result<()> {
    let d = tempfile::tempdir()?;
    let root = d.path().join("input");
    let a = root.join("A/texts");
    let b = root.join("B/texts");
    fs::create_dir_all(&a)?;
    fs::create_dir_all(&b)?;
    fs::write(a.join("en_US.lang"), "welcome=Welcome!\n")?;
    fs::write(a.join("ja_JP.lang"), "welcome=こんにちは\n")?;
    fs::write(a.join("zh_CN.lang"), "welcome=旧词\n")?;
    fs::write(b.join("ja_JP.lang"), "greeting=ようこそ\n")?;
    fs::write(b.join("zh_CN.lang"), "greeting=旧词\n")?;
    let c = AtomicBool::new(false);
    let src = Source::open(&root, &c)?;
    let mut catalog = engine::scan(&src, "auto", "zh_CN", &c)?;
    assert_eq!(catalog.rows.len(), 2);
    assert_eq!(catalog.rows[0].original, "Welcome!");
    assert_eq!(catalog.rows[1].original, "ようこそ");
    assert_eq!(catalog.rows[0].existing.as_deref(), Some("旧词"));
    for row in &mut catalog.rows {
        row.translation = Some("欢迎".into());
    }
    let out = d.path().join("output");
    engine::export(&src, &out, &catalog, &c)?;
    assert_eq!(
        fs::read_to_string(out.join("A/texts/ja_JP.lang"))?,
        "welcome=こんにちは\n"
    );
    assert_eq!(
        fs::read_to_string(out.join("A/texts/zh_CN.lang"))?,
        "welcome=欢迎\n"
    );
    assert_eq!(
        fs::read_to_string(out.join("B/texts/zh_CN.lang"))?,
        "greeting=欢迎\n"
    );
    assert_eq!(fs::read_to_string(a.join("zh_CN.lang"))?, "welcome=旧词\n");
    Ok(())
}
