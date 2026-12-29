# BedrockL10n · 基岩资源翻译

<img src="assets/icon.png" width="96" height="96" alt="BedrockL10n · 语言方块">

BMCBL「工具箱 → 资源翻译」插件。选择 .mcworld、.mcpack、ZIP 或解包文件夹，扫描后直接在启动器中校对。首版安装包面向 Windows x86-64，须使用支持新版表单布局与原生模块授权的 BMCBL。按启动器本地插件导入流程选择 dist 内 .bmcblx，点击「打开工具」，首次打开使用 SDK 共用原生组件状态面板：明确提示组件随包安装、无需下载；点击启用核查授权，若未授权则由宿主提示。取消授权不执行组件，可重新启用；后续直接复用已批准的相同组件。不更改启动器全局配置，也不自动联网。

### 从选择到导出
1. 关闭正在使用该存档的游戏。在公共路径选择控件中选择文件或文件夹，或者粘贴路径；语言下拉默认「自动检测 → 简体中文」，按需更改后点「扫描资源」。默认自动检测：NBT 文字逐条识别；对资源包，每个 texts 目录自动选择非目标语的源 .lang（优先 en_US，否则按语言代码稳定排序）。也可手动指定语言。
2. 扫描完成自动进入桌面校对工作台。如果要换资源，入口会明确说明重新扫描将替换当前项目，并提供保存当前草稿与返回工作台的动作。全宽原文/译文/状态表格支持搜索、筛选、分页（每页 40 项）；下方并列显示原文与可编辑译文，两区独立滚动，中间分隔条可拖动或 Tab 聚焦后用方向键调整比例。确认译文或 Ctrl+S，上一条/下一条继续校对；本地未确认编辑与 AI 建议独立标识。放弃未确认编辑与撤销已确认译文是不同动作。底部总进度和草稿、导出操作不随表格滚动。可把已确认译文保存为草稿，下次扫描同一源后恢复。对未扫描、缺失或原文有变化的条目，不强行套用。
3. AI 可选。默认是[哔哩哔哩 Index-Translate 公共服务](https://github.com/bilibili/Index-Translate/blob/main/README_zh.md)（无需密钥）。选择「自定义兼容服务」后可填写 OpenAI Chat Completions 兼容服务的完整端点和模型名，本机服务可用 HTTP 回环地址。需要密钥时，在启动器进程环境设置 BEDROCK_L10N_ENDPOINT（与完整端点精确相等）和 BEDROCK_L10N_API_KEY；不写入地图、草稿或包，不向 B 站传递。原生 Anthropic/Gemini 等不同协议未直接接入，可使用兼容网关。模型须能遵循输出格式。
4. 选择「AI 翻译」或「批量翻译…」。确认与翻译服务均使用 BMCBL 公共弹窗；右上角原生关闭控件可返回校对。关闭进行中的确认弹窗不会取消后台翻译，取消任务需明确点击取消。单条只发送当前编辑条目，批量按当前搜索范围发送所有未翻译项；发送前显示服务与模型并再次确认。只有再次确认，才会发送当前范围待翻译的纯文本。不传整张地图、命令、路径或其他字段。失败或限流时停止；成功建议在当前会话中保留，重试跳过已有建议。取消在当前请求结束或超时后生效。AI 建议默认不导出。
5. 「导出」选一个**不存在的新位置**。可输出目录、.mcworld 或 .mcpack，实际使用相同的地图/包格式。默认只写已确认条目；地图摆放和坐标不变，玩家数据和未支持的资源原样复制。正式替换前，先用游戏打开这个副本；原始地图不动。

### 覆盖范围
- 地图：真实基岩 LevelDB 区块方块实体、现代 actor、旧实体记录；新旧告示牌的正反面，实体及容器自定义名、物品展示名称、Lore、可写书页、世界名和 .mcstructure 中可识别的相同字段。
- 内容包：texts 下源语言 .lang 键值，保留源语言，合并目标语言已有文本、注释和无关键；更新 languages.json。识别 manifest 标题/描述字面量以及 NPC 对话场景、按钮和 rawtext.text。只改文字，格式码与占位符会校验。
- 命令方块：仅支持可明确识别的 tellraw、titleraw（title/subtitle/actionbar）内 rawtext.text。识别部分旧 execute 选择器及坐标（含 detect），以及部分新版 execute … run；不升级或执行命令。选择器、坐标、命令名、翻译键与计分板字段保留。复杂/未知语法、脚本、.mcfunction、图片中的文字和加密商城内容不处理，不解密。支持的 execute 子句见 native/src/command.rs。[微软版本说明：1.19.50](https://learn.microsoft.com/en-us/minecraft/creator/documents/update1.19.50)。
- 保护：未修改文件按字节复制；替换前核对对应原文和目标已有文本，不覆盖已有输出。遇到无效数据库、数据变化或取消，撤销暂存输出。非标准 JSON/JSONC 跳过并给出提示。每个文本最多 12 KB，每项目最多 20 万条、32 GiB；限制是拒绝而不是截断。
- 存储层与 WorldPort 同源，直接采用 BMCBL 的 bedrock-leveldb 和 bedrock-nbt，不启动 Bedrock 服务端，不安装额外运行时。地图翻译不需要解码重建地形。

### 桌面工作台兼容性
0.1.11 需要支持新版插件 workspace 及公共路径选择的 BMCBL 宿主，已验证的兼容宿主基线为 [BMCBL be11d0e0](https://github.com/Chlna6666/Better-Minecraft-Bedrock-Launcher/commit/be11d0e09cd67bb0fcc29a5ab2551e5f64af8fbe)。WIT 1.0.0 保持不变；旧插件继续使用原布局。workspace_page / workspace_pane 声明固定工具栏、结果和编辑区、状态栏。manifest [workspaces.localize] 的 stacked_table 选择全宽表格和按实际容器尺寸分配的比较编辑器；table_columns 声明列标题、宽度，multiline_inputs 指定公共 PlainText 编辑器的 action 前缀。View::path_picker 请求宿主系统选择框，取消不触发 I/O；View::select_full 与 command_enabled 分别声明等宽选择器和真实禁用控件。不再依赖独立 rfd 对话框，不用窗口高度猜测编辑器尺寸。

### 构建 / 验证
PowerShell 7、仓库指定的 Rust 工具链（含 wasm32-wasip2）、Python 3。根目录运行 pwsh -File scripts/build.ps1，离线可加 -Offline。执行 cargo test --locked -p bedrock-l10n-plugin、cargo test --locked --release -p bedrock-l10n-native --tests。发行文件包含 .bmcblx 与 SHA-256 校验文件，原生库与 WASM 均在构建时校验；归档同步附带锁定依赖及独立许可库的许可证声明。GitHub Actions 在 Windows x86-64 上构建并测试，v<版本> 标签与 Cargo 插件版本一致时才创建发行。实际网络测试单独用 cargo test --locked --release -p bedrock-l10n-native --test roundtrip bilibili_public_single_fixture -- --ignored --nocapture；只发送合成句子。引擎与 UI 共用一个 target；无需单独安装 Java、Python 运行时或游戏服务端才能使用安装包。语言质量：逐条判断假名、汉字、韩文与拉丁文字，可见文本混写也整条翻译；语言猜测不是强制规则。数字、命名空间 ID、占位符和格式码在请求前替换为标记，并校验顺序和数量后恢复。中文译文如仍有疑似外语，最多再请模型检查一次，仍有疑问则标为「待复核」，绝不自动采用。汉字短句无法单凭字形区分中日文，专有名词不强制改写。
参考：[Minecraft Wiki：旧 /execute](https://minecraft.wiki/w/Commands/execute_(old))、[新版 /execute](https://minecraft.wiki/w/Commands/execute)、[基岩世界格式](https://minecraft.wiki/w/Bedrock_Edition_level_format)、[Bedrock Wiki：Raw Text](https://wiki.bedrock.dev/text/rawtext)、[Microsoft：Raw Message JSON](https://learn.microsoft.com/en-us/minecraft/creator/reference/content/rawmessagejson)。插件保留原命令形式，支持最多八层白名单嵌套及 with/rawtext 中明确的 text 字段；不处理整条任意命令、with 的不明用途普通字符串或动态引用。
