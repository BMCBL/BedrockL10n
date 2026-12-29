use anyhow::Result;
use bedrock_l10n_native::{language::warning, provider};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::atomic::AtomicBool,
    thread,
};
fn fake(replies: Vec<&str>) -> (String, thread::JoinHandle<Vec<String>>) {
    let bind = TcpListener::bind("127.0.0.1:0").unwrap();
    let u = format!("http://{}/v1/chat/completions", bind.local_addr().unwrap());
    let results = replies.into_iter().map(str::to_string).collect::<Vec<_>>();
    let h = thread::spawn(move || {
        let mut prompts = vec![];
        for result in results {
            let (mut c, _) = bind.accept().unwrap();
            let mut bytes = vec![];
            loop {
                let mut buf = [0; 4096];
                let n = c.read(&mut buf).unwrap();
                assert_ne!(n, 0);
                bytes.extend_from_slice(&buf[..n]);
                if let Some(cr) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
                    let h = String::from_utf8_lossy(&bytes[..cr]).to_lowercase();
                    let len = h
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .unwrap()
                        .trim()
                        .parse::<usize>()
                        .unwrap();
                    if bytes.len() >= cr + 4 + len {
                        let body: Value =
                            serde_json::from_slice(&bytes[cr + 4..cr + 4 + len]).unwrap();
                        prompts.push(body.to_string());
                        break;
                    }
                }
            }
            let body=json!({"choices":[{"message":{"content":serde_json::to_string(&[result]).unwrap()}}]}).to_string();
            write!(c,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{}",body.len(),body).unwrap();
        }
        prompts
    });
    (u, h)
}
#[test]
fn retry_only_once_and_keep_identifiers() -> Result<()> {
    let s = "Open the gate。鍵を探して。§aminecraft:stone§r".to_string();
    let (u, h) = fake(vec![
        "打开门，鍵を探して。⟪B0⟫⟪B1⟫⟪B2⟫",
        "打开门，寻找钥匙。⟪B0⟫⟪B1⟫⟪B2⟫",
    ]);
    let v = provider::propose(
        &u,
        "mock",
        "en_US",
        "zh_CN",
        std::slice::from_ref(&s),
        true,
        None,
        &AtomicBool::new(false),
    )?;
    let prompts = h.join().unwrap();
    assert_eq!(prompts.len(), 2);
    assert!(!prompts.iter().any(|p| p.contains("minecraft:stone")));
    assert!(prompts[1].contains("不要漏译"));
    assert_eq!(v, ["打开门，寻找钥匙。§aminecraft:stone§r"]);
    Ok(())
}
#[test]
fn still_ambiguous_is_marked_for_human_after_one_retry() -> Result<()> {
    let s = "Open the gate 鍵を探して";
    let (u, h) = fake(vec!["开门 鍵を探して", "开门 鍵を探して"]);
    let out = provider::propose(
        &u,
        "mock",
        "en_US",
        "zh_CN",
        &[s.into()],
        true,
        None,
        &AtomicBool::new(false),
    )?;
    assert_eq!(h.join().unwrap().len(), 2);
    assert!(warning(s, &out[0], "zh_CN").is_some());
    Ok(())
}
#[test]
#[ignore = "real endpoint, synthetic content only"]
fn public_bili_mixed() -> Result<()> {
    let s = "Open the gate. 鍵を探してください。 %1".to_owned();
    let out = provider::propose(
        provider::BILI_URL,
        provider::BILI_MODEL,
        "en_US",
        "zh_CN",
        std::slice::from_ref(&s),
        true,
        None,
        &AtomicBool::new(false),
    )?;
    println!("Synthetic mixed result: {}", out[0]);
    assert!(out[0].contains("%1"));
    assert!(warning(&s, &out[0], "zh_CN").is_none());
    Ok(())
}
