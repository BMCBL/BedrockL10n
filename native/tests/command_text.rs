use anyhow::Result;
use bedrock_l10n_native::{
    catalog::{Catalog, Visit},
    nbt,
};
use bedrock_nbt::{NbtTag as T, parse_root, serialize_root};
use serde_json::Value;
fn command(s: &str) -> Vec<u8> {
    serialize_root(&T::Compound(
        [
            ("id".into(), T::String("CommandBlock".into())),
            ("Command".into(), T::String(s.into())),
            ("x".into(), T::Int(-330)),
        ]
        .into_iter()
        .collect(),
    ))
    .unwrap()
}
#[test]
fn command_rawtext_only_preserves_semantics() -> Result<()> {
    for prefix in [
        "/tellraw @a[tag=gate] ",
        "titleraw @p actionbar ",
        "/execute @e[tag=Gate] ~ ~-1 ~ detect ~ ~-2 ~ stone 0 tellraw @a ",
        "/execute @s 10 64 -4 titleraw @p subtitle ",
        "/execute as @s at @s if entity @e[tag=Gate] run titleraw @p actionbar ",
        "/execute positioned 10 64 -4 unless block ~ ~-1 ~ stone run execute as @s run tellraw @a ",
    ] {
        let full = format!(
            "{prefix}{}",
            r#"{"rawtext":[{"text":"Welcome §a%1§r"},{"translate":"key.title","with":{"rawtext":[{"selector":"@p"}]}},{"score":{"name":"@s","objective":"test"}}]}"#
        );
        let bytes = command(&full);
        let mut v = Visit::new(None)?;
        assert!(nbt::record(&bytes, "loc", &mut v)?.is_none());
        assert_eq!(v.rows.len(), 1);
        assert_eq!(v.rows[0].original, "Welcome §a%1§r");
        v.rows[0].translation = Some("欢迎 §a%1§r".into());
        let cat = Catalog {
            schema: 1,
            from: "en_US".into(),
            to: "zh_CN".into(),
            warnings: vec![],
            rows: v.rows,
        };
        let mut v = Visit::new(Some(&cat))?;
        let new = nbt::record(&bytes, "loc", &mut v)?.unwrap();
        v.finish()?;
        let T::Compound(m) = parse_root(&new)? else {
            panic!()
        };
        let T::String(cmd) = &m["Command"] else {
            panic!()
        };
        assert!(cmd.starts_with(prefix));
        let obj: Value = serde_json::from_str(&cmd[prefix.len()..])?;
        assert_eq!(obj["rawtext"][1]["translate"], "key.title");
        assert_eq!(obj["rawtext"][2]["score"]["objective"], "test");
        assert_eq!(obj["rawtext"][0]["text"], "欢迎 §a%1§r");
        assert_eq!(m["x"], T::Int(-330))
    }
    Ok(())
}
#[test]
fn unknown_command_never_leaks_to_catalog_or_model() -> Result<()> {
    for command_text in [
        r#"/execute if custom_script unknown run tellraw @a {"rawtext":[{"text":"not selected"}]}"#,
        r#"/setblock 1 2 3 stone"#,
        r#"/say Hello"#,
        r#"/tellraw @a {broken"#,
    ] {
        let mut v = Visit::new(None)?;
        assert!(nbt::record(&command(command_text), "source", &mut v)?.is_none());
        assert!(v.rows.is_empty());
        assert!(!v.warnings.iter().any(|s| s.contains(command_text)))
    }
    Ok(())
}
