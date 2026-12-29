// SPDX-License-Identifier: GPL-3.0-only
// Adapted from BMCBL runtime fixture; see NOTICE.md. Test services carry synthetic display data only.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}};

use bmcbl_plugin_runtime::{
    Allowlist, AppInfo, PluginCapabilities, PluginEngine, PluginError, PluginExecution,
    PluginHostContext, PluginInitState, PluginLimits, PluginPolicy,
};

#[derive(Default)]
struct MockContext {
    approved: AtomicBool,
    approval_attempts: AtomicUsize,
}

impl PluginHostContext for MockContext {
    fn invoke_service(&self, name: &str, _args: Vec<u8>) -> Result<String, PluginError> {
        Ok(name.to_string())
    }
    fn take_service(&self, id: &str) -> Result<Option<Vec<u8>>, PluginError> {
        let data=match id{
       "native.request-installed" => {
           if self.approval_attempts.fetch_add(1, Ordering::SeqCst) == 0 {
               return Err(PluginError::denied("native component approval was not granted"));
           }
           self.approved.store(true, Ordering::SeqCst);
           vec![]
       },
       "native.load" => {
           if !self.approved.load(Ordering::SeqCst) {
               return Err(PluginError::denied("native component must be approved by the user"));
           }
           postcard::to_allocvec(&1u64).unwrap()
       },
       "native.create-instance"|"native.submit-command"=>postcard::to_allocvec(&1u64).unwrap(),
       "native.read-events"=>postcard::to_allocvec(&r#"{"source":"synthetic.mcworld","count":4,"filtered_count":4,"accepted":1,"suggestions":1,"page":0,"pages":1,"page_size":40,"warnings":[],"message":"扫描完成，源文件未修改","rows":[{"id":"fixture","label":"db/FrontText","kind":"告示牌","o":"Welcome to Aurora. Find the key!","e":"欢迎来到晨星，找到钥匙！","language":"拉丁字母，可能为英语","s":"欢迎来到晨星岛。找到钥匙！"}],"detail":{"id":"fixture","label":"db/FrontText","kind":"告示牌","o":"Welcome to Aurora. Find the key!","e":"欢迎来到晨星，找到钥匙！","language":"拉丁字母，可能为英语","s":"欢迎来到晨星岛。找到钥匙！"}}"#.as_bytes()).unwrap(),
       _=>panic!("unexpected test service: {id}"),
      };
        Ok(Some(data))
    }
    fn http_get_text(
        &self,
        _info: bmcbl_plugin_runtime::PluginCallInfo<'_>,
        _url: &str,
        _ttl_seconds: u32,
        _max_bytes: u32,
    ) -> Result<bmcbl_plugin_runtime::HttpTextResponse, PluginError> {
        Err(PluginError::not_found("mock context has no http"))
    }

    fn read_resource_text(
        &self,
        _info: bmcbl_plugin_runtime::PluginCallInfo<'_>,
        _path: &str,
    ) -> Result<String, PluginError> {
        Err(PluginError::not_found("mock context has no resources"))
    }

    fn read_resource_bytes(
        &self,
        _info: bmcbl_plugin_runtime::PluginCallInfo<'_>,
        _path: &str,
    ) -> Result<Vec<u8>, PluginError> {
        Err(PluginError::not_found("mock context has no resources"))
    }

    fn write_config(
        &self,
        _info: bmcbl_plugin_runtime::PluginCallInfo<'_>,
        _text: &str,
    ) -> Result<(), PluginError> {
        Ok(())
    }

    fn task_create(
        &self,
        _info: bmcbl_plugin_runtime::PluginCallInfo<'_>,
        _request: bmcbl_plugin_runtime::TaskCreateRequest,
    ) -> Result<String, PluginError> {
        Err(PluginError::not_found("mock context has no tasks"))
    }

    fn task_update(
        &self,
        _info: bmcbl_plugin_runtime::PluginCallInfo<'_>,
        _request: bmcbl_plugin_runtime::TaskUpdateRequest,
    ) -> Result<(), PluginError> {
        Err(PluginError::not_found("mock context has no tasks"))
    }

    fn task_finish(
        &self,
        _info: bmcbl_plugin_runtime::PluginCallInfo<'_>,
        _request: bmcbl_plugin_runtime::TaskFinishRequest,
    ) -> Result<(), PluginError> {
        Err(PluginError::not_found("mock context has no tasks"))
    }

    fn task_register_definition(
        &self,
        _info: bmcbl_plugin_runtime::PluginCallInfo<'_>,
        _request: bmcbl_plugin_runtime::TaskDefinitionRequest,
    ) -> Result<(), PluginError> {
        Err(PluginError::not_found("mock context has no tasks"))
    }

    fn task_create_typed(
        &self,
        _info: bmcbl_plugin_runtime::PluginCallInfo<'_>,
        _request: bmcbl_plugin_runtime::TaskCreateRequest,
        _definition: &str,
    ) -> Result<String, PluginError> {
        Err(PluginError::not_found("mock context has no tasks"))
    }

    fn service_call(
        &self,
        _info: bmcbl_plugin_runtime::PluginCallInfo<'_>,
        _request: bmcbl_plugin_runtime::ServiceCallRequest,
    ) -> Result<Vec<u8>, PluginError> {
        Err(PluginError::not_found("mock context has no services"))
    }

    fn app_info(&self) -> AppInfo {
        AppInfo {
            version: "0.0.0-test".to_string(),
            build_info: "fixture".to_string(),
            api_version: "1.0.0".to_string(),
        }
    }

    fn download_resource(
        &self,
        _info: bmcbl_plugin_runtime::PluginCallInfo<'_>,
        _request: bmcbl_plugin_runtime::DownloadRequest,
    ) -> Result<String, PluginError> {
        Err(PluginError::not_found("mock context has no downloads"))
    }
}

pub fn fixture_policy() -> PluginPolicy {
    PluginPolicy {
        plugin_id: "bmcbl-essentials".to_string(),
        capabilities: PluginCapabilities {
            ui_page: true,
            ui_window: true,
            ui_hook: true,
            event_global: true,
            toast: true,
            config_read: true,
            ..PluginCapabilities::default()
        },
        limits: PluginLimits::default(),
        network_allow: Allowlist::default(),
        resource_allow: Allowlist::default(),
        external_allow: Allowlist::default(),
    }
}

pub fn instantiate_tool_fixture(
    wasm_path: &std::path::Path,
    policy: PluginPolicy,
) -> (PluginEngine, PluginExecution) {
    let wasm = std::fs::read(wasm_path).expect("read fixture wasm");

    let engine = PluginEngine::new().expect("engine");
    let artifact = engine
        .load_component(&wasm)
        .expect("component should compile");

    let execution = PluginExecution::instantiate(
        &engine,
        &artifact,
        policy,
        Arc::new(MockContext::default()),
        PluginInitState {
            locale: "en-US".to_string(),
            translations: BTreeMap::new(),
            theme: bmcbl_plugin_runtime::ThemeSnapshot::light_default(),
            clipboard_text: None,
            storage_snapshot: Ok(BTreeMap::new()),
            config_text: Ok("key = \"value\"\n".to_string()),
        },
    )
    .expect("instantiate");
    (engine, execution)
}

#[test]
fn genuine_wasm_registers_and_projects_workflow() {
    let wasm = PathBuf::from(std::env::var_os("BMCBL_TOOL_FIXTURE").unwrap());
    let mut policy = fixture_policy();
    policy.plugin_id = "bedrock-l10n".into();
    let (engine, mut e) = instantiate_tool_fixture(&wasm, policy);
    let _keep = &engine;
    let id = "bedrock-l10n";
    let page = "localize";
    let regs = e
        .init(bmcbl_plugin_runtime::PluginContext {
            plugin_id: id.into(),
            api_version: "1.0.0".into(),
        })
        .unwrap();
    assert!(regs.iter().any(|r|matches!(r,bmcbl_plugin_runtime::Registration::Page(p) if p.page_id==page&&p.tool.is_some())));
    fn render_on(e: &mut PluginExecution, p: &str) -> String {
        let tree = e
            .render_page(bmcbl_plugin_runtime::PageRenderRequest {
                plugin_id: "bedrock-l10n".into(),
                page_id: p.into(),
            })
            .unwrap();
        tree.validate().unwrap();
        format!("{tree:?}")
    }
    fn render(e: &mut PluginExecution) -> String {
        render_on(e, "localize")
    }
    fn action_on(e: &mut PluginExecution, p: &str, id: &str, value: Option<&str>) {
        e.handle_event(bmcbl_plugin_runtime::PluginEvent {
            plugin_id: Some("bedrock-l10n".into()),
            page_id: Some(p.into()),
            kind: bmcbl_plugin_runtime::PluginEventKind::Action(
                bmcbl_plugin_runtime::ActionEvent {
                    action_id: id.into(),
                    value: value.map(str::to_string),
                },
            ),
        })
        .unwrap();
    }
    fn action(e: &mut PluginExecution, id: &str, value: Option<&str>) {
        action_on(e, "localize", id, value)
    }
    fn ready(e: &mut PluginExecution, id: &str) {
        e.handle_event(bmcbl_plugin_runtime::PluginEvent {
            plugin_id: Some("bedrock-l10n".into()),
            page_id: None,
            kind: bmcbl_plugin_runtime::PluginEventKind::JobReady(
                bmcbl_plugin_runtime::JobReadyEvent { job_id: id.into() },
            ),
        })
        .unwrap();
    }
    let start = render(&mut e);
    assert!(start.contains("本地资源读取组件") && start.contains("无需额外下载") && start.contains("启用组件"));
    action(&mut e, "enable", None);
    assert!(render(&mut e).contains("正在检查组件"));
    ready(&mut e, "native.load");
    let pending = render(&mut e);
    assert!(pending.contains("等待你的授权") && !pending.contains("action_id: \"enable\""));
    ready(&mut e, "native.request-installed");
    let cancelled = render(&mut e);
    assert!(cancelled.contains("尚未授权") && cancelled.contains("重试启用"));
    action(&mut e, "enable", None);
    ready(&mut e, "native.load");
    ready(&mut e, "native.request-installed");
    ready(&mut e, "native.load");
    ready(&mut e, "native.create-instance");
    let open = render(&mut e);
    assert!(open.contains("打开 Minecraft 资源") && open.contains("扫描资源"), "{open}");
    action(&mut e, "src", Some("synthetic.mcworld"));
    action(&mut e, "scan", None);
    ready(&mut e, "native.submit-command");
    ready(&mut e, "native.read-events");
    let review = render(&mut e);
    assert!(
        review.contains("Welcome to Aurora")
            && review.contains("欢迎来到晨星")
            && review.contains("确认译文"),
        "{review}"
    );
    action(&mut e, "settings", None);
    assert!(e.take_effects().iter().any(|effect|matches!(effect,bmcbl_plugin_runtime::PluginEffect::OpenModal{request,..} if request.page_id=="translation-service")));
    let service = render_on(&mut e, "translation-service");
    assert!(service.contains("保存设置") && service.contains("Index-Translate"));
    assert!(!render(&mut e).contains("保存设置"));
    action_on(
        &mut e,
        "translation-service",
        "service-model",
        Some("custom-model"),
    );
    action_on(&mut e, "translation-service", "service-save", None);
    assert!(render_on(&mut e, "translation-service").contains("设置已保存"));
    action_on(&mut e, "translation-service", "service-default", None);
    action_on(&mut e, "translation-service", "service-save", None);
    action(&mut e, "prompt_all", None);
    assert!(e.take_effects().iter().any(|effect|matches!(effect,bmcbl_plugin_runtime::PluginEffect::OpenModal{request,..} if request.page_id=="translation-consent")));
    let consent = render_on(&mut e, "translation-consent");
    assert!(consent.contains("筛选结果") && consent.contains("确认发送原文"));
    assert!(!render(&mut e).contains("确认发送原文"));
    // A stale/forged send action on the main page cannot submit any native request.
    action(&mut e, "consent-send", None);
    assert!(render_on(&mut e, "translation-consent").contains("确认发送原文"));
    action(&mut e, "export_tab", None);
    assert!(e.take_effects().iter().any(|effect|matches!(effect,bmcbl_plugin_runtime::PluginEffect::OpenModal{request,..} if request.page_id=="export-copy")));
    let export = render_on(&mut e, "export-copy");
    assert!(export.contains("未确认文本保留原样"), "{export}");
    action(&mut e, "open_tab", None);
    let replace = render(&mut e);
    assert!(replace.contains("重新扫描") && replace.contains("保存当前草稿") && replace.contains("会替换当前项目"), "{replace}");
    e.shutdown(bmcbl_plugin_runtime::ShutdownReason::Unload)
        .unwrap();
}
