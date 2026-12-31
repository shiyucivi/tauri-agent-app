# Tauri Agent App 开发交接

## 新对话从这里开始

> 请先阅读仓库根目录的 HANDOFF.md 和 README.md，检查 git status，保留已有改动。从第六阶段 6.1 工作空间管理开始，先用中文讲解设计、权限边界和验收方式，再实现这一小节并运行测试。先让用户能为当前对话选择、更换、解除本机工作目录，暂时不要开放写文件、删除或 Shell。完成后说明关键文件、测试结果和下一步。

**进度**　第一至第五阶段已经实现。第六阶段及以后的内容是建议路线，尚未实施。若新对话有更具体的要求，以新要求为准。项目用于学习，适合按小节推进，解释关键类型和调用链，避免一次铺开所有功能。

**工作区**　Windows PowerShell，仓库根目录为 `D:\CTTICAI\tauri-agent-app`。登录与对话服务在独立仓库 `../tauri-agent-server/`。交接时两个仓库都有未提交的修改和未跟踪文件，包括桌面端的历史客户端、Server 的会话接口和迁移文件。若换设备或分支，请先确认这些文件都在。不要重置工作区或把密钥加入 Git。

## 当前系统如何运行

| 已完成阶段 | 实现与代码入口 |
|---|---|
| 1. Agent 与工具 | [运行入口](src-tauri/src/agent/runtime.rs) 创建一次任务，[执行循环](src-tauri/src/agent/agent_loop.rs) 处理模型轮次和串行工具调用。[工具接口](src-tauri/src/tools/tool.rs) 是 `Tool` 和 `ResponsesTool: Tool`，新工具实现两者并在 [注册中心](src-tauri/src/tools/registry.rs) 注册。保留 `llm/` 学习示例。 |
| 2. 流式输出 | [Responses 适配器](src-tauri/src/agent/responses.rs) 和 [流解析](src-tauri/src/agent/responses/stream.rs) 产生模型事件。Agent 将其转换成 [AgentEvent](src-tauri/src/agent/event.rs)，经 [事件转发](src-tauri/src/commands/agent/events.rs)、[前端 API](src/api/tauri/agent.ts) 到 [聊天页](src/pages/Home.vue)。页面显示文字、工具生成进度、允许展示的参数和执行结果状态。 |
| 3. Session | [SessionManager](src-tauri/src/session/manager.rs) 按窗口管理会话，单个会话同一时间只运行一个任务。不同会话可切换。只把成功的用户问题和最终回答组成 `Exchange` 供后续追问。 |
| 4. Context | [窗口构建](src-tauri/src/context/builder.rs) 保留近期完整问答，[滚动摘要](src-tauri/src/context/compressor.rs) 用当前模型合并旧摘要和新增旧问答，失败时退回滑动窗口。[本地估算](src-tauri/src/context/token_counter.rs) 用于预算，服务端用量在 [TokenSummary](src/components/TokenSummary.vue) 展示。 |
| 5. Supabase PostgreSQL | [历史命令](src-tauri/src/commands/history.rs) 和[窗口状态](src-tauri/src/commands/state.rs) 管理登录绑定和令牌同步。[Agent 命令](src-tauri/src/commands/agent.rs) 通过[运行接口](src-tauri/src/database/runs.rs) 调用 [Server](../tauri-agent-server/src/api/sessions.rs)。Server 负责访问 Supabase。成功写入云端后才提交内存历史。 |

### 后续开发要保留的行为

- **区分生成与执行。** 流式参数和 `ToolCallReady` 仅用于预览。等模型完整返回，验证整批调用的 ID、数量和轮次后再按顺序执行。普通工具失败通过原 `call_id` 交还模型。不要在流式回调里执行工具。
- **保留取消机制。** 默认最多 8 轮模型请求、16 次工具调用。Agent、工具、模型调用不加应用层超时。保留登录请求 20 秒、GAIA 下载 60 秒限制。取消使用 `CancellationToken`，每次运行只产生一个终止事件。
- **区分桌面端和示例。** 桌面端在 `ModelState::run_agent` 中每次组装工具，目前只注册 `Calculator`。[现有文件工具](src-tauri/src/tools/filesystem.rs) 使用调用方授权的逻辑名 `source.txt`、`result.txt`，限 UTF-8、64 KiB、排他创建。保留 [翻译示例](src-tauri/examples/agent_translate.rs) 的兼容性，不要把它直接改成可访问任意路径的工具。
- **区分数据与权限。** 云端问答和摘要可以跨设备恢复，本机路径、工作空间授权、待审批请求和批准状态不应随历史恢复。重放历史只能更新展示，不能再次调用工具。

### 云端存储现状

项目为 `TauriAgentDb`。[会话迁移](../tauri-agent-server/supabase/migrations) 已执行到阶段 2.4。四张表均启用 RLS。

| 表 | 数据 |
|---|---|
| `public.agent_sessions` | 账号、标题、最近模型、提问总数、版本号和成功问答摘要 |
| `public.agent_exchanges` | 用户原文和从 0 开始的提问顺序 |
| `public.agent_runs` | 运行 ID、模型、状态、回答或错误码、时间和统计 |
| `public.agent_run_events` | 按序排列的展示事件，包含可回放的部分文字和工具进度 |

会话和版本相关的 RPC 为 `agent_list_sessions`、`agent_load_session`、`agent_commit_run`、`agent_select_run`、`agent_delete_session`。最后一个问题支持重试、切换模型重新生成和选择成功版本。追加 Run 或修改选中版本会推进会话版本，问题数保持不变。成功、失败和用户停止均保存，只有成功且选中的回答会进入模型上下文。用 `revision` 检测并发修改。请求超时后可按原 Run ID 和原内容重发写入，不能自动重跑模型或工具。

[执行历史](src/components/RunHistory.vue) 使用 [只读接口](src/api/tauri/runs.ts)。打开会话和切换版本均直接返回统计，不再附带事件。`agent_list_runs` 按问题列出所有尝试，`agent_load_run` 获取其他成功版本的正文，`agent_load_run_events` 按游标分页。查看执行过程不修改选中版本、摘要、模型上下文或 `revision`。主请求与摘要请求的 Token 单独保存，界面合计展示。

**验证缺口**　已做线上数据库回滚测试、匿名访问拒绝测试和本地模拟接口测试。还未用真实账号在桌面端完整验证登录、发送、重启、恢复、追问、删除的全过程。可在有测试账号和模型配置时补做，使用无敏感内容的专用测试会话。

## 第六阶段建议按四个小节推进

### 6.1 工作空间管理（下次优先）

**验收场景**　会话 A 选择本机目录后显示目录名，切到会话 B 看不到 A 的授权。A 可解除或更换目录。重启、退出登录或从云端重新打开对话后必须重新选择。没有目录时仍可聊天和使用计算器。

1. **先定授权生命周期。** 建议按窗口、当前登录连接和会话绑定。注意 [Home.vue](src/pages/Home.vue) 在首次发送时才调用 `session_create`。若用户先选目录，可在选择成功时创建内存会话并复用其 ID，首次运行结束前不写云端。检查新建空对话、删除空对话和取消选择的行为。
2. **让 Rust 持有真实根目录。** 建议新增 `src-tauri/src/workspace.rs`、`workspace/manager.rs`、`workspace/path.rs`。由用户通过原生目录选择器授权，前端只接收展示名称和绑定状态。核对 Tauri 2 对话框插件、能力配置和 [命令注册](src-tauri/src/lib.rs)，不要开放任意文件系统权限。
3. **建立统一的路径检查。** 模型只能提交工作空间内的相对路径。测试绝对路径、父目录穿越、Windows 盘符与 UNC、符号链接和目录联接越界。创建新文件时校验已有父目录，并在实际打开时防止路径被替换。不要仅靠字符串前缀判断。
4. **处理并发与失效。** 建议运行中禁止更换目录，先停止任务再切换。退出、刷新、删除会话时释放授权。目录选择器晚返回时重新核对原窗口、连接和会话，防止授权落到另一个对话。
5. **测试后再开放工具。** 使用临时目录做 Rust 测试，前端模拟选择成功、取消、切换和解绑。6.1 完成后只需工作空间管理可用，文件读写放在后续小节。

### 6.2 工具权限与审批

- 建议新增 `permission.rs` 和 `permission/`，区分自动允许、需要审批、拒绝。策略在 Rust 执行，审批插入完整调用校验之后、实际执行之前。`ToolCallStarted` 应表示已获授权且即将执行。
- 通过新 Agent 事件和 Tauri Command 展示审批卡片并接收决定。绑定窗口、登录连接、会话、`run_id`、`call_id`、工作空间和确切操作。初版支持本次允许与拒绝，后续再考虑限定范围的会话授权。
- 拒绝时不执行工具，返回结构化失败。停止、退出、删除或事件通道断开时清理等待中的审批。测试重复回复、过期回复、跨会话回复和等待中取消。审批预览和展示事件分别处理，避免敏感内容写进云端历史。

### 6.3 文件工具

1. 先接入 `list_directory`、`read_file`，再加 `search_files`、`grep`。只在已授权的工作空间注册，限制读取字节数、搜索范围和返回结果数。
2. 再实现 `write_file`、`create_directory`、`edit_file`。默认不覆盖，修改前展示目标及差异，审批后复核文件版本。删除能力单独评审。
3. 明确告知用户读取的内容可能发送给模型，回答和摘要也可能保存到云端。为密钥文件、隐藏目录、二进制文件和超大文件制定策略。

**端到端验收**　选择测试目录，让 Agent 查找 Markdown 文件、阅读并整理介绍，审批后创建新的 `README.md`。拒绝写入、目标已存在或路径越界时，原文件保持不变。

### 6.4 Shell 工具

独立设计，默认关闭。先明确命令与参数审批、进程工作目录、环境变量过滤、输出上限、取消时清理进程树和系统级隔离。仅设置工作目录无法限制子进程访问其他文件。不要把文件工具的授权直接扩展到 Shell。

## 更远的候选路线

| 阶段 | 建议目标 | 可验证成果 |
|---|---|---|
| 7. 自主规划与任务管理 | 拆分任务、显示步骤、跟踪依赖与进度 | 多步任务能暂停或取消，恢复时避免重复执行有副作用的步骤。 |
| 8. 长期记忆与知识检索 | 区分会话摘要和跨会话记忆，按账号检索 | 用户可以查看、纠正、删除记忆，回答可追溯到来源。 |
| 9. MCP 客户端 | 让应用发现和调用外部 MCP 工具，复用审批策略 | 一个测试服务器的工具能被发现、审批、执行和取消。本次开发使用的 Supabase MCP 与应用内 MCP 客户端是两件事。 |
| 10. 多 Agent 协作 | 任务分工、权限隔离和结果汇总 | 子任务可独立取消，不自动继承其他任务的工作空间权限。 |

这些阶段尚未确定详细设计。建议每节完成后更新本文件的进度、验证结果和下一步。

## 开发与验证

从仓库根目录运行。详细配置见 [README](README.md)。登录与历史请求共用 `VITE_API_URL`。Supabase 配置仅由 `../tauri-agent-server/.env` 或服务端进程环境提供。桌面模型配置在 `src-tauri/src/model_constants.local.rs`。不要输出或提交令牌、密码、API Key 或服务端密钥。

```powershell
# 两个终端分别启动登录服务和桌面应用
pnpm dev:server
pnpm tauri dev
```

```powershell
# 已缓存 Rust 依赖时可离线验证
cargo test --offline --manifest-path src-tauri/Cargo.toml --lib --tests
cargo check --offline --manifest-path src-tauri/Cargo.toml --examples
pnpm test
pnpm build
$env:PLAYWRIGHT_BROWSER = "chrome"
pnpm test:e2e --workers=1 --output=output/playwright/workspace
git diff --check
```

命令分组后通过 85 项桌面 Rust 测试、19 项前端单元测试和 Rust 示例编译。11 个 IPC 命令名称和参数保持不变。新增测试覆盖窗口间通道隔离和中断任务清理。

此前会话接口迁移和 App 接口拆分时，已通过 27 项 Server 测试、16 项桌面和窄屏浏览器测试及前端构建。浏览器测试模拟 Tauri IPC。另用本地模拟模型和 Supabase 验证了桌面 HTTP 客户端与真实 Axum 服务之间的请求，未对线上账号执行写入。
