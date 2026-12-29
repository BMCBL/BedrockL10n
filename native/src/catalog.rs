use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: String,
    pub location: String,
    pub kind: String,
    pub original: String,
    pub existing: Option<String>,
    pub translation: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    pub schema: u8,
    pub from: String,
    pub to: String,
    pub rows: Vec<Entry>,
    pub warnings: Vec<String>,
}
pub fn locale(s: &str) -> bool {
    (2..=20).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}
pub fn digest(s: &[u8]) -> String {
    Sha256::digest(s)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
static PROTECTED: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"§.|\r\n|\n|\\[nrt]|%%|%(?:[0-9]+\$)?[-+#0-9.]*[sdif]|%[0-9]+|\{[a-zA-Z0-9_.:-]+\}|@[pares](?:\[[^\]\r\n]*\])?").unwrap()
});
pub fn validate(a: &str, b: &str) -> Result<()> {
    ensure!(
        !b.trim().is_empty() && b.len() <= 12000 && !b.contains('\0'),
        "译文为空、过长或包含空字符"
    );
    let tokens = |s: &str| {
        PROTECTED
            .find_iter(s)
            .map(|m| m.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    ensure!(
        tokens(a) == tokens(b) && crate::language::same_protected(a, b),
        "请按原顺序保留 ID、数字、占位符、换行、选择器及 § 格式码"
    );
    Ok(())
}
pub struct Visit<'a> {
    pub rows: Vec<Entry>,
    pub edits: BTreeMap<String, &'a Entry>,
    pub used: BTreeSet<String>,
    pub warnings: Vec<String>,
}
impl<'a> Visit<'a> {
    pub fn new(c: Option<&'a Catalog>) -> Result<Self> {
        let mut edits = BTreeMap::new();
        if let Some(c) = c {
            ensure!(
                c.schema == 1 && c.rows.len() <= 200_000,
                "草稿版本或条目数无效"
            );
            for r in c.rows.iter().filter(|r| r.translation.is_some()) {
                validate(&r.original, r.translation.as_deref().unwrap())?;
                ensure!(edits.insert(r.id.clone(), r).is_none(), "草稿有重复 ID");
            }
        }
        Ok(Self {
            rows: vec![],
            edits,
            used: BTreeSet::new(),
            warnings: vec![],
        })
    }
    pub fn leaf(
        &mut self,
        loc: &str,
        kind: &str,
        source: &str,
        existing: Option<&str>,
    ) -> Result<Option<String>> {
        if source.trim().is_empty() {
            return Ok(None);
        }
        if source.len() > 12000 {
            self.warn(format!("{loc}: 文本超过 12 KiB，已保留"));
            return Ok(None);
        }
        let id = digest(loc.as_bytes());
        if let Some(e) = self.edits.get(&id) {
            ensure!(
                e.original == source && e.existing.as_deref() == existing,
                "原文或已有译文发生变化：{loc}"
            );
            ensure!(self.used.insert(id.clone()), "重复位置：{loc}");
            return Ok(e.translation.clone());
        }
        ensure!(self.rows.len() < 200_000, "文本条目超过20万，请拆分项目");
        self.rows.push(Entry {
            id,
            location: loc.into(),
            kind: kind.into(),
            original: source.into(),
            existing: existing.map(str::to_owned),
            translation: None,
        });
        Ok(None)
    }
    pub fn warn(&mut self, s: String) {
        if self.warnings.len() < 200 {
            self.warnings.push(s)
        }
    }
    pub fn finish(&self) -> Result<()> {
        ensure!(
            self.used.len() == self.edits.len(),
            "有已修改条目找不到，原始资源已变化，未发布输出"
        );
        Ok(())
    }
}
pub fn esc(s: &str) -> String {
    s.replace('~', "~0").replace('/', "~1")
}
