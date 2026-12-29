use crate::catalog::{Visit, esc};
use anyhow::{Result, ensure};
use serde_json::Value as V;
use std::{collections::BTreeMap, fs, path::Path};
pub(crate) fn replace_json_text(v: &mut V, loc: &str, vis: &mut Visit) -> Result<bool> {
    fn node(n: &mut V, loc: &str, vis: &mut Visit) -> Result<bool> {
        let mut ch = false;
        if let Some(t) = n.get_mut("text") {
            if let Some(s) = t.as_str() {
                if let Some(out) = vis.leaf(&format!("{loc}/text"), "rawtext", s, None)? {
                    *t = V::String(out);
                    ch = true;
                }
            }
        }
        if let Some(w) = n.get_mut("with") {
            if let Some(a) = w.as_array_mut() {
                for (i, v) in a.iter_mut().enumerate() {
                    if v.is_object() {
                        ch |= node(v, &format!("{loc}/with/{i}"), vis)?;
                    }
                }
            } else {
                ch |= replace_json_text(w, &format!("{loc}/with"), vis)?;
            }
        }
        if n.get("rawtext").is_some() {
            ch |= replace_json_text(n, loc, vis)?;
        }
        Ok(ch)
    }
    let mut changed = false;
    if let Some(a) = v.get_mut("rawtext").and_then(V::as_array_mut) {
        for (i, n) in a.iter_mut().enumerate() {
            changed |= node(n, &format!("{loc}/rawtext/{i}"), vis)?;
        }
    }
    Ok(changed)
}
fn literal(v: &mut V, loc: &str, kind: &str, vis: &mut Visit) -> Result<bool> {
    if let Some(s) = v.as_str() {
        if let Some(s) = vis.leaf(loc, kind, s, None)? {
            *v = V::String(s);
            return Ok(true);
        }
    } else {
        return replace_json_text(v, loc, vis);
    }
    Ok(false)
}
pub fn json(p: &Path, rel: &str, write: bool, vis: &mut Visit) -> Result<()> {
    let b = fs::read(p)?;
    let mut data: V = match serde_json::from_slice(b.strip_prefix(&[239, 187, 191]).unwrap_or(&b)) {
        Ok(v) => v,
        Err(_) => {
            vis.warn(format!("{rel}: 非标准 JSON/JSONC，已保留"));
            return Ok(());
        }
    };
    let mut ch = false;
    if p.file_name().is_some_and(|x| x == "manifest.json") {
        for k in ["name", "description"] {
            if let Some(v) = data.pointer_mut(&format!("/header/{k}")) {
                if v.as_str().is_some_and(|s| {
                    (s.contains('.') || s.contains(':'))
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
                }) {
                    continue;
                }
                ch |= literal(v, &format!("{rel}#/header/{k}"), "包信息", vis)?
            }
        }
    }
    if let Some(scenes) = data
        .pointer_mut("/minecraft:npc_dialogue/scenes")
        .and_then(V::as_array_mut)
    {
        for (i, scene) in scenes.iter_mut().enumerate() {
            for k in ["npc_name", "text"] {
                if let Some(v) = scene.get_mut(k) {
                    ch |= literal(v, &format!("{rel}#/scenes/{i}/{k}"), "NPC 对话", vis)?
                }
            }
            if let Some(bs) = scene.get_mut("buttons").and_then(V::as_array_mut) {
                for (j, b) in bs.iter_mut().enumerate() {
                    if let Some(v) = b.get_mut("name") {
                        ch |= literal(
                            v,
                            &format!("{rel}#/scenes/{i}/buttons/{j}/name"),
                            "对话按钮",
                            vis,
                        )?
                    }
                }
            }
        }
    }
    if ch && write {
        fs::write(p, serde_json::to_vec_pretty(&data)?)?
    }
    Ok(())
}
struct Line<'a> {
    key: &'a str,
    value: &'a str,
    start: usize,
    end: usize,
}
fn lines(s: &str) -> Result<BTreeMap<&str, Line<'_>>> {
    let mut out = BTreeMap::new();
    let mut pos = 0;
    for l in s.split_inclusive('\n') {
        let line = l.trim_end_matches(['\n', '\r']);
        let trimmed = line.trim_start_matches('\u{feff}');
        if !trimmed.trim_start().starts_with('#') {
            if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim();
                if !key.is_empty() {
                    let ep = v.find("\t#").or_else(|| v.find("##")).unwrap_or(v.len());
                    let index = pos + (line.len() - trimmed.len()) + k.len() + 1;
                    ensure!(
                        out.insert(
                            key,
                            Line {
                                key,
                                value: &v[..ep],
                                start: index,
                                end: index + ep
                            }
                        )
                        .is_none(),
                        "重复语言键：{key}"
                    );
                }
            }
        }
        pos += l.len();
    }
    Ok(out)
}
pub fn lang(p: &Path, rel: &str, to: &str, write: bool, vis: &mut Visit) -> Result<()> {
    let src = fs::read_to_string(p)?;
    let target = p.with_file_name(format!("{to}.lang"));
    let old = if target.exists() {
        Some(fs::read_to_string(&target)?)
    } else {
        None
    };
    let oldlines = lines(old.as_deref().unwrap_or(""))?;
    let srclines = lines(&src)?;
    let mut patches = vec![];
    let mut extra = vec![];
    for (k, l) in &srclines {
        let existing = oldlines.get(k).map(|l| l.value);
        if let Some(out) = vis.leaf(&format!("{rel}#{}", esc(k)), "语言条目", l.value, existing)?
        {
            ensure!(
                !out.contains(['\r', '\n']) && !out.contains("\t#") && !out.contains("##"),
                "译文不能插入语言行或注释"
            );
            if old.is_some() {
                if let Some(t) = oldlines.get(k) {
                    patches.push((t.start, t.end, out))
                } else {
                    extra.push((l.key.to_owned(), out))
                }
            } else {
                patches.push((l.start, l.end, out))
            }
        }
    }
    if write && (!patches.is_empty() || !extra.is_empty()) {
        let mut text = old.unwrap_or(src);
        patches.sort_by_key(|x| std::cmp::Reverse(x.0));
        for (s, e, v) in patches {
            text.replace_range(s..e, &v)
        }
        let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
        for (k, v) in extra {
            if !text.ends_with('\n') {
                text.push_str(nl)
            }
            text.push_str(&format!("{k}={v}{nl}"))
        }
        fs::write(&target, text)?;
        let ls = p.with_file_name("languages.json");
        let mut langs: Vec<String> = if ls.exists() {
            serde_json::from_slice(&fs::read(&ls)?)?
        } else {
            vec![p.file_stem().unwrap().to_string_lossy().to_string()]
        };
        if !langs.iter().any(|s| s == to) {
            langs.push(to.into());
            fs::write(ls, serde_json::to_vec_pretty(&langs)?)?
        }
    }
    Ok(())
}
