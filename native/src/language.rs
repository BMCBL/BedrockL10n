//! Conservative script hints, not statistical language identification. Never auto-accept a suggestion.
use anyhow::{Result, ensure};
use regex::Regex;
use std::sync::LazyLock;
static LOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"https?://[^\s]+|[a-z][a-z0-9_]*:[a-z0-9_/.:-]+|[A-Za-z0-9_]+(?:[.][A-Za-z0-9_]+)+|§.|\r\n|\n|\\[nrt]|%(?:[0-9]+\$)?[-+#0-9.]*[sdif]|%%|%[0-9]+|\{[a-zA-Z0-9_.:-]+\}|@[pares](?:\[[^\]\r\n]*\])?|[0-9]+(?:[.:/-][0-9]+)*").unwrap()
});
static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z]{2,}").unwrap());
pub fn hint(s: &str) -> &'static str {
    let t = LOCK.replace_all(s, "");
    let a = WORDS.is_match(&t);
    let j = t
        .chars()
        .any(|c| matches!(c,'\u{3041}'..='\u{30ff}'|'\u{ff66}'..='\u{ff9f}'));
    let h = t.chars().any(|c| matches!(c, '\u{3400}'..='\u{9fff}'));
    let k = t.chars().any(|c| matches!(c, '\u{ac00}'..='\u{d7af}'));
    match (a, j, h, k) {
        (true, true, _, _) => "混合：拉丁字母与日语假名",
        (_, true, _, _) => "含日语假名",
        (true, _, true, _) => "混合：拉丁字母与汉字",
        (_, _, _, true) => "含韩文",
        (true, _, _, _) => "拉丁字母，可能为英语",
        (_, _, true, _) => "汉字，中日文需结合语境",
        _ => "语种不确定",
    }
}
pub fn warning(source: &str, out: &str, to: &str) -> Option<&'static str> {
    if !to.to_ascii_lowercase().starts_with("zh") {
        return None;
    }
    let remaining = LOCK.replace_all(out, "");
    if remaining.chars().any(
        |c| matches!(c,'\u{3041}'..='\u{30ff}'|'\u{ff66}'..='\u{ff9f}'|'\u{ac00}'..='\u{d7af}'),
    ) {
        return Some("可能仍含日语或韩语；专名可保留。");
    }
    let lower = source.to_lowercase();
    let words = WORDS
        .find_iter(&remaining)
        .map(|m| m.as_str())
        .filter(|w| {
            w.len() > 2
                && w.chars().any(|c| c.is_ascii_lowercase())
                && lower.contains(&w.to_ascii_lowercase())
        })
        .count();
    if words >= 2
        || (words == 1
            && !remaining
                .chars()
                .any(|c| matches!(c, '\u{3400}'..='\u{9fff}')))
    {
        Some("可能仍有未译外文；请区分专有名词。")
    } else {
        None
    }
}
pub struct Mask {
    pub text: String,
    parts: Vec<String>,
    prefix: String,
}
impl Mask {
    pub fn new(s: &str) -> Self {
        let mut p = "⟪B".to_string();
        while s.contains(&p) {
            p.push('B')
        }
        let mut txt = String::new();
        let mut parts = vec![];
        let mut last = 0;
        for m in LOCK.find_iter(s) {
            txt.push_str(&s[last..m.start()]);
            txt.push_str(&format!("{p}{}⟫", parts.len()));
            parts.push(m.as_str().into());
            last = m.end()
        }
        txt.push_str(&s[last..]);
        Self {
            text: txt,
            parts,
            prefix: p,
        }
    }
    pub fn restore(&self, mut response: String) -> Result<String> {
        let mut last = 0;
        for i in 0..self.parts.len() {
            let token = format!("{}{i}⟫", self.prefix);
            let mut it = response.match_indices(&token);
            let Some((pos, _)) = it.next() else {
                anyhow::bail!("模型改动了占位符或数值，已拒绝建议")
            };
            ensure!(it.next().is_none() && pos >= last, "模型复制或打乱占位符");
            last = pos + token.len();
        }
        for (i, val) in self.parts.iter().enumerate() {
            response = response.replace(&format!("{}{i}⟫", self.prefix), val)
        }
        ensure!(!response.contains(&self.prefix), "模型新增无效占位符");
        Ok(response)
    }
}

pub fn same_protected(source: &str, new: &str) -> bool {
    LOCK.find_iter(source)
        .map(|m| m.as_str())
        .eq(LOCK.find_iter(new).map(|m| m.as_str()))
}
