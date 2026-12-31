# Tauri Agent App

简单的 AI Agent 对话界面，使用 Tauri 2、Vue 3、Nuxt UI 4、Tailwind CSS 4、Vite、TypeScript 和 Rust。

在桌面 App 登录后，输入消息并点击“发送”或按 Enter，Shift + Enter 换行。可以在同一对话中连续追问，也可以通过侧边栏新建、切换或删除对话。每个对话独立保留消息、工具卡片、模型选择和草稿。切换对话时正在生成的回复会继续，切回原对话可点击“停止”。

试试输入“请使用计算器，先计算 123 × 456，再把结果除以 12”。模型可以自行决定是否调用工具。桌面端目前只注册计算器，文件读写需在 Rust 中预先授权，可使用下方的翻译示例体验。

Hash 路由使用 `/#/login` 和 `/#/`。旧的 `/#/settings` 链接会回到聊天页，未登录时先进入登录页。桌面端将成功、失败和手动停止的执行记录保存到 Supabase PostgreSQL。换设备或重启后，登录同一账号即可从侧边栏打开云端历史。未发送的草稿只保留在本次登录期间。

## 桌面模型配置

填写 `src-tauri/src/model_constants.local.rs` 中的 `OPENAI_BASE_URL` 和 `OPENAI_API_KEY`。如该文件不存在，将 `src-tauri/src/model_constants.rs` 复制为 `model_constants.local.rs`。服务和所选模型须支持 Responses API 流式响应及函数调用。无密钥的本地服务可将 `OPENAI_API_KEY` 留空。

在聊天输入框左下角选择 `qwen3.8-flash` 或 `qwen3.8-max`。默认使用 `qwen3.8-flash`，每次发送都会把当前选择传给 Rust。

本地常量文件已被 Git 忽略。修改后重新编译桌面 App。常量会编译进桌面程序，含真实 API Key 的构建仅供本机使用。

## 开发

### 用户登录与 Axum 服务

前端首次打开显示邮箱密码登录页，登录成功后进入对话界面。侧边栏显示当前用户，菜单提供“退出登录”。刷新页面或重启应用后需要重新登录。

`../tauri-agent-server/` 是独立 Git 仓库中的 Axum 服务。密码由 Supabase Auth 存储和验证，`public.users` 仅保存与 `auth.users.id` 关联的用户资料。后端使用 Publishable key 调用 Supabase Auth，并通过 `/auth/v1/user` 验证受保护请求中的 Bearer JWT；用户资料查询也携带该用户的令牌，由 RLS 限制为自己的资料。客户端不能创建资料、读取他人资料或修改邮箱、用户 ID。

服务端管理数据库配置和迁移。已有项目无需重跑迁移。新环境的用户资料、会话表和 RPC 前置条件见 [Server 开发说明](../tauri-agent-server/README.md)。

在 Supabase Dashboard 的 Authentication → Users → Add user → Create new user 创建邮箱密码用户，并为管理员创建的测试账号开启确认状态。不要把密码插入 `public.users`。也可以在 `../tauri-agent-server/.env` 单独设置服务端 `SUPABASE_SECRET_KEY`，再使用管理员脚本生成随机密码并创建一个已确认用户：

```powershell
node ../tauri-agent-server/scripts/create-user.mjs user@example.com
```

脚本只读取你提供的 Supabase 配置，不读取 Codex 登录凭据。随机密码保存在被 Git 忽略的 `../tauri-agent-server/test-user.local` 中；如果文件已存在，脚本会停止，避免覆盖密码。Secret key 仅供此脚本使用，不需要交给前端或常驻登录服务。

启动后端与前端，分别在两个终端运行：

```powershell
npm run dev:server
npm run tauri dev
```

仅在浏览器检查登录页时，可以用 `npm run dev` 代替第二条命令。后端默认监听 `127.0.0.1:3000`。按 `../tauri-agent-server/.env.example` 配置服务端的 `.env`，同名进程环境变量优先。后端不再读取桌面项目的 `src-tauri/.env`。如需代理，可在启动服务的进程中配置 `HTTPS_PROXY`，并将本地地址加入 `NO_PROXY`。

前端默认连接 `http://127.0.0.1:3000`，可通过项目根目录 `.env` 的 `VITE_API_URL` 指向部署后的服务。远端服务地址必须使用 HTTPS，生产服务应由 HTTPS 反向代理提供 TLS，并把前端实际来源加入后端跨域白名单。当前限流按直连服务器的 socket IP 计数，不信任客户端的转发头；多实例部署需在网关配置共享限流。

接口：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/api/auth/login` | JSON `{ "email": "...", "password": "..." }`，返回用户及会话 |
| POST | `/api/auth/refresh` | JSON `{ "refresh_token": "..." }`，轮换会话令牌 |
| GET | `/api/auth/me` | Bearer JWT，返回当前用户资料 |
| POST | `/api/auth/logout` | Bearer JWT，撤销当前会话的刷新令牌 |
| GET | `/api/sessions` | 获取当前用户的对话列表 |
| GET | `/api/sessions/{id}` | 读取问答、会话摘要和当前显示的执行统计，不含事件 |
| GET | `/api/exchanges/{id}/runs` | 按尝试次数倒序返回该问题的全部执行概览，不含回答正文和事件 |
| GET | `/api/runs/{id}` | 读取单次执行的概览、所属问题 ID 和回答正文 |
| GET | `/api/runs/{id}/events?cursor=0&limit=30` | 按事件顺序分页返回 `{runId, events, nextCursor}` |
| POST | `/api/sessions/{id}/runs` | 按预期版本提交运行结果并获取回执 |
| PUT | `/api/sessions/{id}/exchanges/{exchangeId}/selected-run` | 持久化最后一个问题选中的回答版本 |
| DELETE | `/api/sessions/{id}` | 删除对话和所属问答 |
| GET | `/health` | 本地服务存活状态 |

打开聊天页时，`session_connect` 将登录服务地址、用户 ID 和 access token 绑定到当前窗口。Rust 在内存中保留 access token，随历史请求发送给 Axum。前端刷新后通过 `session_refresh` 同步新令牌，Rust 通过 `/api/auth/me` 核对账号后才替换。refresh token 只保留在前端内存。应用不将令牌写入聊天表、localStorage、sessionStorage 或日志。登录页提交后清空密码框，自动刷新采用单一并发请求，防止重复使用轮换令牌。退出后先清除本地状态，再请求远端撤销会话。Supabase 已签发的 JWT 在到期前可能仍然有效。登录和刷新接口每个来源 IP 每分钟最多 10 次请求，错误密码返回通用信息，认证响应设置 `Cache-Control: no-store`。

运行鉴权测试：`cargo test --manifest-path ../tauri-agent-server/Cargo.toml` 和 `npm test`。后端测试使用本地模拟 Supabase，不会创建云端用户。`npm run test:e2e` 使用本机 Edge 验证桌面和窄屏的登录、聊天、退出以及旧链接跳转；接口和 Tauri IPC 使用测试替身，不消耗模型额度。其他系统可在 `playwright.config.ts` 中更改浏览器 channel。

可设置 `$env:PLAYWRIGHT_BROWSER = "chrome"` 使用本机 Chrome。也可运行 `npx playwright install chromium --only-shell` 安装配套测试浏览器，再设置 `$env:PLAYWRIGHT_BROWSER = "chromium"` 后运行 `npm run test:e2e`，适用于本机 Edge 无头进程不稳定的环境。

主 UI 框架为 Nuxt UI，使用其 ChatPrompt、DropdownMenu、Select、Avatar、Button、FormField 和 Input 组件。页面布局、间距、颜色和响应式样式使用 Tailwind 工具类；全局主题位于 `src/styles.css`，组件主题配置位于 `vite.config.ts`。Lucide 图标在构建时本地打包。

```sh
npm install
npm run tauri dev
```

仅预览前端：`npm run dev`。实际模型调用需要 Tauri 桌面运行环境。

运行前端单元测试：`npm test`。

运行 Rust 配置与 SDK 调用测试：`cargo test --manifest-path src-tauri/Cargo.toml`。测试使用本地模拟 API，不消耗模型额度。

## Rust Agent 核心

在项目根目录运行以下命令即可验证核心逻辑。测试使用脚本模型、本地模拟 Responses 服务和临时文件，无需模型密钥。

```powershell
cargo test --manifest-path src-tauri/Cargo.toml
cargo check --manifest-path src-tauri/Cargo.toml --examples
```

如需调用真实模型，按下文「Rust 示例」配置 `src-tauri/.env`，选择支持 Responses 流式响应和函数调用的模型。以下命令会向该模型发送任务，翻译示例还会发送样例文件正文。

```powershell
cargo run --manifest-path src-tauri/Cargo.toml --example agent_stream
cargo run --manifest-path src-tauri/Cargo.toml --example agent_calculator
cargo run --manifest-path src-tauri/Cargo.toml --example agent_translate
```

- `agent_stream` 实时输出各轮文字和工具状态，只注册计算器。可在命令末尾追加 `-- "请用计算器求 123 × 456"` 自定义任务。该示例直接展示分片，结束时不会重复打印最终答案。
- 计算示例先求和再乘以 19，预期结果为 8018。示例检查至少两次成功的计算器调用。
- 翻译示例读取 `src-tauri/examples/translation-source.txt`，依次检查读取、写入成功并验证译文非空。每次运行的输出保存到 `src-tauri/target/agent-translations/<UUID>/result.txt`，完成后打印路径。

### 运行与扩展

入口位于 `src-tauri/src/agent.rs`。参考 `examples/common/agent.rs`，将模型适配器、显式注册的工具和 `AgentConfig` 传入 `AgentRuntime::new`。一次运行处理一条用户指令，可以内部多轮调用工具。`run` 保留独立任务入口，桌面聊天使用 `run_with_history` 传入本会话已完成的问答。

1. `AgentModel::start` 为每个任务创建独立的 `ModelRun`。`ModelRun::next(outputs, events)` 通过 `ModelEventSink` 发送文本增量和工具调用生成进度，返回完整的 `ModelTurn`。`ResponsesAdapter` 使用 `stream: true` 和 `store: false`，每轮回放完整的模型输出及按 `call_id` 对应的工具结果。
2. 在工具文件中实现 `Tool` 的 `definition` 和 `execute`，再用 `impl ResponsesTool for Calculator {}` 这样的声明启用 Responses API 支持。`ResponsesTool: Tool` 要求实现者具备基础工具能力。默认的 `responses_tool()` 直接用通用定义构建 API 工具，特殊工具可重写此方法。`ToolRegistry::register` 只接受实现了 `ResponsesTool` 的工具。Agent 和 ReAct 通过 `responses_tools()` 获取定义，按模型返回顺序串行执行工具，并将失败结果回传给模型。
3. 通过 `AgentEventSink` 接收运行、轮次和工具事件。`TracingEventSink` 只记录事件元数据。调用方可克隆 `CancellationToken` 并调用 `cancel()` 停止任务。取消不会回滚已发起的文件操作，写入中断时请检查目标文件。

默认最多请求模型 8 轮、调用工具 16 次。最后一轮只接受最终答案。应用对 Agent 任务、工具执行和模型请求均不设超时。若模型或工具一直没有响应，任务会持续等待，直到调用方主动取消或底层连接报错。

### Session 多轮对话

可以先发送“我的项目叫青竹”，再追问“刚才的项目叫什么？”。新建对话后，第二个对话没有此前的消息。切回原对话可以接着聊。

- `session_id` 标识一段对话。`run_id` 标识一次发送，`round` 是这次发送内部第几次请求模型。每次发送重新计算轮次和工具调用次数。
- Vue 在首次发送时调用 `session_create`，后续传入 `sessionId`、当前消息、所选模型和事件通道。重试和重新生成还会传入当前展示的 `retryRunId`。侧边栏使用首条消息作为标题，按最近发送顺序排列。确认删除后调用 `session_delete`。
- `src-tauri/src/session/manager.rs` 按窗口隔离会话。`SessionManager::begin` 独占当前会话，同一会话同时只能运行一个任务。取消只影响当前任务，删除前须先停止生成。退出或刷新时中止该窗口的会话任务。
- 模型成功且云端确认保存后，`SessionTurn::commit` 追加一对 `Exchange`，包含用户原文和最终回答。失败和取消的记录供界面回放，不进入模型上下文，也不更新摘要。切换模型仍保留当前会话上下文。
- `ResponsesAdapter` 按时间顺序发送预算内的历史问答，再追加当前问题。工具调用、工具返回值和加密推理项只在同一次运行中回放。

### 重试、重新生成与版本选择

- 最后一条回复失败或已停止时，点击「重试」会再次执行原问题。成功后点击「重新生成」可使用输入框当前模型生成另一版回答，旁边的下拉箭头可直接选择模型并执行。输入框草稿保持不变。
- 任务重跑会分配新 Run ID，可能再次使用工具。每个 Run 都保存在同一个 Exchange 下。重新生成失败或停止时保留原回答。只有成功的版本可通过左右箭头切换。
- 切换版本由 [session_select_run](src-tauri/src/commands/runs.rs) 调用 Server，在云端确认后替换内存中的最后一组问答，并恢复对应的模型和统计。操作不会调用模型或工具。
- 重试尚未回答的问题时保留全部成功历史。重新生成已有回答时，只把问题之前的成功问答和当前问题发给模型，排除旧回答及覆盖它的摘要。继续发送后，前面问题的版本固定。

### 执行历史和统计

- 每个已保存问题都可点「执行历史」查看全部尝试。列表按最近一次在前排列，显示成功、失败或已停止状态、模型、轮次、工具调用次数、Token 用量与耗时。标有「已选用」的回答会进入后续上下文。
- 展开某次执行才读取过程，查看未选中的成功版本时单独读取回答。事件每页 30 条，可继续加载，失败时从当前页重试。已加载的页在当前回答组件内复用。浏览历史不调用工具或模型，不修改回答版本、输入草稿或摘要。
- 保存成功后，`agent_run` 返回 `{answer, saved}`，其中 `saved` 含 `runId, exchangeId, durationMs`。耗时从 Agent 开始运行计至结束，包括工具与摘要请求，排除历史保存耗时。旧数据可能没有耗时，页面会显示「耗时未记录」。
- 实时进度和历史概览共用 [用量格式化](src/state/runMetrics.ts)。只计算实际已上报的 Token，主轮次与摘要请求分开累计。上报不完整时显示覆盖比例，未上报时不使用本地估算值填充。

### Supabase PostgreSQL 会话持久化

登录、刷新和退出由 Vue 的 `api/http/auth.ts` 直接请求 Server。会话操作由 Vue 的 `api/tauri/history.ts` 和 `api/tauri/runs.ts` 调用本机 Rust 命令，Rust 通过 `DatabaseClient` 访问 Server，再由 Server 调用 Supabase。创建会话只分配本地 ID。生成结束后，Rust 在同一把会话锁内完成云端追加和内存提交，页面无需再次上传回答。

本版桌面端需要配套的 [Server 和数据库迁移](../tauri-agent-server/README.md)。登录和历史请求共用 `VITE_API_URL`。桌面端不读取 Supabase 配置，Server 使用调用者 JWT 访问四张启用 RLS 的表。

| 表 | 内容 |
|---|---|
| `agent_sessions` | 所属用户、标题、最近模型、提问数量、版本和摘要 |
| `agent_exchanges` | 用户原文和从 0 开始的提问顺序 |
| `agent_runs` | 实际运行 ID、模型、终态、回答或错误码、时间和用量 |
| `agent_run_events` | 每次运行按序保存的展示事件 |

1. 首次发送在本地创建会话。Rust 分配 `runId`，在 Agent 返回成功、失败或用户停止时通过 [运行接口](src-tauri/src/database/runs.rs) 提交。首次运行失败或取消也会创建云端会话。会话在运行中被销毁、IPC 断开或进程退出时，尚未提交的记录可能丢失。
2. `agent_commit_run` 在同一事务中保存问题、Run 和事件，使用 `expectedRevision` 检测并发修改。Rust 校验回执中的版本、位置及 ID 后推进本地游标。网络请求失败或网关暂时不可用时，桌面端最多原样重发一次写入，模型和工具不重复执行。若仍无法确认保存结果，请重新登录核对云端记录。
3. `agent_list_sessions` 按最近保存时间排序。`agent_load_session` 返回所有问题和对应的执行结果。界面恢复失败原因、取消状态和统计，展开执行历史时再读取中断前的部分文字和工具事件。仅选中的成功回答进入下一次模型请求，摘要的 `covered` 也只计入这些回答。历史回放不会再次调用模型或工具。
4. 展示记录包含各轮可见文字、Token 统计、工具名称、允许展示的参数及执行状态。原始参数分片、预览、工具结果和内部推理协议项不写入展示记录。用户消息和模型回答本身可能包含敏感信息。
5. `session_disconnect` 释放当前窗口的内存状态。`agent_delete_session` 删除所选会话及其摘要，并通过外键级联删除问答。独立 Rust 示例和省略 `sessionId` 的任务不写入云端历史。

### Context 上下文和 Token 用量

Session 保存完整的成功问答。每次发送时，`context/builder.rs` 从最近的问答往前选取能放入预算的连续历史。假设历史还可用 3,500 Token，最近三组从新到旧分别需要 900、1,400 和 1,600 Token，则只回放最近两组。下一次发送会重新选择，省略的消息仍在会话中。

- 默认本地窗口为 65,536 Token，预留输出 8,192，输入预算为 57,344。可用 `ResponsesAdapter::with_context(ContextConfig { window_tokens: 32_768, reserved_output_tokens: 4_096 })` 调整。两个桌面模型共用默认值，主对话的输出预留量只参与本地预算计算。辅助摘要请求会单独限制输出。
- 系统指令、工具定义和当前问题优先占用预算。每次工具执行后，下一轮会把新增的模型协议项与工具结果一起计入，必要时再移除最早的完整问答。如果当前任务本身超预算，返回 `ContextExceeded` 并停止发送后续请求。已执行的工具操作不会回滚。
- `context/token_counter.rs` 使用字符权重估算，另计消息开销和序列化的工具数据。估算与模型分词可能有偏差，尤其是代码、符号和加密内容。
- 回复下方显示这次发送中已完成轮次的服务端用量。展开可查看各轮输入、输出以及本地预估输入与预算。历史重复发送时每轮都计入用量，所以多轮合计可能超过单次请求预算。仅部分轮次有 `usage` 时会标明覆盖范围，全部缺失时显示未上报。
- Rust 的 `ModelTurn` 与 `AgentEvent::RoundCompleted` 提供单轮 `usage` 和 `context`。成功返回的 `AgentResult.usage` 汇总已上报的轮次，配合 `reported_rounds` 和 `rounds` 判断是否完整。统计不包含未完成、拒答或中断的请求。

### 旧问答的滚动摘要

历史可以完整放入窗口时，不发起摘要请求。超出预算后，`context/builder.rs` 选择需要压缩的旧问答，`context/compressor.rs` 把这些历史原文发送到当前选中的模型生成摘要。这会增加请求延迟和 Token 费用。辅助请求使用独立的摘要指令、`stream: false` 和 `store: false`，不提供工具，也不发送当前问题和当前任务的工具记录。输出经校验后作为一条 assistant 历史消息放在近期原文之前。摘要可能遗漏或误述信息，Session 中的原始问答始终保留。

摘要最多占输入预算的八分之一且不超过 1,024 个预估 Token（含提示和消息开销）。余量不足时可以把窗口内较早的问答纳入摘要，保留最近一组能放下的完整问答。长历史优先按问答边界分批，单组过长时按 UTF-8 字符边界拆分。每次发送最多额外请求 4 次摘要，不占用主对话轮次。预算不足、请求失败、拒答、未完成、返回工具调用、空文本或摘要过长时，保留原滑动窗口能容纳的完整问答。手动停止会中止整个任务。

每个桌面会话缓存最近一次完整摘要、模型和覆盖的前缀长度，随成功问答一起保存到 Supabase。同模型且覆盖范围不变时，能放下的摘要直接复用。覆盖范围扩大时只合并原摘要和新增旧问答。切换模型或覆盖范围缩小时重新从原文生成。工具返回后会重新检查预算。摘要与问答分开保存，删除会话时一同清除。独立的 `run_with_history` 调用之间不共享缓存。

回复下方的合计包含已完成主轮次和对应辅助请求已上报的用量。展开可看生成摘要的请求次数和实际输入输出。Rust 的 `AgentResult.summary_usage` 单独累计辅助请求，`AgentResult.usage` 保留主轮次用量。`context.summaryTokens` 是摘要放进主请求占用的预估空间，已包含在 `estimatedInputTokens` 内，不再次累加。主轮次中断或失败时没有 `RoundCompleted`，该轮已产生的摘要费用可能未显示。

### 桌面端调用

1. `Home.vue` 调用 `src/api/tauri/agent.ts` 的 `runAgent(model, message, onProgress, signal, sessionId, retryRunId?)`。每次发送创建独立的 Tauri Channel，调用 `agent_run`。Rust 复用桌面客户端，每次按当前会话组装 `AgentRuntime`。省略 `sessionId` 可运行独立任务。
2. `TauriEventSink` 实现 `AgentEventSink`，把事件按 camelCase 发送给当前窗口。聊天页按 `round` 组织内容，按 `callId` 更新工具状态和参数。工具通过 `Tool::display_arguments` 指定可展示的字段，默认不公开。计算器展示 `operator`、`arg1` 和 `arg2`，文件工具只公开授权的逻辑文件名。原始参数分片、文件正文和工具返回值不会通过工具事件发送，默认日志不记录参数。
3. `runStarted` 表示任务已登记。点击停止或离开页面时，前端通过 `agent_cancel` 传入 `channelId`，Rust 按窗口和通道查找取消令牌。若提前点击停止，前端会在收到登记事件后立即发出取消请求。
4. 成功时前端等待 `runCompleted` 和命令返回的最终答案，用答案校正最后一轮。取消和运行错误分别通过 `runCancelled` 和 `runFailed` 通知，前端仍会等待命令确认写入并返回 `null`。保存失败通过命令错误上报。配置、模型选择或 IPC 错误由命令直接报告。

### 流式事件

每轮从 `RoundStarted` 开始，接收零到多个 `TextDelta`。调用方按 `run_id` 和 `round` 分组、按到达顺序拼接 `content`，保留空格和换行。只有显式处理 `TextDelta` 的接收器才会显示正文。最终以 `AgentResult.answer` 为准，避免将其再次追加到已显示的文字。

工具调用按轮次和 `call_id` 更新同一条记录。模型层的 `ToolCallStarted` 表示开始生成调用，Agent 层的同名事件表示开始执行。

| 模型流或执行阶段 | Agent 事件 | 页面状态 |
|---|---|---|
| `response.output_item.added` 中出现函数调用 | `ToolCallGenerating` | 正在准备 |
| `response.function_call_arguments.delta` | 参数分片仅交给 `ModelEventSink` | 保持正在准备 |
| `response.function_call_arguments.done` 或函数调用的 `response.output_item.done` | `ToolCallReady`，每个调用只通知一次 | 等待执行，显示参数预览 |
| 整轮完成并通过调用校验，开始分发工具 | `ToolCallStarted` | 执行中，使用实际调用参数替换预览 |
| 工具返回结果 | `ToolCallFinished` | 已完成或失败 |

适配器收到并校验 `response.completed` 后，Agent 发出 `RoundCompleted`，其中 `tool_calls` 是本轮请求的工具数量。AgentLoop 只按最终 `ModelTurn.tool_calls` 串行执行工具。服务若省略生成事件，页面会直接显示执行状态。生成期间断流，尚未执行的工具显示“未执行”。手动取消时，未结束的工具显示“已停止”。

### 文件授权

`tools::filesystem::TextReader::new` 和 `TextWriter::new` 分别绑定调用方指定的源文件和目标文件。模型只能使用固定别名 `source.txt` 和 `result.txt`。读写限制为每个文件 64 KiB 的 UTF-8 文本，写入要求目标文件尚不存在。调用方应选择可信的本地路径和已有的目标目录。

Agent 和 ReAct 学习示例共用 `tools::Tool`、`ToolRegistry` 与 `tools::filesystem`。`responses_react` 默认只注册计算器。需要文件工具时，通过 `responses_react_with_tools` 传入已绑定文件的注册表。

## Rust 模型调用

- Rust 入口创建 `Client<OpenAIConfig>`，`llm` 的调用函数接收 `&Client<OpenAIConfig>` 和 `&ApiConfig`。Tauri 应用内的 `response_text` 和 `response_stream` 命令共用一个客户端，命令行示例和 GAIA 各自在一次运行中复用客户端。
- `llm::responses::response_text` 返回文本。`response_with_history` 接收有序的 `Vec<InputItem>`，返回完整 `Response`。多轮调用可通过 `history.extend(response.output.into_iter().map(InputItem::from))` 追加模型输出。
- `llm::responses::response_with_web_search` 在非流式 Responses 请求中启用服务端 `web_search`，返回完整 `Response`，其中包含模型实际发起的搜索及服务端提供的来源。
- `llm::responses::response_with_tools` 执行计算器，并按 `call_id` 回传 `function_call_output`。`llm::responses_structured::response_structured` 通过 `text.format` 指定 JSON Schema，返回 `ActionPlan`。GAIA 使用同样的 Responses 请求格式。
- `llm::responses_stream::response_stream` 读取文字分片和完成事件。Rust 调用方可传入 `CancellationToken` 的克隆，调用 `cancel()` 来中止请求建立或断开正在接收的流，并收到 `ResponseStreamCancelled`。Tauri 通过 `started` 确认请求已登记，通过 `delta` 返回文字分片，以 `done`、`cancelled` 或 `error` 结束。前端可按通道 ID 调用 `cancel_response_stream`。
- 请求使用 `{base_url}/responses`、`store: false`。桌面 App 的提示词由 Rust 作为 `instructions` 发送。SDK 兼容千问返回的空工具用量和仅含搜索计数的工具用量。

## Rust 示例

`src-tauri/examples/` 中的示例直接调用 Rust 函数，无需启动 Tauri 窗口：

- `responses_text.rs`：调用 `response_text`，打印模型返回的原始文字。
- `responses_web_search.rs` 演示联网查询 Rust 最新稳定版，打印回答及服务端返回的搜索来源（如有）。使用支持联网搜索的模型，例如 `qwen3.8-max` 或 `qwen3.8-flash`。模型会自行决定是否发起搜索。详见[百炼联网搜索文档](https://help.aliyun.com/zh/model-studio/web-search/)。
- `responses_with_tools.rs` 演示计算器工具调用。
- `responses_react.rs` 演示多轮工具调用，读取 `translation-source.txt` 并将译文保存到 `src-tauri/target/react-translations/<UUID>/result.txt`。
- `responses_history.rs`：调用 `response_with_history` 连续对话两轮，使用 `InputItem::from` 将第一轮完整输出加入历史，再发送追问。运行：`cargo run --manifest-path src-tauri/Cargo.toml --example responses_history`。
- `responses_structured.rs`：调用 `response_structured`，将 `ActionPlan` 打印为格式化 JSON；模型需支持 JSON Schema 结构化输出。
- `responses_stream.rs`：调用 `response_stream`，分片通过 `responses_stream` target 的 tracing 事件连续输出，不添加日志前缀或额外换行，结束时统一补一个换行。
- `responses_concurrency.rs`：并发调用 `response_stream_with_retry`，通过 tracing 输出各任务的结果和错误。

所有示例使用 `common::init_tracing()` 初始化日志，默认级别为 `INFO`，可通过 `RUST_LOG` 调整；普通回复、结构化 JSON 和流式分片统一使用 tracing 输出。

共享格式化器对 `responses_stream` target 仅输出消息内容，其他 target 保留普通日志格式；每次写入后立即刷新输出缓冲，确保分片及时显示。

在 `src-tauri/.env` 中配置 API 信息。首次使用时可复制 `src-tauri/.env.example` 创建该文件；已有文件直接编辑：

```dotenv
OPENAI_BASE_URL=https://api.openai.com/v1
OPENAI_MODEL=your-model-id
OPENAI_API_KEY=your-api-key
```

千问 AI 平台可将根地址设置为 `https://maas.qianwenaiapi.com/compatible-mode/v1`，模型 ID 填写账号已开通且支持 Responses API 的模型，例如 `qwen3.8-max`。结构化输出还要求模型支持 JSON Schema，具体范围见[千问 Responses API 文档](https://platform.qianwenai.com/docs/api-reference/chat/openai-responses)和[结构化输出文档](https://platform.qianwenai.com/docs/developer-guides/text-generation/structured-output)。

在项目根目录运行：

```powershell
cargo run --manifest-path src-tauri/Cargo.toml --example responses_text
cargo run --manifest-path src-tauri/Cargo.toml --example responses_web_search
cargo run --manifest-path src-tauri/Cargo.toml --example responses_structured
cargo run --manifest-path src-tauri/Cargo.toml --example responses_stream
```

所有示例都从固定的 `src-tauri/.env` 路径读取配置，不依赖当前工作目录；同名进程环境变量优先于文件配置。`OPENAI_MODEL` 必填，`OPENAI_BASE_URL` 默认使用上述地址，无需密钥的本地服务可将 `OPENAI_API_KEY` 留空。`.env` 及其环境变体已被 Git 忽略，`.env.example` 可提交。示例会实际请求配置的模型 API。

可在 `--` 后传入自定义消息；不传消息时使用各示例内的默认提示：

```powershell
cargo run --manifest-path src-tauri/Cargo.toml --example responses_text -- "你好，请介绍一下自己。"
cargo run --manifest-path src-tauri/Cargo.toml --example responses_structured -- "为整理书房制定一个行动计划。"
cargo run --manifest-path src-tauri/Cargo.toml --example responses_stream -- "你好，请介绍一下自己。"
```

## GAIA Level 1 测试

在 `src-tauri/.env` 中配置上述 `OPENAI_*` 变量，并填写已获 GAIA 数据集访问权限的 `HF_TOKEN`。模型需支持 JSON Schema 结构化输出。

```powershell
cargo bench --manifest-path src-tauri/Cargo.toml --bench gaia_level1
# 先评估前 5 题
cargo bench --manifest-path src-tauri/Cargo.toml --bench gaia_level1 -- --limit 5
```

测试读取 GAIA `2023_level1` 的 validation 数据，逐题调用评估函数。开头显示模型和题数，每题只输出一行题号、判定和答案；答错时额外显示参考答案，不可解或调用失败时显示原因。最后汇总正确、答错、不可解、调用失败数量及百分比准确率（分母包含全部测试题）。单题失败会记录并继续。

当前求解器只提供题目文本，不提供浏览、代码执行或附件读取工具；需要这些能力且无法可靠作答时，模型应标记为不可解。测试会实际请求模型 API。

## 构建

```sh
npm run build
npm run tauri build
```

`npm run build` 先由 Vite 生成 Nuxt UI 主题和前端资源，再使用 vue-tsc 检查 Vue 组件和 TypeScript。`npm run tauri build` 构建桌面程序及安装包，输出位于 `src-tauri/target/release/`。

## 目录

- `src/App.vue`：应用外壳和顶层 RouterView，登录状态变化时触发路由跳转。
- `src/router.ts`：Hash 路由、登录守卫和登录后的目标页面。
- `src/state/auth.ts`：共享的内存鉴权状态和登录、退出操作。
- [src/api/http/auth.ts](src/api/http/auth.ts) 负责登录、刷新令牌和携带凭证的 HTTP 请求。
- [src/api/tauri/agent.ts](src/api/tauri/agent.ts) 封装 Agent 运行、取消和 Channel 流式事件。
- [src/api/tauri/history.ts](src/api/tauri/history.ts) 封装历史连接、令牌同步和会话操作。历史读写通过 Tauri 命令交给 Rust，便于与内存会话保持一致。
- `src/pages/`：路由页面。`Home.vue` 为聊天页，`Login.vue` 为登录页。
- `src/main.ts`：Vue 应用入口；全局样式为 `src/styles.css`。
- `src-tauri/src/`：Rust 入口。
- `src-tauri/src/api_config.rs` 负责模型 API 配置和校验。
- [src-tauri/src/database.rs](src-tauri/src/database.rs) 是服务端数据接口的模块入口。`database/client.rs` 管理 HTTP 客户端、账号核对和令牌，`database/models.rs` 定义请求与响应类型，`database/history.rs` 负责会话查询和删除，`database/runs.rs` 负责运行结果提交、选择回答与回执校验。新增业务接口时，可在同目录添加模块并为 `DatabaseClient` 实现对应方法，复用带鉴权的 `get` 和 `request`。
- `src-tauri/src/llm.rs`：LLM 模块入口。
- `src-tauri/src/llm/responses.rs`：Responses 文本、多轮历史和工具调用。
- `src-tauri/src/llm/responses_structured.rs`：结构化输出调用和行动计划解析。
- [commands.rs](src-tauri/src/commands.rs) 声明命令模块。[lib.rs](src-tauri/src/lib.rs) 注册对外的 IPC 命令。
- [commands/agent.rs](src-tauri/src/commands/agent.rs) 执行和取消 Agent 任务，通过 [agent/persistence.rs](src-tauri/src/commands/agent/persistence.rs) 组装运行结果并保存。[agent/events.rs](src-tauri/src/commands/agent/events.rs) 发送实时事件、合并文本并筛选历史展示记录。
- [commands/history.rs](src-tauri/src/commands/history.rs) 处理历史连接、令牌同步和会话的创建、恢复、删除。
- [commands/response.rs](src-tauri/src/commands/response.rs) 提供独立的纯文本请求、流式响应和取消命令。
- [commands/state.rs](src-tauri/src/commands/state.rs) 管理模型配置、窗口登录绑定与会话状态。[commands/streams.rs](src-tauri/src/commands/streams.rs) 按窗口和通道编号登记取消令牌，任务结束或被丢弃时释放登记。
- `src-tauri/tauri.conf.json`：窗口、应用标识和打包配置。

Windows 开发推荐 Node.js 22.19+（满足 UI 框架间接依赖的版本要求），并需要 Rust MSVC 工具链、Visual Studio C++ 构建工具和 WebView2，详见 [Tauri 环境要求](https://v2.tauri.app/start/prerequisites/)。
