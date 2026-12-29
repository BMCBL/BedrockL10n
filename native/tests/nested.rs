use anyhow::Result;
use bedrock_l10n_native::{
    catalog::{Catalog, Visit},
    nbt,
};
use bedrock_nbt::{NbtTag as T, parse_root, serialize_root};
use serde_json::{Value, json};
#[test]
fn nested_execute_and_with_array_visible_leaves_only() -> Result<()> {
    let prefix = "/execute @s ~1 ~-2 ~ detect ~ ~-1 ~ stone 0 execute as @e[tag=start] at @s run tellraw @a ";
    let payload = json!({"rawtext":[{"translate":"chapter.1.key","with":[{"rawtext":[{"text":"Join now"},{"selector":"@p"}]}, {"text":"Hello","extra":{"text":"not displayable here"}}, "map.internal.id",{"score":{"name":"@s","objective":"hud"}}]}]});
    let tag = T::Compound(
        [
            ("id".into(), T::String("CommandBlock".into())),
            ("Command".into(), T::String(format!("{prefix}{payload}"))),
        ]
        .into_iter()
        .collect(),
    );
    let bytes = serialize_root(&tag)?;
    let mut v = Visit::new(None)?;
    nbt::record(&bytes, "bin", &mut v)?;
    assert_eq!(
        v.rows
            .iter()
            .map(|r| r.original.as_str())
            .collect::<Vec<_>>(),
        ["Join now", "Hello"]
    );
    for r in &mut v.rows {
        r.translation = Some("译文".into())
    }
    let cat = Catalog {
        schema: 1,
        from: "en_US".into(),
        to: "zh_CN".into(),
        rows: v.rows,
        warnings: vec![],
    };
    let mut w = Visit::new(Some(&cat))?;
    let new = nbt::record(&bytes, "bin", &mut w)?.unwrap();
    w.finish()?;
    let T::Compound(m) = parse_root(&new)? else {
        panic!()
    };
    let T::String(cmd) = &m["Command"] else {
        panic!()
    };
    let s = cmd.strip_prefix(prefix).unwrap();
    let v: Value = serde_json::from_str(s)?;
    let with = &v["rawtext"][0]["with"];
    assert_eq!(with[2], "map.internal.id");
    assert_eq!(with[3]["score"]["objective"], "hud");
    assert_eq!(with[0]["rawtext"][1]["selector"], "@p");
    assert_eq!(with[1]["extra"]["text"], "not displayable here");
    assert_eq!(v["rawtext"][0]["translate"], "chapter.1.key");
    Ok(())
}
