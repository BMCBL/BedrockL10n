use anyhow::Result;
use bedrock_l10n_native::workbench::Workbench;
use serde_json::json;
use std::{fs, sync::atomic::AtomicBool};

#[test]
fn workspace_uses_bounded_summaries_and_exact_selected_detail() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join("texts"))?;
    let entries = (0..83)
        .map(|i| {
            if i == 3 {
                format!("key.{i:03}=Long {} text\n", "word ".repeat(200))
            } else {
                format!("key.{i:03}=Description {i:03}\n")
            }
        })
        .collect::<String>();
    fs::write(dir.path().join("texts/en_US.lang"), entries)?;
    let cancel = AtomicBool::new(false);
    let mut wb = Workbench::default();
    let first = wb.dispatch(
        &json!({"op":"scan","path":dir.path().display().to_string(),"from":"auto","to":"zh_CN"}),
        &cancel,
    )?;
    assert_eq!(first["count"], 83);
    assert_eq!(first["rows"].as_array().unwrap().len(), 40);
    let row = first["rows"][3].clone();
    assert!(row["o"].as_str().unwrap().chars().count() <= 101);
    let selected = wb.dispatch(&json!({"op":"select","id":row["id"]}), &cancel)?;
    assert_eq!(selected["detail"]["id"], row["id"]);
    assert!(selected["detail"]["o"].as_str().unwrap().len() > 1000);
    let page = wb.dispatch(&json!({"op":"page","q":"","p":2}), &cancel)?;
    assert_eq!(page["page"], 2);
    assert_eq!(page["rows"].as_array().unwrap().len(), 3);
    let id = page["detail"]["id"].clone();
    let original = page["detail"]["o"].as_str().unwrap();
    let target = original.replace("Description", "描述");
    let updated = wb.dispatch(&json!({"op":"edit","id":id,"text":target}), &cancel)?;
    assert_eq!(updated["accepted"], 1);
    let accepted = wb.dispatch(
        &json!({"op":"page","q":"","filter":"accepted","p":0}),
        &cancel,
    )?;
    assert_eq!(accepted["filtered_count"], 1);
    assert_eq!(accepted["detail"]["id"], id);
    let pending = wb.dispatch(
        &json!({"op":"page","q":"","filter":"pending","p":0}),
        &cancel,
    )?;
    assert_eq!(pending["filtered_count"], 82);
    assert!(
        pending["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["id"] != id)
    );
    let empty = wb.dispatch(
        &json!({"op":"page","q":"not present","filter":"all","p":0}),
        &cancel,
    )?;
    assert_eq!(empty["pages"], 0);
    assert!(empty["detail"].is_null());
    Ok(())
}

#[test]
fn draft_path_io_is_explicit_atomic_and_source_checked() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("world-pack");
    fs::create_dir_all(source.join("texts"))?;
    let original = b"test.key=Hello %1\n";
    fs::write(source.join("texts/en_US.lang"), original)?;
    let cancel = AtomicBool::new(false);
    let mut wb = Workbench::default();
    let view = wb.dispatch(
        &json!({"op":"scan","path":source.display().to_string(),"from":"en_US","to":"zh_CN"}),
        &cancel,
    )?;
    let id = view["detail"]["id"].clone();
    let saved = dir.path().join("draft.json");
    assert!(
        wb.dispatch(
            &json!({"op":"save_draft","path":saved.display().to_string()}),
            &cancel
        )
        .is_err()
    );
    wb.dispatch(&json!({"op":"edit","id":id,"text":"你好 %1"}), &cancel)?;
    let reply = wb.dispatch(
        &json!({"op":"save_draft","path":saved.display().to_string()}),
        &cancel,
    )?;
    assert!(reply["message"].as_str().unwrap().contains("已保存"));
    let bytes = fs::read(&saved)?;
    assert!(
        wb.dispatch(
            &json!({"op":"save_draft","path":saved.display().to_string()}),
            &cancel
        )
        .is_err()
    );
    assert_eq!(fs::read(&saved)?, bytes);
    wb.dispatch(&json!({"op":"edit","id":id,"text":null}), &cancel)?;
    let restored = wb.dispatch(
        &json!({"op":"load_draft","path":saved.display().to_string()}),
        &cancel,
    )?;
    assert_eq!(restored["accepted"], 1);
    assert_eq!(restored["detail"]["t"], "你好 %1");
    assert_eq!(fs::read(source.join("texts/en_US.lang"))?, original);
    fs::write(source.join("texts/en_US.lang"), b"test.key=Changed %1\n")?;
    wb.dispatch(
        &json!({"op":"scan","path":source.display().to_string(),"from":"en_US","to":"zh_CN"}),
        &cancel,
    )?;
    assert!(
        wb.dispatch(
            &json!({"op":"load_draft","path":saved.display().to_string()}),
            &cancel
        )
        .is_err()
    );
    assert_eq!(wb.snapshot("")["accepted"], 0);
    assert_eq!(fs::read(&saved)?, bytes);
    Ok(())
}
