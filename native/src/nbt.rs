//! Bedrock NBT decoding belongs entirely to BMCBL's bedrock-nbt crate.
//! Borrowed text views identify the exact payload to patch, preserving unrelated bytes.
use crate::{
    catalog::{Visit, esc},
    pack,
};
use anyhow::{Context, Result, ensure};
use bedrock_nbt::{NbtReader, NbtRef as R};
use std::borrow::Cow;
fn visible_command(s: &str, loc: &str, v: &mut Visit) -> Result<Option<String>> {
    let Some(end) = crate::command::message_start(s) else {
        v.warn(format!("{loc}：不是支持的显示命令，原样保留"));
        return Ok(None);
    };
    let body = &s[end..];
    let Ok(mut obj) = serde_json::from_str::<serde_json::Value>(body) else {
        v.warn(format!("{loc}：命令的 rawtext JSON 不规范，已跳过"));
        return Ok(None);
    };
    if !obj.get("rawtext").is_some_and(|t| t.is_array()) {
        return Ok(None);
    }
    if pack::replace_json_text(&mut obj, loc, v)? {
        Ok(Some(format!(
            "{}{}{}",
            &s[..end],
            serde_json::to_string(&obj)?,
            &body[body.trim_end().len()..]
        )))
    } else {
        Ok(None)
    }
}
fn walk(
    node: &R,
    path: &mut Vec<String>,
    id: &str,
    root: &[u8],
    loc: &str,
    v: &mut Visit,
    patch: &mut Vec<(usize, usize, String)>,
) -> Result<()> {
    match node {
        R::Compound(m) => {
            let id = m
                .iter()
                .find_map(|(k, n)| {
                    if k == "id" || k == "identifier" {
                        if let R::String(s) = n {
                            Some(s.as_ref())
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
                .unwrap_or(id);
            for (k, n) in m {
                path.push(k.to_string());
                walk(n, path, id, root, loc, v, patch)?;
                path.pop();
            }
        }
        R::List(a) => {
            for (i, n) in a.iter().enumerate() {
                path.push(i.to_string());
                walk(n, path, id, root, loc, v, patch)?;
                path.pop();
            }
        }
        R::String(Cow::Borrowed(text)) => {
            let name = path.last().map(String::as_str).unwrap_or("");
            let has = |p: &str| path.iter().any(|s| s == p);
            let id = id.to_ascii_lowercase();
            let command = name == "Command"
                && matches!(
                    id.as_str(),
                    "commandblock"
                        | "minecraft:command_block"
                        | "minecraft:chain_command_block"
                        | "minecraft:repeating_command_block"
                        | "minecraft:command_block_minecart"
                );
            let kind = if command {
                "命令方块显示文本"
            } else if name == "Text"
                && (id.ends_with("sign") || has("FrontText") || has("BackText"))
            {
                "告示牌"
            } else if name == "CustomName" {
                "实体/容器名称"
            } else if name == "Name" && has("display") {
                "物品名称"
            } else if has("Lore") && has("display") && name.parse::<usize>().is_ok() {
                "物品说明"
            } else if has("pages") && name == "text" {
                "书页"
            } else if name == "LevelName" && path.len() == 1 {
                "世界名称"
            } else {
                return Ok(());
            };
            let key = format!(
                "{loc}/{}",
                path.iter().map(|s| esc(s)).collect::<Vec<_>>().join("/")
            );
            let out = if command {
                visible_command(text, &key, v)?
            } else if text.trim_start().starts_with(['{', '[']) {
                if let Ok(mut obj) = serde_json::from_str(text) {
                    if pack::replace_json_text(&mut obj, &key, v)? {
                        Some(serde_json::to_string(&obj)?)
                    } else {
                        None
                    }
                } else {
                    v.warn(format!("{key}：格式文本不可解析"));
                    None
                }
            } else {
                v.leaf(&key, kind, text, None)?
            };
            if let Some(s) = out {
                let offset = (text.as_ptr() as usize)
                    .checked_sub(root.as_ptr() as usize)
                    .context("unexpected borrowed string")?;
                ensure!(
                    offset >= 2
                        && offset + text.len() <= root.len()
                        && s.len() <= u16::MAX as usize,
                    "invalid replacement"
                );
                let start = offset - 2;
                ensure!(
                    u16::from_le_bytes(root[start..offset].try_into()?) as usize == text.len(),
                    "payload not a Bedrock string"
                );
                patch.push((start, offset + text.len(), s));
            }
        }
        _ => {}
    }
    Ok(())
}
pub fn record(bytes: &[u8], loc: &str, v: &mut Visit) -> Result<Option<Vec<u8>>> {
    ensure!(bytes.len() <= 32 * 1024 * 1024, "NBT record too large");
    let mut offset = 0;
    let mut root = 0;
    let mut edits = vec![];
    while offset < bytes.len() {
        let rd = NbtReader::new(&bytes[offset..]);
        let (_, n) = rd.parse_root_with_consumed()?;
        ensure!(
            n > 0 && n <= bytes.len() - offset,
            "invalid NBT root length"
        );
        let view = NbtReader::new(&bytes[offset..offset + n]).parse_root_ref()?;
        walk(
            &view,
            &mut vec![],
            "",
            bytes,
            &format!("{loc}#{root}"),
            v,
            &mut edits,
        )?;
        offset += n;
        root += 1;
    }
    if edits.is_empty() {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut pos = 0;
    for (s, e, t) in edits {
        ensure!(pos <= s, "overlapping NBT replacements");
        out.extend_from_slice(&bytes[pos..s]);
        out.extend_from_slice(&(t.len() as u16).to_le_bytes());
        out.extend_from_slice(t.as_bytes());
        pos = e
    }
    out.extend_from_slice(&bytes[pos..]);
    Ok(Some(out))
}
