use bmcbl_plugin_api::prelude::*;
mod layout;
use bmcbl_plugin_api::{
    NativeComponentPanel, NativeComponentStatus, PathPicker,
    app::Job,
    native::{self, InstanceHandle, ModuleHandle, RequestId},
    workspace_page, workspace_pane, workspace_table_row,
};
use layout::*;
use serde_json::{Value as V, json};
use std::{cell::RefCell, collections::BTreeMap};
const PAGE: &str = "localize";
const SERVICE_PAGE: &str = "translation-service";
const CONSENT_PAGE: &str = "translation-consent";
const EXPORT_PAGE: &str = "export-copy";
const DRAFT_PAGE: &str = "translation-draft";
const URL: &str = "https://index-translate.bilibili.com/v1/chat/completions";
const MODEL: &str = "Index-Translate-35B-A3B";
const SHA: &str = match option_env!("BEDROCK_L10N_NATIVE_SHA") {
    Some(v) => v,
    None => "",
};
#[derive(Default)]
enum Life {
    #[default]
    Off,
    Checking(Job<ModuleHandle>),
    Approving(Job<()>),
    Loading(Job<ModuleHandle>),
    Creating(Job<InstanceHandle>),
    Ready(InstanceHandle),
}
#[derive(Clone, Debug)]
struct AiPlan {
    all: bool,
    id: String,
    source: String,
    url: String,
    model: String,
}
#[derive(Default)]
struct Ui {
    life: Life,
    submit: Option<Job<RequestId>>,
    rid: Option<RequestId>,
    reading: Option<Job<Vec<u8>>>,
    stopping: Option<Job<()>>,
    src: String,
    dest: String,
    last_exported: String,
    draft_path: String,
    draft_restore: bool,
    completed_draft: String,
    from: String,
    to: String,
    url: String,
    model: String,
    filter: String,
    section: u8,
    focus: usize,
    entry_filter: String,
    source_custom: bool,
    target_custom: bool,
    busy_op: String,
    service_url: String,
    service_model: String,
    service_custom: bool,
    service_feedback: String,
    ai_plan: Option<AiPlan>,
    ai_submitted: bool,
    snap: V,
    status: String,
    status_error: bool,
    edits: BTreeMap<String, String>,
    pending_edit: Option<(String, String)>,
}
thread_local! {static UI:RefCell<Ui>=RefCell::new(Ui{url:URL.into(),model:MODEL.into(),from:"auto".into(),to:"zh_CN".into(),..Ui::default()});}
fn st(v: &V) -> &str {
    v.as_str().unwrap_or("")
}
impl Ui {
    fn busy(&self) -> bool {
        self.submit.is_some() || self.rid.is_some()
    }
    fn send(&mut self, v: V) -> PluginResult<()> {
        if self.busy() {
            return Ok(());
        }
        if let Life::Ready(i) = self.life {
            let job = native::submit_command(i, &serde_json::to_vec(&v).unwrap())?;
            self.busy_op = st(&v["op"]).to_owned();
            self.pending_edit = if self.busy_op == "edit" {
                v["id"]
                    .as_str()
                    .zip(v["text"].as_str())
                    .map(|(key, text)| (key.to_owned(), text.to_owned()))
            } else {
                None
            };
            self.submit = Some(job);
            self.status = "处理中…".into();
            self.status_error = false;
        }
        Ok(())
    }
    fn jobs(&mut self, e: &PluginEvent) -> PluginResult<bool> {
        let mut ch = false;
        macro_rules! step {
            ($j:ident,$variant:ident,$body:expr) => {
                if $j.is_ready(e) {
                    if let Some(value) = $j.try_take()? {
                        self.life = $body(value)?;
                        ch = true
                    } else {
                        self.life = Life::$variant($j)
                    }
                } else {
                    self.life = Life::$variant($j)
                }
            };
        }
        match std::mem::take(&mut self.life) {
            // An approved component can be reused without another authorization prompt.
            // Only an explicit user click enters this path; plugin init never loads a DLL.
            Life::Checking(j) => {
                if !j.is_ready(e) {
                    self.life = Life::Checking(j)
                } else {
                    match j.try_take() {
                        Ok(Some(module)) => {
                            self.life = Life::Creating(native::create_instance(module, &[])?);
                            ch = true
                        }
                        Ok(None) => self.life = Life::Checking(j),
                        Err(error)
                            if error.code == "denied"
                                && error.message
                                    == "native component must be approved by the user" =>
                        {
                            self.life = Life::Approving(native::request_installed(SHA)?);
                            ch = true
                        }
                        Err(error) => return Err(error),
                    }
                }
            }
            Life::Approving(j) => step!(j, Approving, |_| -> PluginResult<Life> {
                Ok(Life::Loading(native::load(SHA)?))
            }),
            Life::Loading(j) => step!(j, Loading, |m| -> PluginResult<Life> {
                Ok(Life::Creating(native::create_instance(m, &[])?))
            }),
            Life::Creating(j) => step!(j, Creating, |i| -> PluginResult<Life> {
                Ok(Life::Ready(i))
            }),
            other => self.life = other,
        }
        if let Some(j) = self.submit.take_if(|j| j.is_ready(e)) {
            if let Some(id) = j.try_take()? {
                self.rid = Some(id);
                ch = true
            } else {
                self.submit = Some(j)
            }
        }
        if let Some(j) = self.stopping.take_if(|j| j.is_ready(e)) {
            if j.try_take()?.is_none() {
                self.stopping = Some(j)
            }
        }
        if let Some(j) = self.reading.take_if(|j| j.is_ready(e)) {
            match j.try_take() {
                Ok(Some(b)) if !b.is_empty() => {
                    self.rid = None;
                    let v: V = serde_json::from_slice(&b)
                        .map_err(|_| PluginError::new("reply", "无效回复"))?;
                    let pending_edit = self.pending_edit.take();
                    if let Some(s) = v["error"].as_str() {
                        self.status = s.to_owned();
                        self.status_error = true
                    } else {
                        self.status = st(&v["message"]).into();
                        self.status_error = false;
                        if let Some((key, text)) = pending_edit
                            && self.edits.get(&key) == Some(&text)
                        {
                            self.edits.remove(&key);
                        }
                        if self.status.starts_with("已导出：") && self.busy_op == "export" {
                            self.last_exported = self.dest.clone();
                        }
                        if self.status.starts_with("扫描完成") {
                            self.dest.clear();
                            self.last_exported.clear();
                            self.draft_path.clear();
                            self.completed_draft.clear();
                            self.section = 1;
                            self.focus = 0;
                            self.edits.clear();
                            self.filter.clear();
                            self.entry_filter.clear();
                        }
                        if self.busy_op == "load_draft" && self.status.starts_with("已恢复") {
                            self.edits.clear();
                            self.completed_draft = self.draft_path.clone();
                        }
                        if self.busy_op == "save_draft" && self.status == "草稿已保存" {
                            self.completed_draft = self.draft_path.clone();
                        }
                        self.focus = v["rows"]
                            .as_array()
                            .and_then(|rows| rows.iter().position(|r| r["id"] == v["detail"]["id"]))
                            .unwrap_or(0);
                        self.snap = v
                    }
                    ch = true
                }
                Ok(Some(_)) => {}
                Ok(None) => self.reading = Some(j),
                Err(err) => {
                    self.rid = None;
                    return Err(err);
                }
            }
        }
        if self.reading.is_none() && self.rid.is_some() {
            if let Life::Ready(i) = self.life {
                self.reading = Some(native::read_events(i, 5000)?);
            }
        }
        Ok(ch)
    }
    fn action(&mut self, a: &bmcbl_plugin_api::ActionEvent) -> PluginResult<bool> {
        let v = a.value.as_deref().unwrap_or("");
        let id = a.action_id.as_str();
        if id == "cancel" {
            if self.stopping.is_none() {
                if let (Life::Ready(i), Some(req)) = (&self.life, self.rid) {
                    self.stopping = Some(native::cancel_command(*i, req)?);
                    self.status = "取消中…".into()
                }
            }
            return Ok(true);
        }
        // Editable text is retained even if a background action is pending;
        // selecting/editing other rows remains gated until the snapshot returns.
        if let Some(key) = id.strip_prefix("val:") {
            let submit = key.ends_with("-submit");
            let key = key.trim_end_matches("-submit");
            let stored = &self.snap["detail"];
            let original = stored["s"]
                .as_str()
                .or_else(|| stored["t"].as_str())
                .or_else(|| stored["e"].as_str())
                .unwrap_or("");
            let previous = self.edits.get(key).map(String::as_str).unwrap_or(original);
            let affordance_changed = (previous.trim().is_empty() != v.trim().is_empty())
                || ((previous != original) != (v != original));
            self.edits.insert(key.into(), v.into());
            if submit && !self.busy() && self.snap["detail"]["id"] == key {
                if v.trim().is_empty() {
                    self.status = "先输入译文，再确认。".into();
                    self.status_error = true;
                } else {
                    self.send(json!({"op":"edit", "id":key, "text":v}))?;
                }
                return Ok(true);
            }
            return Ok(affordance_changed);
        }
        if self.busy() {
            return Ok(false);
        }
        if id == "enable" {
            if matches!(self.life, Life::Off) {
                self.status.clear();
                self.status_error = false;
                self.life = Life::Checking(native::load(SHA)?)
            }
            return Ok(true);
        }
        if let Some(key) = id.strip_prefix("save:") {
            let row = (&self.snap["detail"]["id"] == key).then_some(&self.snap["detail"]);
            let text = self.edits.get(key).cloned().or_else(|| {
                row.and_then(|r| {
                    r["s"]
                        .as_str()
                        .or_else(|| r["t"].as_str())
                        .or_else(|| r["e"].as_str())
                })
                .map(str::to_string)
            });
            if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
                self.send(json!({"op":"edit","id":key,"text":t}))?
            } else {
                self.status = "先输入译文，再确认。".into();
                self.status_error = true;
            }
            return Ok(true);
        }
        if let Some(key) = id.strip_prefix("revert:") {
            self.edits.remove(key);
            self.status_error = false;
            self.status =
                if self.snap["detail"]["id"] == key && self.snap["detail"]["t"].is_string() {
                    "已放弃本次编辑，保留已确认译文".into()
                } else {
                    "已放弃未确认编辑".into()
                };
            return Ok(true);
        }
        if let Some(key) = id.strip_prefix("reset:") {
            self.edits.remove(key);
            self.send(json!({"op":"edit","id":key,"text":V::Null}))?;
            return Ok(true);
        }
        if id == "from_language" || id == "to_language" {
            let (f, custom) = if id == "from_language" {
                (&mut self.from, &mut self.source_custom)
            } else {
                (&mut self.to, &mut self.target_custom)
            };
            *custom = v == "custom";
            *f = if *custom { String::new() } else { v.into() };
            self.status.clear();
            self.status_error = false;
            return Ok(true);
        }
        if id == "focus_entry" {
            if !v.is_empty() {
                self.send(json!({"op":"select","id":v}))?;
                return Ok(true);
            }
            return Ok(false);
        }
        if id == "prev_entry" || id == "next_entry" {
            let rows = self.snap["rows"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let index = if id == "prev_entry" {
                self.focus.checked_sub(1)
            } else if self.focus + 1 < rows.len() {
                Some(self.focus + 1)
            } else {
                None
            };
            if let Some(i) = index {
                self.send(json!({"op":"select","id":rows[i]["id"]}))?;
                return Ok(true);
            }
            let page = self.snap["page"].as_u64().unwrap_or(0);
            let pages = self.snap["pages"].as_u64().unwrap_or(0);
            if (id == "prev_entry" && page == 0) || (id == "next_entry" && page + 1 >= pages) {
                return Ok(false);
            }
        }
        if id == "q-submit" || id == "entry_filter" {
            if id == "q-submit" {
                self.filter = v.into();
            } else {
                self.entry_filter = v.into();
            }
            self.send(json!({"op":"page","q":self.filter,"filter":if self.entry_filter.is_empty(){"all"}else{&self.entry_filter},"p":0}))?;
            return Ok(true);
        }
        if id == "draft_mode" {
            self.draft_restore = v == "restore";
            self.draft_path.clear();
            self.completed_draft.clear();
            self.status.clear();
            self.status_error = false;
            return Ok(true);
        }
        let field = match id.trim_end_matches("-submit") {
            "src" => Some(&mut self.src),
            "dest" => Some(&mut self.dest),
            "draft_path" => Some(&mut self.draft_path),
            "from" => Some(&mut self.from),
            "to" => Some(&mut self.to),
            "model" => Some(&mut self.model),
            "url" => Some(&mut self.url),
            "q" => Some(&mut self.filter),
            _ => None,
        };
        if let Some(f) = field {
            let key = id.trim_end_matches("-submit");
            let changed = (matches!(key, "src" | "dest" | "draft_path")
                && f.trim().is_empty() != v.trim().is_empty())
                || (key == "dest"
                    && !self.last_exported.is_empty()
                    && *f == self.last_exported
                    && v != self.last_exported)
                || (key == "draft_path" && *f == self.completed_draft && v != self.completed_draft);
            *f = v.into();
            return Ok(changed);
        }
        let page = self.snap["page"].as_u64().unwrap_or(0);
        match id {
            "load_draft" | "save_draft" => {
                if self.draft_path.trim().is_empty() {
                    self.status = "请先选择草稿文件。".into();
                    self.status_error = true;
                } else {
                    self.send(json!({"op":id,"path":self.draft_path}))?;
                }
            }
            "scan" => {
                if self.src.trim().is_empty() {
                    self.status = "请先选择地图或资源包。".into();
                    self.status_error = true;
                    return Ok(true);
                }
                if self.from.is_empty()
                    || self.to.is_empty()
                    || self.from.eq_ignore_ascii_case(&self.to)
                {
                    self.status = "请选择不同的源语言与目标语言。".into();
                    self.status_error = true;
                    return Ok(true);
                }
                self.send(json!({"op":"scan","from":self.from,"to":self.to,"path":self.src}))?;
            }
            "search" | "next" | "prev" | "next_entry" | "prev_entry" => {
                self.send(json!({"op":"page","q":self.filter,"filter":if self.entry_filter.is_empty(){"all"}else{&self.entry_filter},"edge":if id=="prev_entry"{"last"}else{"first"},"p":match id{"next"|"next_entry"=>page+1,"prev"|"prev_entry"=>page.saturating_sub(1),_=>0}}))?;
            }
            "open_tab" => {
                self.section = 0;
                self.status.clear();
                self.status_error = false;
            }
            "review_tab" => self.section = 1,
            "export_tab" => {
                invalidate_page(EXPORT_PAGE)?;
                self.open_modal(EXPORT_PAGE, "导出新副本", 640, 320)?;
                return Ok(false);
            }
            "draft_tab" => {
                self.draft_restore = self.snap["accepted"].as_u64().unwrap_or(0) == 0;
                self.draft_path.clear();
                self.completed_draft.clear();
                self.status.clear();
                self.status_error = false;
                invalidate_page(DRAFT_PAGE)?;
                self.open_modal(DRAFT_PAGE, "翻译草稿", 560, 350)?;
                return Ok(false);
            }
            "settings" => {
                self.service_url = self.url.clone();
                self.service_model = self.model.clone();
                self.service_custom = self.url != URL || self.model != MODEL;
                self.service_feedback.clear();
                invalidate_page(SERVICE_PAGE)?;
                self.open_modal(SERVICE_PAGE, "翻译服务", 580, 360)?;
                return Ok(false);
            }
            "clear_search" => {
                self.filter.clear();
                self.entry_filter = "all".into();
                self.send(json!({"op":"page","q":"","filter":"all","p":0}))?
            }
            "prompt" | "prompt_all" => {
                let row = &self.snap["detail"];
                if !row["id"].is_string() {
                    return Ok(false);
                }
                let all = id == "prompt_all";
                if !all && (row["s"].is_string() || row["t"].is_string()) {
                    self.status = "此条已有建议或已确认译文，可先撤销再重新翻译。".into();
                    self.status_error = false;
                    return Ok(true);
                }
                self.ai_plan = Some(AiPlan {
                    all,
                    id: st(&row["id"]).to_owned(),
                    source: st(&row["o"]).to_owned(),
                    url: self.url.clone(),
                    model: self.model.clone(),
                });
                self.ai_submitted = false;
                invalidate_page(CONSENT_PAGE)?;
                self.open_modal(CONSENT_PAGE, "AI 翻译", 620, 440)?;
                return Ok(false);
            }
            "export" => {
                if self.dest.trim().is_empty() {
                    self.status = "请选择新副本的输出位置。".into();
                    self.status_error = true;
                    return Ok(true);
                }
                self.send(json!({"op":"export","path":self.dest}))?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    fn open_modal(&self, page: &str, title: &str, width: u32, height: u32) -> PluginResult<()> {
        bmcbl_plugin_api::open_modal(&bmcbl_plugin_api::ModalRequest {
            title: title.to_owned(),
            plugin_id: "bedrock-l10n".into(),
            page_id: page.to_owned(),
            width,
            height,
        })
    }
    fn service_action(&mut self, a: &bmcbl_plugin_api::ActionEvent) -> PluginResult<bool> {
        let value = a.value.as_deref().unwrap_or("");
        match a.action_id.as_str() {
            "service-provider" => {
                self.service_custom = value == "custom";
                if !self.service_custom {
                    self.service_url = URL.into();
                    self.service_model = MODEL.into();
                }
                self.service_feedback.clear();
            }
            "service-url" | "service-url-submit" => {
                self.service_custom = true;
                self.service_url = value.into();
                let changed = !self.service_feedback.is_empty();
                self.service_feedback.clear();
                return Ok(changed);
            }
            "service-model" | "service-model-submit" => {
                self.service_custom = true;
                self.service_model = value.into();
                let changed = !self.service_feedback.is_empty();
                self.service_feedback.clear();
                return Ok(changed);
            }
            "service-default" => {
                self.service_custom = false;
                self.service_url = URL.into();
                self.service_model = MODEL.into();
                self.service_feedback.clear()
            }
            "service-save" => {
                let url = self.service_url.trim();
                let valid = url.starts_with("https://")
                    || url.starts_with("http://localhost:")
                    || url.starts_with("http://127.0.0.1:")
                    || url.starts_with("http://[::1]:");
                if !valid
                    || url.len() > 2048
                    || url.contains(['@', '?', '#'])
                    || self.service_model.trim().is_empty()
                {
                    self.service_feedback =
                        "请填写 HTTPS 服务地址（本机回环可用 HTTP）和模型名。".into()
                } else {
                    self.url = url.to_owned();
                    self.model = self.service_model.trim().to_owned();
                    self.service_feedback = "设置已保存。可返回校对继续翻译。".into()
                }
            }
            _ => return Ok(false),
        };
        Ok(true)
    }
    fn consent_action(&mut self, a: &bmcbl_plugin_api::ActionEvent) -> PluginResult<bool> {
        match a.action_id.as_str() {
            "consent-send" if !self.busy() && !self.ai_submitted => {
                if let Some(plan) = self.ai_plan.clone() {
                    self.send(json!({"op":"ai","url":plan.url,"model":plan.model,"consent":true,"scope":if plan.all{"filter"}else{"entry"},"id":plan.id}))?;
                    self.ai_submitted = true;
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            "cancel" if self.ai_submitted && self.busy() => self.action(a),
            _ => Ok(false),
        }
    }
    fn service_view(&self) -> ViewTree {
        let mut body = column()
            .gap(10)
            .child(row().child(strong("翻译提供方")).child(choice(
                "",
                "service-provider",
                vec![
                    option("哔哩哔哩 Index-Translate（默认）", "default"),
                    option("自定义兼容服务", "custom"),
                ],
                if self.service_custom {
                    "custom"
                } else {
                    "default"
                },
            )))
            .child(ViewNode::Separator);
        if self.service_custom {
            body = body
                .child(row().child(inline_label("接口地址")).child(View::input(
                    &self.service_url,
                    "https://…/v1/chat/completions",
                    "service-url",
                )))
                .child(row().child(inline_label("模型名称")).child(View::input(
                    &self.service_model,
                    "服务支持的模型",
                    "service-model",
                )))
                .child(secondary(
                    "Chat Completions 兼容接口；所需凭证由启动器环境提供。",
                ));
        } else {
            body = body
                .child(
                    row()
                        .child(inline_label("模型名称"))
                        .child(secondary(MODEL)),
                )
                .child(
                    row()
                        .child(inline_label("访问方式"))
                        .child(secondary("公共翻译服务，无需密钥")),
                );
        }
        body = body.child(secondary("仅确认后发送所选文字。模型建议需人工校对。"));
        if !self.service_feedback.is_empty() {
            body = body.child(feedback(
                &self.service_feedback,
                self.service_feedback.starts_with("请填写"),
            ))
        }
        body.child(ViewNode::Separator)
            .child(
                row()
                    .child(secondary("设置仅用于此次插件会话。"))
                    .child(View::ghost_button("恢复默认", "service-default"))
                    .child(View::button("保存设置", "service-save")),
            )
            .finish()
    }
    fn consent_view(&self) -> ViewTree {
        let mut body = column().gap(14);
        let Some(plan) = &self.ai_plan else {
            return body.child(secondary("尚未选择待翻译项目。")).finish();
        };
        body = body.child(
            column()
                .gap(4)
                .child(strong(if plan.all {
                    "批量翻译"
                } else {
                    "翻译当前条目"
                }))
                .child(secondary(if plan.all {
                    "范围：筛选结果中尚未确认且没有 AI 建议的条目。"
                } else {
                    "仅发送当前条目的可见文本。"
                })),
        );
        if !plan.all {
            let preview: String = plan.source.chars().take(100).collect();
            body = body.child(
                column()
                    .gap(4)
                    .child(secondary("原文预览"))
                    .child(paragraph(if plan.source.chars().count() > 100 {
                        format!("{preview}…")
                    } else {
                        preview
                    })),
            );
        }
        let provider = if plan.url == URL {
            "哔哩哔哩 Index-Translate"
        } else {
            "自定义兼容服务"
        };
        body = body
            .child(ViewNode::Separator)
            .child(
                column()
                    .gap(4)
                    .child(strong(provider))
                    .child(secondary(&plan.url))
                    .child(secondary(&plan.model)),
            )
            .child(secondary(
                "只发送选中的可见文字；不会发送资源文件、目录或命令结构。模型建议仍需人工确认。",
            ))
            .child(ViewNode::Separator);
        if self.ai_submitted {
            if self.busy() {
                return body
                    .child(
                        row()
                            .child(
                                column()
                                    .gap(4)
                                    .child(strong("正在获取译文建议"))
                                    .child(secondary("关闭弹窗不会取消后台翻译。")),
                            )
                            .child(View::secondary_button("取消翻译", "cancel")),
                    )
                    .finish();
            }
            let title = if self.status_error {
                "翻译未完成"
            } else if self.status.contains("已暂停") {
                "翻译已暂停"
            } else {
                "译文建议已返回"
            };
            return body
                .child(
                    column()
                        .gap(4)
                        .child(strong(title))
                        .child(feedback(&self.status, self.status_error))
                        .child(secondary("关闭弹窗，返回校对即可查看和修改建议。")),
                )
                .finish();
        }
        body.child(
            row()
                .child(secondary("请确认允许将上述文字发送给所选服务。"))
                .child(View::button("确认发送原文", "consent-send")),
        )
        .finish()
    }

    fn draft_view(&self) -> ViewTree {
        let accepted = self.snap["accepted"].as_u64().unwrap_or(0);
        let restore = self.draft_restore || accepted == 0;
        let mut body = column()
            .gap(13)
            .child(strong(format!("当前有 {accepted} 条已确认译文")));
        if accepted > 0 {
            body = body.child(row().child(secondary("操作")).child(choice(
                "",
                "draft_mode",
                vec![option("保存草稿", "save"), option("恢复草稿", "restore")],
                if restore { "restore" } else { "save" },
            )));
        }
        body = body
            .child(secondary(if restore {
                "恢复会合并匹配的已确认译文，并清空当前尚未确认的临时输入。"
            } else {
                "仅保存已确认译文，未来扫描同一份资源后可恢复。原资源不变。"
            }))
            .child(strong(if restore { "草稿文件" } else { "保存到" }))
            .child(View::path_picker(
                &self.draft_path,
                if restore {
                    "选择之前保存的 JSON 草稿"
                } else {
                    "选择新的 JSON 草稿路径"
                },
                "draft_path",
                if restore {
                    PathPicker::open_file("打开…", "翻译草稿", &["json"])
                } else {
                    PathPicker::save_file(
                        "另存为…",
                        "翻译草稿",
                        &["json"],
                        "translation-draft.json",
                    )
                }
                .disabled(self.busy()),
            ));
        let complete = !self.completed_draft.is_empty()
            && self.draft_path == self.completed_draft
            && !self.status_error;
        if matches!(self.busy_op.as_str(), "save_draft" | "load_draft") && !self.status.is_empty() {
            body = body.child(feedback(&self.status, self.status_error));
        }
        if self.busy() {
            body = body.child(secondary("正在处理…"));
        } else if complete {
            body = body.child(secondary("可以关闭此窗口，返回翻译工作台。"));
        } else if !self.draft_path.trim().is_empty() {
            body = body.child(
                row()
                    .child(secondary(if restore {
                        "原文必须与当前资源一致。"
                    } else {
                        "不会覆盖已有文件。"
                    }))
                    .child(View::button(
                        if restore {
                            "恢复草稿"
                        } else {
                            "保存草稿"
                        },
                        if restore { "load_draft" } else { "save_draft" },
                    )),
            );
        } else {
            body = body.child(secondary("点击右侧文件选择控件，或直接输入完整路径。"));
        }
        body.finish()
    }
    fn export_view(&self) -> ViewTree {
        let total = self.snap["count"].as_u64().unwrap_or(0);
        let accepted = self.snap["accepted"].as_u64().unwrap_or(0);
        let has_dest = !self.dest.trim().is_empty();
        let completed = has_dest && self.dest == self.last_exported;
        let mut body = column()
            .gap(16)
            .child(strong(format!("已确认 {accepted} / {total} 条文字")))
            .child(secondary("未确认文本保留原样。源资源不会被覆盖。"))
            .child(
                column()
                    .gap(6)
                    .child(strong("保存到"))
                    .child(View::path_picker(
                        &self.dest,
                        "新目录或 .mcworld / .mcpack / .zip",
                        "dest",
                        PathPicker::save_file(
                            "另存为…",
                            "基岩版资源",
                            if self.snap["source_kind"] == "world" {
                                &["mcworld", "mcpack", "zip"]
                            } else {
                                &["mcpack", "mcworld", "zip"]
                            },
                            if self.snap["source_kind"] == "world" {
                                "translated.mcworld"
                            } else {
                                "translated.mcpack"
                            },
                        )
                        .disabled(self.busy()),
                    )),
            );
        if completed {
            body = body
                .child(strong("已成功导出"))
                .child(secondary("新副本已保存，可关闭此窗口并在游戏中检查。"));
        } else if self.status_error && self.busy_op == "export" {
            body = body.child(feedback(&self.status, true));
        }
        if self.busy() {
            body = body.child(
                row()
                    .child(secondary("正在处理…"))
                    .child(View::secondary_button("取消任务", "cancel")),
            );
        } else if accepted > 0 && has_dest && !completed {
            body = body.child(ViewNode::Separator).child(
                row()
                    .child(secondary("导出后，可在游戏中检查新副本。"))
                    .child(View::button("导出新副本", "export")),
            );
        } else if !has_dest {
            body = body.child(secondary("点击右侧选择输出文件，或输入尚不存在的新目录。"));
        } else if !completed {
            body = body.child(secondary("至少确认一条译文才能导出。"));
        }
        body.finish()
    }

    fn native_component_view(&self) -> View {
        let (status, label) = match &self.life {
            Life::Off if self.status_error => (NativeComponentStatus::Failed, "启用失败"),
            Life::Off if !self.status.is_empty() => (NativeComponentStatus::Inactive, "尚未授权"),
            Life::Off => (NativeComponentStatus::Inactive, "待启用"),
            Life::Checking(_) => (NativeComponentStatus::Checking, "正在检查组件"),
            Life::Approving(_) => (NativeComponentStatus::AwaitingApproval, "等待你的授权"),
            Life::Loading(_) | Life::Creating(_) => (NativeComponentStatus::Loading, "正在初始化"),
            Life::Ready(_) => (NativeComponentStatus::Ready, "已就绪"),
        };
        let mut panel = NativeComponentPanel::new("本地资源读取组件", status, label).description(
            if self.status_error && matches!(self.life, Life::Off) {
                "无法启用组件。请检查是否导入了适用于当前系统的完整插件包，必要时重新导入并重试。"
            } else {
                "读取地图、NBT 与资源包。组件随插件安装，无需额外下载。"
            },
        );
        if matches!(self.life, Life::Off) {
            if !self.status.is_empty() {
                panel = panel.detail(&self.status);
            }
            panel = panel.primary(
                if self.status_error || !self.status.is_empty() {
                    "重试启用"
                } else {
                    "启用组件"
                },
                "enable",
            );
        }
        panel.finish()
    }

    fn view(&self) -> ViewTree {
        let ready = matches!(self.life, Life::Ready(_));
        let loaded = self.snap["source"].is_string();
        let blank = || column().gap(0).into();
        if !ready {
            return workspace_page(
                blank(),
                None,
                workspace_pane(
                    blank(),
                    column()
                        .gap(14)
                        .child(View::title("翻译地图和资源包"))
                        .child(secondary("在本地校对告示牌、物品、实体名称和资源包语言文件。"))
                        .child(self.native_component_view())
                        .child(secondary("原资源不会被修改。只有再次确认后，才会向所选 AI 翻译服务发送待译文本。"))
                        .into(),
                    blank(),
                ),
                blank(),
            );
        }
        if self.section == 0 || !loaded {
            let has_source = !self.src.trim().is_empty();
            let mut toolbar = row().child(secondary(""));
            if loaded {
                if self.snap["accepted"].as_u64().unwrap_or(0) > 0 {
                    toolbar = toolbar.child(View::ghost_button("保存当前草稿…", "draft_tab"));
                }
                toolbar = toolbar.child(View::ghost_button("返回工作台", "review_tab"));
            } else {
                toolbar = toolbar.child(View::ghost_button("翻译服务…", "settings"));
            }
            let mut open = column()
                .gap(16)
                .child(View::title("打开 Minecraft 资源"))
                .child(secondary(
                    "选择地图、资源包或文件夹，查找其中需要翻译的文本。",
                ))
                .child(
                    column()
                        .gap(6)
                        .child(strong("资源路径"))
                        .child(View::path_picker(
                            &self.src,
                            ".mcworld / .mcpack / .zip 或文件夹",
                            "src",
                            PathPicker::open_file(
                                "文件…",
                                "基岩版资源",
                                &["mcworld", "mcpack", "zip"],
                            )
                            .with_alternative(PathPicker::folder("文件夹…"))
                            .disabled(self.busy()),
                        )),
                )
                .child(
                    row()
                        .child(column().gap(6).child(strong("源语言")).child(choice_full(
                            "",
                            "from_language",
                            languages(true),
                            if self.source_custom {
                                "custom"
                            } else {
                                &self.from
                            },
                        )))
                        .child(column().gap(6).child(strong("目标语言")).child(choice_full(
                            "",
                            "to_language",
                            languages(false),
                            if self.target_custom {
                                "custom"
                            } else {
                                &self.to
                            },
                        ))),
                );
            if self.source_custom {
                open = open.child(View::input(&self.from, "源语言代码，如 cs_CZ", "from"));
            }
            if self.target_custom {
                open = open.child(View::input(&self.to, "目标语言代码，如 cs_CZ", "to"));
            }
            let detail = if self.busy() {
                secondary("正在扫描原资源…")
            } else if self.status.is_empty() {
                secondary(if loaded {
                    "重新扫描成功后会替换当前项目。请先保存已确认译文，未确认的编辑请返回工作台确认。"
                } else {
                    if has_source {
                        "读取可翻译文本后进入校对工作台。"
                    } else {
                        "选择一个资源，即可开始扫描。"
                    }
                })
            } else {
                feedback(&self.status, self.status_error)
            };
            let mut actions = row().child(detail);
            if self.busy() {
                actions = actions.child(View::secondary_button("取消扫描", "cancel"));
            } else if has_source {
                actions = actions.child(View::button(
                    if loaded {
                        "重新扫描"
                    } else {
                        "扫描资源"
                    },
                    "scan",
                ));
            } else {
                actions = actions.child(View::command_enabled(
                    if loaded {
                        "重新扫描"
                    } else {
                        "扫描资源"
                    },
                    "scan",
                    true,
                    false,
                    false,
                ));
            }
            open = open
                .child(actions)
                .child(ViewNode::Separator)
                .child(secondary(
                    "扫描后可筛选待翻译条目，手动填写或使用 AI 建议，逐条确认后导出新副本。",
                ));
            return workspace_page(
                toolbar.into(),
                None,
                workspace_pane(blank(), open.into(), blank()),
                secondary("本地处理 · 原资源不变"),
            );
        }
        let total = self.snap["count"].as_u64().unwrap_or(0);
        let accepted = self.snap["accepted"].as_u64().unwrap_or(0);
        let suggested = self.snap["suggestions"].as_u64().unwrap_or(0);
        let filtered = self.snap["filtered_count"].as_u64().unwrap_or(total);
        let page = self.snap["page"].as_u64().unwrap_or(0);
        let pages = self.snap["pages"].as_u64().unwrap_or(0);
        let page_size = self.snap["page_size"].as_u64().unwrap_or(40);
        let rows = self.snap["rows"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let current = &self.snap["detail"];
        let name = st(&self.snap["source"])
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or("资源");
        let mut toolbar = row()
            .child(column().gap(2).child(strong(name)).child(secondary(format!(
                "{} → {}",
                lang_name(self.snap["from"].as_str().unwrap_or(&self.from)),
                lang_name(self.snap["to"].as_str().unwrap_or(&self.to))
            ))))
            .child(View::ghost_button("更换资源…", "open_tab"))
            .child(View::ghost_button("翻译服务…", "settings"));
        if self.busy() {
            toolbar = toolbar.child(View::secondary_button("取消任务", "cancel"));
        }
        let can_batch = !self.busy()
            && filtered > 0
            && total > accepted + suggested
            && matches!(self.entry_filter.as_str(), "" | "all" | "pending");
        let filter_options = vec![
            option("全部条目", "all"),
            option("待确认", "pending"),
            option("AI 建议", "suggested"),
            option("已确认", "accepted"),
            option("待复核", "qa"),
        ];
        let sidebar_header = row()
            .child(View::input(&self.filter, "搜索原文、译文或位置", "q"))
            .child(View::ghost_button("搜索", "search"))
            .child(choice(
                "",
                "entry_filter",
                filter_options,
                if self.entry_filter.is_empty() {
                    "all"
                } else {
                    &self.entry_filter
                },
            ))
            .child(View::command_enabled(
                "AI 批量翻译…",
                "prompt_all",
                false,
                false,
                can_batch,
            ));
        let mut list = column().gap(0);
        for r in rows {
            let visible_row = if r["id"] == current["id"] { current } else { r };
            let remote_text = visible_row["t"]
                .as_str()
                .or_else(|| visible_row["s"].as_str())
                .or_else(|| visible_row["e"].as_str());
            let local_text = self
                .edits
                .get(st(&r["id"]))
                .map(String::as_str)
                .filter(|v| !v.trim().is_empty() && Some(*v) != remote_text);
            let status = if local_text.is_some() {
                "未确认"
            } else if r["qa"].is_string() {
                "待复核"
            } else if r["t"].is_string() {
                "已确认"
            } else if r["s"].is_string() {
                "AI 建议"
            } else if r["e"].is_string() {
                "已有译文"
            } else {
                "待翻译"
            };
            list = list.child(workspace_table_row(
                &[
                    st(&r["o"]),
                    local_text.or(remote_text).unwrap_or("—"),
                    status,
                ],
                "focus_entry",
                st(&r["id"]),
                r["id"] == current["id"],
            ));
        }
        let mut page_footer = row().child(secondary(if rows.is_empty() {
            "没有匹配条目".into()
        } else {
            format!(
                "{}–{} / {filtered}",
                page * page_size + 1,
                page * page_size + rows.len() as u64
            )
        }));
        page_footer = page_footer
            .child(View::command_enabled(
                "上一页",
                "prev",
                false,
                true,
                page > 0,
            ))
            .child(View::command_enabled(
                "下一页",
                "next",
                false,
                true,
                page + 1 < pages,
            ));
        let sidebar = workspace_pane(sidebar_header.into(), list.into(), page_footer.into());
        let selected = current["id"].is_string();
        let mut editing_actions = button_row();
        let detail = if selected {
            let id = st(&current["id"]);
            let original = st(&current["o"]);
            let official = current["e"].as_str();
            let local = self.edits.get(id);
            let val = current["s"]
                .as_str()
                .or_else(|| current["t"].as_str())
                .or(official)
                .unwrap_or("");
            let value = local.cloned().unwrap_or_else(|| val.to_owned());
            let dirty = local.is_some_and(|v| v.as_str() != val);
            let kind = st(&current["kind"]);
            let mut heading = row().child(secondary(format!("{kind} · {}", st(&current["label"]))));
            heading = heading.child(View::command_enabled(
                "AI 翻译…",
                "prompt",
                false,
                true,
                !self.busy() && !current["s"].is_string() && !current["t"].is_string(),
            ));
            let mut source = column().gap(6).child(paragraph(original));
            if let Some(e) =
                official.filter(|_| current["s"].is_string() || current["t"].is_string())
            {
                source = source
                    .child(secondary("原资源已有译文"))
                    .child(paragraph(e));
            }
            let source_panel = workspace_pane(
                row()
                    .child(strong("原文"))
                    .child(muted_inline(st(&current["language"])))
                    .into(),
                source.into(),
                blank(),
            );
            let translation_state = if dirty {
                "未确认"
            } else if current["s"].is_string() {
                "AI 建议"
            } else if current["t"].is_string() {
                "已确认"
            } else if current["e"].is_string() {
                "已有译文"
            } else {
                "待翻译"
            };
            let warning = if self.status_error && self.busy_op == "edit" {
                feedback(&self.status, true)
            } else {
                current["qa"]
                    .as_str()
                    .map(|w| feedback(format!("待复核：{w}"), true))
                    .unwrap_or_else(blank)
            };
            let target_panel = workspace_pane(
                row()
                    .child(strong("译文"))
                    .child(muted_inline(translation_state))
                    .into(),
                View::input(&value, "在此填写译文（Ctrl+S 确认）", format!("val:{id}")),
                warning,
            );
            editing_actions = editing_actions
                .child(View::command_enabled(
                    "上一条",
                    "prev_entry",
                    false,
                    true,
                    !self.busy() && (self.focus > 0 || page > 0),
                ))
                .child(View::command_enabled(
                    "下一条",
                    "next_entry",
                    false,
                    true,
                    !self.busy() && (self.focus + 1 < rows.len() || page + 1 < pages),
                ))
                .child(View::command_enabled(
                    if dirty {
                        "放弃编辑"
                    } else if current["t"].is_string() {
                        "撤销确认"
                    } else if current["s"].is_string() {
                        "清除建议"
                    } else {
                        "撤销"
                    },
                    if dirty {
                        format!("revert:{id}")
                    } else {
                        format!("reset:{id}")
                    },
                    false,
                    true,
                    !self.busy() && (dirty || current["t"].is_string() || current["s"].is_string()),
                ))
                .child(View::command_enabled(
                    "确认译文",
                    format!("save:{id}"),
                    total > accepted,
                    false,
                    !self.busy()
                        && !value.trim().is_empty()
                        && (dirty || !current["t"].is_string()),
                ));
            workspace_pane(
                heading.into(),
                column()
                    .gap(0)
                    .child(source_panel)
                    .child(target_panel)
                    .into(),
                blank(),
            )
        } else {
            workspace_pane(
                blank(),
                column()
                    .gap(8)
                    .child(View::title(if total == 0 {
                        "没有可翻译的文本"
                    } else {
                        "没有匹配的条目"
                    }))
                    .child(secondary(if total == 0 {
                        "检查资源格式或换一个源语言。"
                    } else {
                        "修改搜索词或选择“全部条目”。"
                    }))
                    .child(button_row().child(View::secondary_button(
                        if total == 0 {
                            "返回资源"
                        } else {
                            "清除筛选"
                        },
                        if total == 0 {
                            "open_tab"
                        } else {
                            "clear_search"
                        },
                    )))
                    .into(),
                blank(),
            )
        };
        let local_edit_error = selected && self.status_error && self.busy_op == "edit";
        let caption = if self.busy() {
            "正在处理…".to_owned()
        } else if local_edit_error {
            "译文尚未确认".to_owned()
        } else if self.status.is_empty() || self.status.starts_with("扫描完成") {
            if let Some(w) = self.snap["warnings"]
                .as_array()
                .and_then(|items| items.first())
            {
                st(w).to_owned()
            } else if accepted == 0 {
                "选择条目，填写译文后确认。".into()
            } else {
                format!("{suggested} 条 AI 建议")
            }
        } else if self.status.starts_with("已导出：") {
            "新副本已保存".into()
        } else if self.status == "已更新草稿，尚未导出" {
            "可继续校对或导出".to_owned()
        } else {
            self.status.clone()
        };
        let percentage = if total == 0 {
            0
        } else {
            accepted * 100 / total
        };
        let progress = format!("已确认 {accepted}/{total} · {percentage}%");
        let footer = row()
            .child(
                column()
                    .gap(1)
                    .child(strong(progress))
                    .child(feedback(caption, self.status_error && !local_edit_error)),
            )
            .child(editing_actions)
            .child(View::command_enabled(
                "草稿…",
                "draft_tab",
                false,
                true,
                total > 0 && !self.busy(),
            ))
            .child(View::command_enabled(
                "导出…",
                "export_tab",
                accepted > 0 && accepted == total,
                false,
                accepted > 0 && !self.busy(),
            ));
        workspace_page(toolbar.into(), Some(sidebar), detail, footer.into())
    }
}
struct Localize;
#[bmcbl_plugin]
impl Plugin for Localize {
    fn init(_: PluginContext) -> PluginResult<Vec<Registration>> {
        Ok(
            registrations! {page PAGE,title="资源翻译",tool=Tool::new("资源翻译").icon("languages").order(12);page SERVICE_PAGE,title="翻译服务";page CONSENT_PAGE,title="确认发送原文";page EXPORT_PAGE,title="导出新副本";page DRAFT_PAGE,title="翻译草稿";},
        )
    }
    fn handle_event(e: PluginEvent) -> PluginResult<()> {
        let dirty = UI.with_borrow_mut(|s| {
            let res = (|| -> PluginResult<bool> {
                let mut changed = false;
                if let PluginEventKind::Action(a) = &e.kind {
                    changed = match e.page_id.as_deref() {
                        Some(PAGE) => s.action(a)?,
                        Some(SERVICE_PAGE) => s.service_action(a)?,
                        Some(CONSENT_PAGE) => s.consent_action(a)?,
                        Some(EXPORT_PAGE) | Some(DRAFT_PAGE) => s.action(a)?,
                        _ => false,
                    }
                }
                Ok(s.jobs(&e)? || changed)
            })();
            match res {
                Ok(v) => v,
                Err(err) => {
                    if matches!(s.life, Life::Off)
                        && err.code == "denied"
                        && err.message == "native component approval was not granted"
                    {
                        s.status = "已取消授权。组件尚未运行，你可稍后重新启用。".into();
                        s.status_error = false;
                    } else {
                        s.status = err.message;
                        s.status_error = true;
                    }
                    true
                }
            }
        });
        if dirty {
            invalidate_page(PAGE)?;
            invalidate_page(SERVICE_PAGE)?;
            invalidate_page(CONSENT_PAGE)?;
            invalidate_page(EXPORT_PAGE)?;
            invalidate_page(DRAFT_PAGE)?;
        }
        Ok(())
    }
    fn render_page(r: PageRenderRequest) -> PluginResult<ViewTree> {
        Ok(UI.with_borrow(|s| match r.page_id.as_str() {
            PAGE => s.view(),
            SERVICE_PAGE => s.service_view(),
            CONSENT_PAGE => s.consent_view(),
            EXPORT_PAGE => s.export_view(),
            DRAFT_PAGE => s.draft_view(),
            _ => column().finish(),
        }))
    }
}

#[cfg(test)]
mod first_use_tests {
    use super::*;
    use bmcbl_plugin_api::{ActionEvent, LayoutDirection};
    #[test]
    fn bundled_native_component_uses_shared_panel_and_retry() {
        let mut ui = Ui::default();
        let tree = ui.view();
        assert!(tree.nodes.iter().any(|n| matches!(n, ViewNode::Container(c) if c.style.background == Some(ThemeToken::Surface))));
        assert!(tree.nodes.iter().any(
            |n| matches!(n, ViewNode::Text(t) if t.text.contains("随插件安装，无需额外下载"))
        ));
        assert!(tree.nodes.iter().any(
            |n| matches!(n, ViewNode::Button(b) if b.action_id == "enable" && b.label == "启用组件")
        ));
        assert!(
            !tree
                .nodes
                .iter()
                .any(|n| matches!(n, ViewNode::Button(b) if b.label.contains("下载")))
        );
        ui.status_error = true;
        ui.status = "本地组件不可用，请检查安装包".into();
        let failed = ui.view();
        assert!(failed.nodes.iter().any(|n| matches!(n, ViewNode::Text(t) if t.text == ui.status && t.style.color == Some(ThemeToken::Danger))));
        assert!(failed.nodes.iter().any(
            |n| matches!(n, ViewNode::Button(b) if b.action_id == "enable" && b.label == "重试启用")
        ));
        ui.status_error = false;
        ui.status = "已取消授权。组件尚未运行，你可稍后重新启用。".into();
        let cancelled = ui.view();
        assert!(cancelled.nodes.iter().any(|n| matches!(n, ViewNode::Text(t) if t.text == ui.status && t.style.color == Some(ThemeToken::SecondaryText))));
    }

    #[test]
    fn replacing_project_discloses_loss_and_offers_current_draft_save() {
        let ui = Ui {
            life: Life::Ready(InstanceHandle(9)),
            section: 0,
            src: "next.mcpack".into(),
            snap: json!({"source":"original.mcpack","accepted":2}),
            ..Ui::default()
        };
        let tree = ui.view();
        assert!(tree.nodes.iter().any(|n| matches!(n, ViewNode::Text(t) if t.text.contains("会替换当前项目") && t.text.contains("未确认"))));
        assert!(tree.nodes.iter().any(|n| matches!(n, ViewNode::Button(b) if b.action_id == "draft_tab" && b.label == "保存当前草稿…")));
        assert!(tree.nodes.iter().any(
            |n| matches!(n, ViewNode::Button(b) if b.action_id == "scan" && b.label == "重新扫描")
        ));
        assert!(
            tree.nodes
                .iter()
                .any(|n| matches!(n, ViewNode::Button(b) if b.action_id == "review_tab"))
        );
    }

    #[test]
    fn initial_page_uses_real_language_selects_and_correct_row_geometry() {
        let ui = Ui {
            life: Life::Ready(InstanceHandle(9)),
            from: "auto".into(),
            to: "zh_CN".into(),
            ..Ui::default()
        };
        let tree = ui.view();
        let select = tree
            .nodes
            .iter()
            .filter_map(|node| match node {
                ViewNode::Select(s) => Some(s),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(select.len(), 2);
        assert!(select.iter().all(|s| s.style.full_width));
        assert_eq!(select[0].selected.as_deref(), Some("auto"));
        assert_eq!(select[1].selected.as_deref(), Some("zh_CN"));
        for n in &tree.nodes {
            if let ViewNode::Container(c) = n {
                assert!(c.style.padding <= 14);
                if c.style.direction == LayoutDirection::Row
                    && c.children
                        .iter()
                        .any(|i| matches!(tree.nodes[*i as usize], ViewNode::Input(_)))
                {
                    assert!(c.style.full_width);
                    assert_eq!(c.style.align, Align::Center)
                }
            }
        }
    }
    #[test]
    fn loaded_workspace_has_sidebar_detail_and_fixed_action_slots() {
        let row = json!({"id":"entry","label":"texts/en_US.lang#key","kind":"语言条目","o":"Original","t":null,"e":null,"s":null,"language":"英语"});
        let ui = Ui {
            life: Life::Ready(InstanceHandle(9)),
            section: 1,
            snap: json!({
                "source":"fixture.mcpack","count":1,"accepted":0,"rows":[row.clone()],"detail":row,
                "page":0,"pages":1,"page_size":40,"filtered_count":1,"from":"auto","to":"zh_CN"
            }),
            ..Ui::default()
        };
        let tree = ui.view();
        let ViewNode::Container(root) = &tree.nodes[tree.root as usize] else {
            panic!("workspace root")
        };
        assert_eq!(root.children.len(), 4);
        for index in [root.children[1], root.children[2]] {
            let ViewNode::Container(pane) = &tree.nodes[index as usize] else {
                panic!("workspace pane")
            };
            assert_eq!(pane.children.len(), 3);
        }
        assert!(tree.nodes.iter().any(|n|matches!(n,ViewNode::Button(b) if b.action_id=="focus_entry"&&b.action_value.as_deref()==Some("entry")&&b.style.background==Some(ThemeToken::Accent)&&b.label=="Original\t—\t待翻译")));
        assert!(
            tree.nodes
                .iter()
                .any(|n| matches!(n,ViewNode::Input(b) if b.action_id=="val:entry"))
        );
    }
    #[test]
    fn first_edit_enables_confirmation_without_network_and_revert_preserves_confirmed_text() {
        let row = json!({"id":"entry","label":"example","kind":"语言条目","o":"Original","t":null,"e":null,"s":null,"language":"英语"});
        let mut ui = Ui {
            life: Life::Ready(InstanceHandle(9)),
            section: 1,
            snap: json!({"source":"fixture.mcpack","count":1,"accepted":0,"rows":[row.clone()],"detail":row,"page":0,"pages":1,"filtered_count":1,"page_size":40}),
            ..Ui::default()
        };
        let confirm_enabled = |ui: &Ui| {
            ui.view().nodes.iter().any(|node| matches!(node, ViewNode::Button(b) if b.action_id == "save:entry" && b.action_value.is_none()))
        };
        assert!(!confirm_enabled(&ui));
        assert!(
            ui.action(&ActionEvent {
                action_id: "val:entry".into(),
                value: Some("译文".into())
            })
            .unwrap()
        );
        assert!(confirm_enabled(&ui));
        assert!(
            ui.action(&ActionEvent {
                action_id: "revert:entry".into(),
                value: None
            })
            .unwrap()
        );
        assert!(!confirm_enabled(&ui));
        assert!(!ui.busy());
        ui.snap["detail"]["t"] = json!("之前确认的译文");
        ui.snap["accepted"] = json!(1);
        ui.edits.insert("entry".into(), "改动".into());
        ui.status_error = true;
        ui.busy_op = "edit".into();
        ui.action(&ActionEvent {
            action_id: "revert:entry".into(),
            value: None,
        })
        .unwrap();
        assert_eq!(ui.snap["detail"]["t"], "之前确认的译文");
        assert!(ui.edits.is_empty());
        assert!(!ui.status_error);
        assert!(ui.status.contains("保留已确认译文"));
    }
    #[test]
    fn table_summary_keeps_column_boundaries_and_local_draft_visible() {
        let row = json!({"id":"entry","label":"texts/en_US.lang#key","kind":"语言条目",
            "o":"A\nB\tC","t":null,"e":"旧译","s":null,"language":"英语"});
        let mut ui = Ui {
            life: Life::Ready(InstanceHandle(9)),
            section: 1,
            snap: json!({"source":"sample.mcpack","count":1,"accepted":0,"rows":[row.clone()],
                "detail":row,"page":0,"pages":1,"filtered_count":1,"page_size":40}),
            ..Ui::default()
        };
        ui.edits.insert("entry".into(), "新译\n第二行".into());
        let tree = ui.view();
        assert!(tree.nodes.iter().any(
            |n| matches!(n,ViewNode::Button(b) if b.action_id=="focus_entry"
            && b.label=="A B C\t新译 第二行\t未确认")
        ));
        assert!(tree.nodes.iter().any(
            |n| matches!(n,ViewNode::Input(i) if i.action_id=="val:entry"
            && i.value=="新译\n第二行")
        ));
        assert_eq!(ui.snap["accepted"], 0);
    }
    #[test]
    fn completed_draft_hides_duplicate_write_and_service_provider_discloses_fields() {
        let mut ui = Ui {
            draft_path: "fixture.json".into(),
            completed_draft: "fixture.json".into(),
            busy_op: "save_draft".into(),
            status: "草稿已保存".into(),
            snap: json!({"accepted":1}),
            service_url: URL.into(),
            service_model: MODEL.into(),
            ..Ui::default()
        };
        assert!(
            !ui.draft_view()
                .nodes
                .iter()
                .any(|n| matches!(n,ViewNode::Button(b) if b.action_id=="save_draft"))
        );
        assert!(
            !ui.service_view()
                .nodes
                .iter()
                .any(|n| matches!(n,ViewNode::Input(i) if i.action_id=="service-url"))
        );
        ui.service_custom = true;
        assert!(
            ui.service_view()
                .nodes
                .iter()
                .any(|n| matches!(n,ViewNode::Input(i) if i.action_id=="service-url"))
        );
    }
    #[test]
    fn resource_and_draft_use_public_path_picker_metadata() {
        let ui = Ui {
            life: Life::Ready(InstanceHandle(9)),
            from: "auto".into(),
            to: "zh_CN".into(),
            ..Ui::default()
        };
        let source = ui
            .view()
            .nodes
            .into_iter()
            .find_map(|n| match n {
                ViewNode::Input(i) if i.action_id == "src" => {
                    PathPicker::decode(i.action_value.as_deref())
                }
                _ => None,
            })
            .expect("shared picker");
        assert_eq!(source.choices.len(), 2);
        assert_eq!(
            source.choices[0].mode,
            bmcbl_plugin_api::PathPickerMode::OpenFile
        );
        assert_eq!(
            source.choices[1].mode,
            bmcbl_plugin_api::PathPickerMode::Folder
        );
        let export = ui
            .export_view()
            .nodes
            .into_iter()
            .find_map(|n| match n {
                ViewNode::Input(i) if i.action_id == "dest" => {
                    PathPicker::decode(i.action_value.as_deref())
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(
            export.choices[0].mode,
            bmcbl_plugin_api::PathPickerMode::SaveFile
        );
        let draft = ui
            .draft_view()
            .nodes
            .into_iter()
            .find_map(|n| match n {
                ViewNode::Input(i) if i.action_id == "draft_path" => {
                    PathPicker::decode(i.action_value.as_deref())
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(
            draft.choices[0].mode,
            bmcbl_plugin_api::PathPickerMode::OpenFile
        );
    }
    #[test]
    fn missing_resource_has_an_actionable_error() {
        let mut ui = Ui {
            life: Life::Ready(InstanceHandle(9)),
            from: "auto".into(),
            to: "zh_CN".into(),
            ..Ui::default()
        };
        ui.action(&ActionEvent {
            action_id: "scan".into(),
            value: None,
        })
        .unwrap();
        assert!(ui.status.contains("请先选择地图或资源包"));
        assert!(!ui.busy());
    }
}

#[cfg(test)]
mod modal_tests {
    use super::*;
    use bmcbl_plugin_api::ActionEvent;
    fn msg(id: &str, value: Option<&str>) -> ActionEvent {
        ActionEvent {
            action_id: id.into(),
            value: value.map(str::to_owned),
        }
    }
    #[test]
    fn service_draft_is_committed_only_by_save() {
        let mut ui = Ui {
            url: URL.into(),
            model: MODEL.into(),
            service_url: URL.into(),
            service_model: MODEL.into(),
            ..Ui::default()
        };
        ui.service_action(&msg("service-model", Some("custom-model")))
            .unwrap();
        assert_eq!(ui.model, MODEL);
        ui.service_action(&msg("service-save", None)).unwrap();
        assert_eq!(ui.model, "custom-model");
        ui.service_action(&msg("service-url", Some("http://remote.example")))
            .unwrap();
        ui.service_action(&msg("service-save", None)).unwrap();
        assert_eq!(ui.url, URL);
    }
    #[test]
    fn modal_views_do_not_draw_their_own_close_control() {
        let ui = Ui {
            service_url: URL.into(),
            service_model: MODEL.into(),
            ai_plan: Some(AiPlan {
                all: true,
                id: "fixture".into(),
                source: "Synthetic".into(),
                url: URL.into(),
                model: MODEL.into(),
            }),
            ..Ui::default()
        };
        for tree in [
            ui.service_view(),
            ui.consent_view(),
            ui.draft_view(),
            ui.export_view(),
        ] {
            assert!(!tree.nodes.iter().any(|n|matches!(n,ViewNode::Button(b) if b.label=="关闭"||b.action_id=="close"||b.label=="×")));
        }
    }
}
