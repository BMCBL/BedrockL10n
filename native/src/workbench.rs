use crate::{
    catalog::{Catalog, validate},
    engine,
    io::Source,
    provider,
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value as V, json};
use std::{collections::BTreeMap, fs, io::Write, path::Path, sync::atomic::AtomicBool};
#[derive(Default)]
pub struct Workbench {
    src: Option<Source>,
    cat: Option<Catalog>,
    suggestions: BTreeMap<String, String>,
    query: String,
    filter: String,
    selected: Option<String>,
    page: usize,
}
fn val<'a>(v: &'a V, k: &str) -> Result<&'a str> {
    v.get(k).and_then(V::as_str).context("缺少请求字段")
}
const PAGE: usize = 40;
fn preview(s: &str, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out
}
impl Workbench {
    fn indices(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        self.cat
            .iter()
            .flat_map(|c| &c.rows)
            .enumerate()
            .filter(|(_, r)| {
                let suggestion = self.suggestions.get(&r.id);
                let status = match self.filter.as_str() {
                    "pending" => r.translation.is_none() && suggestion.is_none(),
                    "suggested" => r.translation.is_none() && suggestion.is_some(),
                    "accepted" => r.translation.is_some(),
                    "qa" => r.translation.as_ref().or(suggestion).is_some_and(|t| {
                        crate::language::warning(&r.original, t, &self.cat.as_ref().unwrap().to)
                            .is_some()
                    }),
                    _ => true,
                };
                status
                    && (q.is_empty()
                        || [
                            r.original.as_str(),
                            &r.location,
                            &r.kind,
                            r.translation.as_deref().unwrap_or(""),
                            r.existing.as_deref().unwrap_or(""),
                            suggestion.map(String::as_str).unwrap_or(""),
                        ]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&q)))
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn page_indices<'a>(&self, indices: &'a [usize]) -> impl Iterator<Item = usize> + use<'a> {
        indices
            .iter()
            .copied()
            .skip(self.page.saturating_mul(PAGE))
            .take(PAGE)
    }
    pub fn snapshot(&self, msg: &str) -> V {
        let ix = self.indices();
        let pages = ix.len().div_ceil(PAGE);
        let page = self.page.min(pages.saturating_sub(1));
        let members = ix
            .iter()
            .skip(page * PAGE)
            .take(PAGE)
            .copied()
            .collect::<Vec<_>>();
        let cat = self.cat.as_ref();
        let selected = cat.and_then(|c| {
            members
                .iter()
                .copied()
                .find(|i| self.selected.as_deref() == Some(c.rows[*i].id.as_str()))
                .or_else(|| members.first().copied())
        });
        let row = |i: usize, full: bool| {
            let r = &cat.unwrap().rows[i];
            let text = |s: &str, max| if full { s.to_owned() } else { preview(s, max) };
            let qa = r
                .translation
                .as_ref()
                .or_else(|| self.suggestions.get(&r.id))
                .and_then(|t| crate::language::warning(&r.original, t, &cat.unwrap().to));
            json!({"id":r.id, "label":text(&r.location,140),"kind":r.kind,
                "o":text(&r.original,100), "e":r.existing.as_deref().map(|s|text(s,80)),
                "t":r.translation.as_deref().map(|s|text(s,80)),
                "s":self.suggestions.get(&r.id).map(|s|text(s,80)),
                "language":crate::language::hint(&r.original),
                "qa":qa.as_deref().map(|s|text(s,80))})
        };
        let rows = members.iter().map(|i| row(*i, false)).collect::<Vec<_>>();
        json!({"rows":rows,"detail":selected.map(|i|row(i,true)),"page":page,"pages":pages,
            "page_size":PAGE,"from":cat.map(|c|&c.from),"to":cat.map(|c|&c.to),
            "filtered_count":ix.len(),"count":cat.map_or(0,|c|c.rows.len()),
            "accepted":cat.map_or(0,|c|c.rows.iter().filter(|r|r.translation.is_some()).count()),
            "suggestions":self.suggestions.len(),"warnings":cat.map(|c|c.warnings.iter().take(3).collect::<Vec<_>>()),
            "source":self.src.as_ref().map(|s|s.origin.display().to_string()),
            "source_kind":self.src.as_ref().map(|s|if s.root.join("db").join("CURRENT").is_file(){"world"}else{"pack"}),
            "message":msg})
    }
    pub fn dispatch(&mut self, cmd: &V, cancel: &AtomicBool) -> Result<V> {
        let op = val(cmd, "op")?;
        let mut message = String::new();
        match op {
            "scan" => {
                let source = Source::open(Path::new(val(cmd, "path")?), cancel)?;
                let cat = engine::scan(&source, val(cmd, "from")?, val(cmd, "to")?, cancel)?;
                self.src = Some(source);
                self.cat = Some(cat);
                self.suggestions.clear();
                self.query.clear();
                self.filter.clear();
                self.selected = None;
                self.page = 0;
                message = "扫描完成，源文件未修改".into()
            }
            "page" => {
                self.query = val(cmd, "q")?.to_owned();
                if let Some(filter) = cmd["filter"].as_str() {
                    ensure!(
                        matches!(filter, "all" | "pending" | "suggested" | "accepted" | "qa"),
                        "无效筛选"
                    );
                    self.filter = filter.into();
                }
                let ix = self.indices();
                self.page = (cmd["p"].as_u64().unwrap_or(0) as usize)
                    .min(ix.len().div_ceil(PAGE).saturating_sub(1));
                let ids = self.page_indices(&ix).collect::<Vec<_>>();
                let choice = if cmd["edge"] == "last" {
                    ids.last()
                } else {
                    ids.first()
                };
                self.selected =
                    choice.and_then(|i| self.cat.as_ref().map(|c| c.rows[*i].id.clone()));
            }
            "select" => {
                let id = val(cmd, "id")?;
                let ix = self.indices();
                ensure!(
                    self.page_indices(&ix)
                        .any(|i| self.cat.as_ref().unwrap().rows[i].id == id),
                    "条目已不在当前列表"
                );
                self.selected = Some(id.to_owned());
            }
            "edit" => {
                let id = val(cmd, "id")?;
                let r = self
                    .cat
                    .as_mut()
                    .context("尚未扫描")?
                    .rows
                    .iter_mut()
                    .find(|r| r.id == id)
                    .context("找不到文本")?;
                if let Some(t) = cmd["text"].as_str() {
                    validate(&r.original, t)?;
                    r.translation = Some(t.into());
                } else {
                    r.translation = None
                }
                self.suggestions.remove(id);
                message = "已更新草稿，尚未导出".into()
            }
            "ai" => {
                ensure!(cmd["consent"] == true, "未确认发送");
                let endpoint = val(cmd, "url")?.trim();
                let list = self.indices();
                let ct = self.cat.as_ref().context("请先扫描")?;
                let all = cmd["scope"] == "filter";
                let single = if cmd["scope"] == "entry" {
                    Some(val(cmd, "id")?)
                } else {
                    None
                };
                let texts: Vec<_> = list
                    .into_iter()
                    .skip(if all { 0 } else { self.page * PAGE })
                    .take(if all { usize::MAX } else { PAGE })
                    .map(|i| &ct.rows[i])
                    .filter(|r| {
                        r.translation.is_none()
                            && !self.suggestions.contains_key(&r.id)
                            && single.is_none_or(|id| r.id == id)
                    })
                    .map(|r| (r.id.clone(), r.original.clone()))
                    .collect();
                ensure!(!texts.is_empty(), "没有待建议的条目");
                let model = val(cmd, "model")?;
                let key = if endpoint != provider::BILI_URL
                    && std::env::var("BEDROCK_L10N_ENDPOINT").ok().as_deref() == Some(endpoint)
                {
                    std::env::var("BEDROCK_L10N_API_KEY").ok()
                } else {
                    None
                };
                let mut n = 0;
                let mut stop = None;
                let step = if endpoint == provider::BILI_URL
                    || model.to_ascii_lowercase().starts_with("index-translate")
                {
                    1
                } else {
                    4
                };
                for chunk in texts.chunks(step) {
                    let src = chunk.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>();
                    match provider::propose(
                        endpoint,
                        model,
                        &ct.from,
                        &ct.to,
                        &src,
                        true,
                        key.as_deref(),
                        cancel,
                    ) {
                        Ok(trans) => {
                            for ((id, _), s) in chunk.iter().zip(trans) {
                                self.suggestions.insert(id.clone(), s);
                                n += 1;
                            }
                        }
                        Err(e) => {
                            stop = Some(format!("{e:#}"));
                            break;
                        }
                    }
                }
                message = if let Some(reason) = stop {
                    format!("本轮已取得 {n} 条建议，已暂停：{reason}。再次执行可接续。")
                } else {
                    format!("收到 {n} 条建议。请校对，确认后才会导出。")
                }
            }
            "save_draft" => {
                let cat = self.cat.as_ref().context("请先扫描")?;
                ensure!(
                    cat.rows.iter().any(|r| r.translation.is_some()),
                    "没有已确认译文"
                );
                let p = Path::new(val(cmd, "path")?);
                ensure!(
                    p.is_absolute()
                        && p.extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("json")),
                    "请选择绝对路径的 JSON 草稿"
                );
                let parent = p.parent().context("草稿路径无父目录")?;
                ensure!(parent.is_dir(), "草稿目录不存在");
                crate::io::check(cancel)?;
                let mut file = tempfile::NamedTempFile::new_in(parent)?;
                serde_json::to_writer_pretty(file.as_file_mut(), cat)?;
                file.flush()?;
                file.as_file().sync_all()?;
                crate::io::check(cancel)?;
                file.persist_noclobber(p)
                    .context("请选择尚不存在的新草稿文件")?;
                message = "草稿已保存".into();
            }
            "load_draft" => {
                let p = Path::new(val(cmd, "path")?);
                ensure!(
                    p.is_absolute()
                        && p.extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                        && p.is_file(),
                    "请选择有效的 JSON 草稿文件"
                );
                ensure!(fs::metadata(p)?.len() <= 128 * 1024 * 1024, "草稿过大");
                crate::io::check(cancel)?;
                let d: Catalog = serde_json::from_reader(fs::File::open(p)?)?;
                let current = self.cat.as_mut().context("请先打开原资源")?;
                ensure!(
                    d.schema == 1 && d.from == current.from && d.to == current.to,
                    "草稿语言或版本不符"
                );
                let v = crate::catalog::Visit::new(Some(&d))?;
                let mut n = 0;
                for r in &current.rows {
                    crate::io::check(cancel)?;
                    if let Some(row) = v.edits.get(&r.id) {
                        ensure!(
                            row.original == r.original && row.existing == r.existing,
                            "原文变化，请重新校对"
                        );
                        n += 1;
                    }
                }
                ensure!(n == v.edits.len(), "部分原文已不存在");
                crate::io::check(cancel)?;
                for r in &mut current.rows {
                    if let Some(row) = v.edits.get(&r.id) {
                        r.translation.clone_from(&row.translation);
                        self.suggestions.remove(&r.id);
                    }
                }
                message = format!("已恢复 {n} 项译文");
            }
            "export" => {
                let path = val(cmd, "path")?;
                engine::export(
                    self.src.as_ref().context("请先扫描")?,
                    Path::new(path),
                    self.cat.as_ref().unwrap(),
                    cancel,
                )?;
                message = format!("已导出：{path}")
            }
            _ => bail!("未知操作"),
        };
        self.page = self
            .page
            .min(self.indices().len().div_ceil(PAGE).saturating_sub(1));
        Ok(self.snapshot(&message))
    }
}
