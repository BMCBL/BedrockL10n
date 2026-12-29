use anyhow::Result;
use bedrock_l10n_native::{catalog, engine, io::Source, provider, workbench::Workbench};
use bedrock_leveldb::{Db, LevelDbOpenOptions, WriteOptions};
use bedrock_nbt::{NbtTag as T, parse_root, serialize_root};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    sync::atomic::AtomicBool,
    thread,
};
fn flag() -> AtomicBool {
    AtomicBool::new(false)
}
fn group<const N: usize>(a: [(&str, T); N]) -> T {
    T::Compound(a.into_iter().map(|(k, v)| (k.into(), v)).collect())
}
fn st(s: &str) -> T {
    T::String(s.into())
}
fn source(dir: &Path) -> Result<Source> {
    Source::open(dir, &flag())
}
fn pack(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir.join("texts"))?;
    fs::create_dir_all(dir.join("dialogue"))?;
    fs::write(
        dir.join("texts/en_US.lang"),
        "\u{feff}## header\r\nhello=Welcome §a%1§r\t# keep\r\nnew=New Line\r\n",
    )?;
    fs::write(
        dir.join("texts/zh_CN.lang"),
        "## target\r\nhello=旧 §a%1§r\t# note\r\nother=不修改\r\n",
    )?;
    fs::write(dir.join("texts/languages.json"), "[\"en_US\"]")?;
    fs::write(
        dir.join("manifest.json"),
        r#"{"header":{"name":"experience.title","description":"A little island","uuid":"unchanged"},"format_version":2}"#,
    )?;
    fs::write(
        dir.join("dialogue/scene.json"),
        serde_json::to_vec(
            &json!({"minecraft:npc_dialogue":{"scenes":[{"scene_tag":"s1","npc_name":"Guide","text":{"rawtext":[{"text":"Good morning"},{"translate":"key","with":{"rawtext":[{"text":"friend"}]}},{"selector":"@p"}]},"buttons":[{"name":"Start","commands":["/say hello"]}]}]}}),
        )?,
    )?;
    Ok(())
}
#[test]
fn pack_archive_roundtrip_and_compare() -> Result<()> {
    let t = tempfile::tempdir()?;
    let dir = t.path().join("pack");
    pack(&dir)?;
    let src = source(&dir)?;
    let raw = fs::read(dir.join("texts/en_US.lang"))?;
    let mut c = engine::scan(&src, "en_US", "zh_CN", &flag())?;
    assert_eq!(c.rows.len(), 7);
    for row in &mut c.rows {
        let s = match row.original.as_str() {
            "Welcome §a%1§r" => {
                assert_eq!(row.existing.as_deref(), Some("旧 §a%1§r"));
                "欢迎 §a%1§r"
            }
            "New Line" => "新行",
            "Start" => "出发",
            "friend" => "朋友",
            _ => continue,
        };
        row.translation = Some(s.into())
    }
    let out = t.path().join("translated.mcpack");
    engine::export(&src, &out, &c, &flag())?;
    let copy = source(&out)?;
    assert_eq!(fs::read(copy.root.join("texts/en_US.lang"))?, raw);
    assert_eq!(
        fs::read_to_string(copy.root.join("texts/zh_CN.lang"))?,
        "## target\r\nhello=欢迎 §a%1§r\t# note\r\nother=不修改\r\nnew=新行\r\n"
    );
    let j: Value = serde_json::from_slice(&fs::read(copy.root.join("dialogue/scene.json"))?)?;
    assert_eq!(
        j.pointer("/minecraft:npc_dialogue/scenes/0/buttons/0/commands/0"),
        Some(&json!("/say hello"))
    );
    assert_eq!(
        j.pointer("/minecraft:npc_dialogue/scenes/0/buttons/0/name"),
        Some(&json!("出发"))
    );
    assert_eq!(
        j.pointer("/minecraft:npc_dialogue/scenes/0/text/rawtext/1/translate"),
        Some(&json!("key"))
    );
    let langs: Vec<String> =
        serde_json::from_slice(&fs::read(copy.root.join("texts/languages.json"))?)?;
    assert_eq!(langs, ["en_US", "zh_CN"]);
    assert_eq!(fs::read(dir.join("texts/en_US.lang"))?, raw);
    assert!(fs::read_to_string(dir.join("texts/zh_CN.lang"))?.contains("旧"));
    Ok(())
}
fn make_world(root: &Path) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>)> {
    fs::create_dir_all(root.join("db"))?;
    let db = Db::open(
        root.join("db"),
        LevelDbOpenOptions {
            create_if_missing: true,
            ..Default::default()
        },
    )?;
    let mut sign = vec![0; 8];
    sign.push(0x31);
    let mut actor = b"actorprefix".to_vec();
    actor.extend_from_slice(&4242u64.to_le_bytes());
    let mut s = serialize_root(&group([
        ("id", st("Sign")),
        ("x", T::Int(-12)),
        ("Text", st("Old sign")),
        ("Author", st("Do not touch")),
    ]))?;
    s.extend(serialize_root(&group([
        ("id", st("HangingSign")),
        (
            "FrontText",
            group([(
                "Text",
                st(r#"{"rawtext":[{"text":"Front"},{"selector":"@p"}]}"#),
            )]),
        ),
        ("BackText", group([("Text", st("Reverse"))])),
    ]))?);
    let a = serialize_root(&group([
        ("identifier", st("minecraft:villager")),
        ("CustomName", st("Map guide")),
        ("StorageKey", T::ByteString(vec![255, 3, 128])),
        ("Score", T::Short(42)),
        (
            "Items",
            T::List(vec![group([(
                "tag",
                group([
                    (
                        "display",
                        group([
                            ("Name", st("Compass")),
                            ("Lore", T::List(vec![st("North")])),
                        ]),
                    ),
                    ("pages", T::List(vec![group([("text", st("Page one"))])])),
                ]),
            )])]),
        ),
    ]))?;
    db.put(sign.clone(), s.clone(), WriteOptions::default())?;
    db.put(actor.clone(), a.clone(), WriteOptions::default())?;
    db.put(
        b"player_test".to_vec(),
        vec![9u8, 10, 88],
        WriteOptions::default(),
    )?;
    let bytes = serialize_root(&group([
        ("LevelName", st("Islands")),
        ("SpawnY", T::Int(84)),
    ]))?;
    let mut h = 10u32.to_le_bytes().to_vec();
    h.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    h.extend(bytes);
    fs::write(root.join("level.dat"), h)?;
    fs::write(root.join("levelname.txt"), "Islands")?;
    db.flush()?;
    Ok((sign, actor, s, a))
}
#[test]
fn world_real_leveldb_multiroot_and_actors() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = tmp.path().join("source");
    let (sk, ak, sb, ab) = make_world(&p)?;
    let src = source(&p)?;
    let mut cat = engine::scan(&src, "en_US", "zh_CN", &flag())?;
    for excluded in ["Do not touch", "minecraft:villager", "@p"] {
        assert!(!cat.rows.iter().any(|r| r.original == excluded))
    }
    for (o, t) in [
        ("Front", "正面"),
        ("Old sign", "旧牌"),
        ("Reverse", "背面"),
        ("Map guide", "引路人"),
        ("Compass", "指南针"),
        ("North", "北"),
        ("Page one", "第一页"),
        ("Islands", "群岛"),
    ] {
        cat.rows
            .iter_mut()
            .find(|r| r.original == o)
            .expect(o)
            .translation = Some(t.into())
    }
    let out = tmp.path().join("localized.mcworld");
    engine::export(&src, &out, &cat, &flag())?;
    let cp = source(&out)?;
    let db = Db::open(
        cp.root.join("db"),
        LevelDbOpenOptions {
            read_only: true,
            create_if_missing: false,
            ..Default::default()
        },
    )?;
    let signs = bedrock_nbt::parse_consecutive_roots(&db.get(&sk)?.unwrap())?;
    assert_eq!(signs.len(), 2);
    let repr = format!("{signs:?}");
    assert!(
        repr.contains("正面")
            && repr.contains("旧牌")
            && repr.contains("背面")
            && repr.contains("Do not touch")
            && repr.contains("-12")
    );
    let dst = parse_root(&db.get(&ak)?.unwrap())?;
    let T::Compound(actor) = dst else { panic!() };
    assert_eq!(actor["CustomName"], st("引路人"));
    assert_eq!(actor["StorageKey"], T::ByteString(vec![255, 3, 128]));
    assert_eq!(actor["Score"], T::Short(42));
    assert_eq!(db.get(b"player_test")?.unwrap().as_ref(), [9, 10, 88]);
    assert_eq!(fs::read_to_string(cp.root.join("levelname.txt"))?, "群岛");
    let lv = fs::read(cp.root.join("level.dat"))?;
    assert_eq!(
        u32::from_le_bytes(lv[4..8].try_into()?) as usize,
        lv.len() - 8
    );
    drop(db);
    let before = Db::open(
        p.join("db"),
        LevelDbOpenOptions {
            read_only: true,
            create_if_missing: false,
            ..Default::default()
        },
    )?;
    assert_eq!(before.get(&sk)?.unwrap(), sb);
    assert_eq!(before.get(&ak)?.unwrap(), ab);
    Ok(())
}
#[test]
fn stale_draft_overwrite_and_cancel_leave_no_output() -> Result<()> {
    let d = tempfile::tempdir()?;
    let dir = d.path().join("src");
    pack(&dir)?;
    let src = source(&dir)?;
    let mut c = engine::scan(&src, "en_US", "zh_CN", &flag())?;
    let row = c
        .rows
        .iter_mut()
        .find(|r| r.original == "New Line")
        .unwrap();
    row.translation = Some("新行".into());
    assert!(engine::export(&src, &dir.join("nested"), &c, &flag()).is_err());
    let out = d.path().join("out");
    fs::create_dir(&out)?;
    assert!(engine::export(&src, &out, &c, &flag()).is_err());
    let free = d.path().join("new");
    assert!(engine::export(&src, &free, &c, &AtomicBool::new(true)).is_err());
    fs::write(dir.join("texts/en_US.lang"), "new=Changed\n")?;
    assert!(engine::export(&src, &free, &c, &flag()).is_err());
    assert!(!free.exists());
    Ok(())
}
#[test]
fn rejects_unsafe_archive_path() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bad.zip");
    let mut z = zip::ZipWriter::new(fs::File::create(&path)?);
    z.start_file("../outside.bin", zip::write::SimpleFileOptions::default())?;
    z.write_all(b"fixture")?;
    z.finish()?;
    assert!(source(&path).is_err());
    assert!(!dir.path().join("outside.bin").exists());
    Ok(())
}
#[test]
fn format_and_language_constraints() {
    for (a, b) in [
        ("%1 %s", "%s %1"),
        ("§aHello§r", "Hello"),
        ("Hello\nthere", "Hi there"),
        ("Go @p", "Go @a"),
        ("{player}", "{}"),
    ] {
        assert!(catalog::validate(a, b).is_err())
    }
    assert!(catalog::validate("§aWelcome %1§r", "§a欢迎 %1§r").is_ok());
    assert!(!catalog::locale("../zh_CN"));
}
fn mock(status: &str, body: Value) -> (String, thread::JoinHandle<String>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let u = format!("http://{}/v1/chat/completions", l.local_addr().unwrap());
    let st = status.to_owned();
    let t = thread::spawn(move || {
        let (mut conn, _) = l.accept().unwrap();
        let mut data = Vec::new();
        loop {
            let mut b = [0; 2048];
            let n = conn.read(&mut b).unwrap();
            assert!(n > 0);
            data.extend_from_slice(&b[..n]);
            if let Some(i) = data.windows(4).position(|s| s == b"\r\n\r\n") {
                let h = String::from_utf8_lossy(&data[..i]).to_lowercase();
                let len = h
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .unwrap()
                    .trim()
                    .parse::<usize>()
                    .unwrap();
                if data.len() >= i + 4 + len {
                    break;
                }
            }
        }
        let reply = body.to_string();
        write!(conn,"HTTP/1.1 {st}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",reply.len(),reply).unwrap();
        String::from_utf8(data).unwrap()
    });
    (u, t)
}
#[test]
fn compatible_model_is_opt_in_and_suggestions_need_acceptance() -> Result<()> {
    let t = tempfile::tempdir()?;
    let dir = t.path().join("fixture");
    pack(&dir)?;
    let mut w = Workbench::default();
    w.dispatch(
        &json!({"op":"scan","path":dir,"from":"en_US","to":"zh_CN"}),
        &flag(),
    )?;
    let row = w.dispatch(&json!({"op":"page","p":0,"q":"Good morning"}), &flag())?;
    let id = row["rows"][0]["id"].clone();
    let (url, h) = mock(
        "200 OK",
        json!({"choices":[{"message":{"content":"[\"早上好\"]"}}]}),
    );
    let mut task = json!({"op":"ai","url":url,"model":"test-model","consent":false});
    assert!(w.dispatch(&task, &flag()).is_err());
    task["consent"] = json!(true);
    let result = w.dispatch(&task, &flag())?;
    let sent = h.join().unwrap();
    assert!(sent.contains("Good morning"));
    assert!(!sent.contains("scene.json") && !sent.contains("Welcome"));
    assert_eq!(result["rows"][0]["s"], "早上好");
    assert_eq!(result["accepted"], 0);
    let res = w.dispatch(&json!({"op":"edit","id":id,"text":"早安"}), &flag())?;
    assert_eq!(res["accepted"], 1);
    Ok(())
}
#[test]
fn ai_protocol_rejects_bad_placeholders_and_rate_limits() -> Result<()> {
    let (url, h) = mock(
        "200 OK",
        json!({"choices":[{"message":{"content":"[\"不带占位符\"]"}}]}),
    );
    assert!(
        provider::propose(
            &url,
            "compatible",
            "en_US",
            "zh_CN",
            &["Welcome %1".into()],
            true,
            None,
            &flag()
        )
        .is_err()
    );
    h.join().unwrap();
    let (url, h) = mock("429 Too Many Requests", json!({}));
    let err = provider::propose(
        &url,
        "compatible",
        "en_US",
        "zh_CN",
        &["Test".into()],
        true,
        None,
        &flag(),
    )
    .unwrap_err();
    assert!(err.to_string().contains("429"));
    h.join().unwrap();
    Ok(())
}
#[test]
#[ignore = "requires public translation service; exclusively synthetic text"]
fn bilibili_public_single_fixture() -> Result<()> {
    let t = provider::propose(
        provider::BILI_URL,
        provider::BILI_MODEL,
        "en_US",
        "zh_CN",
        &["Walk to the glass gate.".into()],
        true,
        None,
        &flag(),
    )?;
    println!("synthetic Bilibili result: {}", t[0]);
    assert!(t[0].chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)));
    Ok(())
}
