# Tauri Agent App

简单的 AI Agent 对话界面，使用 Tauri 2、Vue 3、Nuxt UI 4、Tailwind CSS 4、Vite、TypeScript 和 Rust。

选择已配置的模型后，输入消息并点击“发送”或按 Enter。前端通过 Tauri 的 chat_stream 命令调用 Rust 流式接口，通过 Channel 接收文字分片并实时追加到同一条 AI 回复中。等待首个分片时显示“正在思考…”，流结束后恢复发送状态；中途失败会保留已有回复并显示错误。Shift + Enter 换行，空白消息不会发送。消息仅保留在当前页面中，每次请求只包含本条用户消息。

主页面左侧栏上方预留历史对话区域，暂不实现历史记录；底部为用户栏。点击用户栏，在悬浮菜单中选择“设置”即可进入设置页面。设置页左侧目前仅有“模型配置”菜单，右侧支持添加、修改或删除模型配置，填写配置名称、模型 ID、支持 OpenAI Responses API 的接口根地址和 API Key。无需密钥的本地服务可留空 API Key。

输入区左下角可选择模型。设置页通过“返回对话”回到主页面，当前消息与输入草稿会保留。

页面使用 Vue Router 的 Hash 路由，适配 Tauri 打包后的静态资源加载：`/#/login` 为登录页，`/#/` 为聊天页，`/#/settings` 为设置页。聊天页通过 KeepAlive 缓存，路由前进、后退和进入设置后返回都会保留消息与草稿；退出登录会销毁整个用户工作区。

未登录时访问聊天或设置路由会跳转登录，成功后返回目标页面。刷新或重启应用需要重新登录；登录状态下访问登录路由会返回聊天页。保存或删除模型配置期间会拦截离开设置页的导航，包括浏览器后退；会话失效时仍会跳转登录。

模型配置通过 `tauri-agent-server` 保存到当前账号的 Supabase 数据中。登录后加载配置摘要，发送消息时读取所选配置详情，将 API Key 临时交给 Tauri 的本机模型调用。新增配置和密钥不写入 localStorage；本机仅按用户 ID 保存当前选择的模型 ID，删除当前配置后自动选择首个可用模型。

编辑时 API Key 留空表示保留原密钥，填写新值表示替换；勾选“清除已保存的 API Key”则清空。加载失败可重试，保存或删除失败保留当前数据。旧版本的本地配置保留原样，不自动上传或导入。

## 开发

### 用户登录与 Axum 服务

前端首次打开显示邮箱密码登录页，登录成功后进入对话界面。侧边栏显示当前用户，菜单提供“退出登录”。刷新页面或重启应用后需要重新登录。

`../tauri-agent-server/` 是独立 Git 仓库中的 Axum 服务。密码由 Supabase Auth 存储和验证，`public.users` 仅保存与 `auth.users.id` 关联的用户资料。后端使用 Publishable key 调用 Supabase Auth，并通过 `/auth/v1/user` 验证受保护请求中的 Bearer JWT；用户资料查询也携带该用户的令牌，由 RLS 限制为自己的资料。客户端不能创建资料、读取他人资料或修改邮箱、用户 ID。

先将 `supabase/migrations/20261129055010_create_users.sql` 应用到对应 Supabase 项目（通过 MCP、Supabase CLI 或 SQL Editor）。迁移会创建用户表、RLS 策略和 Auth 用户同步触发器，并补齐已有 Auth 用户的资料。迁移只需执行一次。

模型配置还需要应用 `supabase/migrations/20261203090500_create_model_api_configs.sql`，并在服务端 `.env` 设置 `MODEL_API_KEY_ENCRYPTION_KEY`。该值是 Base64 编码的 32 字节随机主密钥，用于 AES-256-GCM 加密 API Key。生成方式及备份要求见 `../tauri-agent-server/README.md`，不要把主密钥写入前端环境变量。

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

仅在浏览器检查登录页时，可以用 `npm run dev` 代替第二条命令。后端默认监听 `127.0.0.1:3000`，自动读取现有 `src-tauri/.env` 中的 `SUPABASE_URL` 和 `SUPABASE_PUBLISHABLE_KEY`，`../tauri-agent-server/.env` 可覆盖文件配置，同名进程环境变量优先。可参考 `../tauri-agent-server/.env.example` 设置 `SERVER_BIND`、`ALLOWED_ORIGINS`。如需代理，可在启动服务的进程中配置 `HTTPS_PROXY`，并将本地地址加入 `NO_PROXY`。

前端默认连接 `http://127.0.0.1:3000`，可通过项目根目录 `.env` 的 `VITE_API_URL` 指向部署后的服务。远端服务地址必须使用 HTTPS，生产服务应由 HTTPS 反向代理提供 TLS，并把前端实际来源加入后端跨域白名单。当前限流按直连服务器的 socket IP 计数，不信任客户端的转发头；多实例部署需在网关配置共享限流。

接口：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| POST | `/api/auth/login` | JSON `{ "email": "...", "password": "..." }`，返回用户及会话 |
| POST | `/api/auth/refresh` | JSON `{ "refresh_token": "..." }`，轮换会话令牌 |
| GET | `/api/auth/me` | Bearer JWT，返回当前用户资料 |
| POST | `/api/auth/logout` | Bearer JWT，撤销当前会话的刷新令牌 |
| GET | `/api/model-configs` | Bearer JWT，加载配置摘要列表，不含 API Key |
| POST | `/api/model-configs` | Bearer JWT，创建配置并返回摘要 |
| GET | `/api/model-configs/{id}` | Bearer JWT，发送消息前读取完整配置 |
| PATCH | `/api/model-configs/{id}` | Bearer JWT，编辑配置，省略 Key 保留原值，空字符串清空 |
| DELETE | `/api/model-configs/{id}` | Bearer JWT，删除配置 |
| GET | `/health` | 本地服务存活状态 |

Access token 和 refresh token 只保留在前端内存，不写入 localStorage、sessionStorage 或日志。登录页提交后清空密码框；自动刷新采用单一并发请求，防止重复使用轮换令牌。退出后先清除本地状态，再请求远端撤销会话。Supabase 已签发的 JWT 在到期前可能仍然有效，不应把前端登录页作为后端鉴权的替代；新增受保护服务接口时同样需要服务器验证。登录和刷新接口每个来源 IP 每分钟最多 10 次请求，错误密码返回通用信息，认证响应设置 `Cache-Control: no-store`。

模型配置请求复用鉴权客户端：自动附带 Bearer JWT，401 时共享一次令牌刷新并重试；其他失败不会自动重放写请求。退出或切换账号后，旧请求结果会被丢弃，当前对话、草稿和临时密钥随页面销毁。Tauri 仍在本机调用模型服务，配置和密钥从经过鉴权的 Axum 接口读取。

运行鉴权及配置测试：`cargo test --manifest-path ../tauri-agent-server/Cargo.toml` 和 `npm test`。后端测试使用本地模拟 Supabase，不会创建云端用户。`npm run test:e2e` 使用本机 Edge 验证桌面、窄屏登录、云端配置 CRUD、密钥保留/清空、发送前读取详情及退出流程；接口和 Tauri IPC 使用测试替身，不消耗模型额度。其他系统可在 `playwright.config.ts` 中更改浏览器 channel。

可设置 `$env:PLAYWRIGHT_BROWSER = "chrome"` 使用本机 Chrome。也可运行 `npx playwright install chromium --only-shell` 安装配套测试浏览器，再设置 `$env:PLAYWRIGHT_BROWSER = "chromium"` 后运行 `npm run test:e2e`，适用于本机 Edge 无头进程不稳定的环境。

主 UI 框架为 Nuxt UI，使用其 ChatPrompt、DropdownMenu、Select、Avatar、Button、FormField 和 Input 组件。页面布局、间距、颜色和响应式样式使用 Tailwind 工具类；全局主题位于 `src/styles.css`，组件主题配置位于 `vite.config.ts`。Lucide 图标在构建时本地打包。

```sh
npm install
npm run tauri dev
```

仅预览前端：`npm run dev`。实际模型调用需要 Tauri 桌面运行环境。

运行缓存与配置校验测试：`npm test`。

运行 Rust 配置与 SDK 调用测试：`cargo test --manifest-path src-tauri/Cargo.toml`。测试使用本地模拟 API，不消耗模型额度。

## Rust 模型调用

- `api_config::ApiConfig` 包含 `base_url`、`api_key`、`model`，接收前端的 `baseUrl`、`apiKey`、`model`；校验配置后生成 SDK 配置。
- 前端内置系统提示词统一定义在 `src/constants/system-prompt.ts`，发送请求时自动附加，不在界面展示或提供编辑入口。Rust 通过 `ApiConfig.system_prompt` 接收提示词，普通、工具、结构化及流式调用均通过 Responses API 的 `instructions` 发送非空提示词；省略或留空时不传此字段。
- `llm` 调用函数的 `message` 参数统一接受 `&str`：字符串字面量直接传入，已有 `String` 使用 `&message` 借用即可，无需为调用克隆消息。
- 前端可调用的 Tauri 命令统一定义在 `commands.rs`，由 `lib.rs` 集中注册。
- 所有模型请求使用 async-openai 的 Responses API，请求地址为 `{base_url}/responses`，显式设置 `store: false`。API 根地址不应包含 `/responses`；模型服务必须支持此接口。
- 使用 SDK 的 `byot` 接收 JSON，在按 SDK 类型解析前忽略千问返回的空 `tool_usage: {}`，兼容 async-openai 0.43 对该字段的必填子字段要求。普通响应和流式事件中的响应均作相同处理，其余字段继续严格解析。
- `llm::complete::chat_complete(config, message)` 返回 `anyhow::Result<String>`，通过 `input` 发送当前用户文字，关闭流式返回并汇总 `output` 中的文本，由 `commands::chat_complete` 调用。失败或未完成的响应返回错误。
- `llm::complete::chat(config, messages)` 接收 `Vec<async_openai::types::responses::InputItem>`，按原顺序发送多轮历史，返回 `anyhow::Result<Response>`，保留完整输出项和响应元数据；失败或未完成的响应返回错误。调用方使用 `history.extend(response.output.into_iter().map(InputItem::from))` 追加模型输出，再追加新的用户消息；需要文字时使用 `response.output_text()`。请求包含加密推理内容，便于在 `store: false` 时回传推理项。
- `llm::complete::chat_complete_with_tools(config, message, tools)` 使用 Responses 格式的函数工具；执行计算器后，将模型输出和对应 `call_id` 的 `function_call_output` 一同回传，支持同一轮的多个函数调用，不依赖服务端存储会话。
- `llm::structured::chat_complete_structured(config, message)` 使用 `text.format` 中的 JSON Schema 约束模型输出，返回 `anyhow::Result<ActionPlan>`；GAIA 求解也使用同一接口。
- `commands::chat_stream` 调用 `llm::stream::chat_stream`，将 `response.output_text.delta` 转为 Tauri Channel 的 `delta`，收到 `response.completed` 后发送 `done`。失败、截断、拒答及缺少完成事件的响应发送 `error`；120 秒超时覆盖请求建立和完整响应流。
- 异步任务运行在 Tauri 的 Tokio 运行时上；请求超时为 120 秒。
- 日志使用 tracing 与 tracing-subscriber，默认只记录本应用的调用状态，可通过 RUST_LOG 调整级别。应用日志不记录 API Key、请求正文或回复正文。

## Rust 示例

`src-tauri/examples/` 中的示例直接调用 Rust 函数，无需启动 Tauri 窗口：

- `chat_complete.rs`：调用 `chat_complete`，打印模型返回的原始文字。
- `chat.rs`：调用 `chat` 连续对话两轮，使用 `InputItem::from` 将第一轮完整输出加入历史，再发送追问。运行：`cargo run --manifest-path src-tauri/Cargo.toml --example chat`。
- `chat_complete_structured.rs`：调用 `chat_complete_structured`，将 `ActionPlan` 打印为格式化 JSON；模型需支持 JSON Schema 结构化输出。
- `chat_stream.rs`：调用 `chat_stream`，分片通过 `chat_stream` target 的 tracing 事件连续输出，不添加日志前缀或额外换行，结束时统一补一个换行。
- `chat_concurrency.rs`：并发调用 `chat_stream_with_retry`，通过 tracing 输出各任务的结果和错误。

所有示例使用 `common::init_tracing()` 初始化日志，默认级别为 `INFO`，可通过 `RUST_LOG` 调整；普通回复、结构化 JSON 和流式分片统一使用 tracing 输出。

共享格式化器对 `chat_stream` target 仅输出消息内容，其他 target 保留普通日志格式；每次写入后立即刷新输出缓冲，确保分片及时显示。

在 `src-tauri/.env` 中配置 API 信息。首次使用时可复制 `src-tauri/.env.example` 创建该文件；已有文件直接编辑：

```dotenv
OPENAI_BASE_URL=https://api.openai.com/v1
OPENAI_MODEL=your-model-id
OPENAI_API_KEY=your-api-key
```

千问 AI 平台可将根地址设置为 `https://maas.qianwenaiapi.com/compatible-mode/v1`，模型 ID 填写账号已开通且支持 Responses API 的模型，例如 `qwen3.8-max`。已有模型配置也应检查根地址和模型兼容性。结构化输出还要求模型支持 JSON Schema，具体范围见[千问 Responses API 文档](https://platform.qianwenai.com/docs/api-reference/chat/openai-responses)和[结构化输出文档](https://platform.qianwenai.com/docs/developer-guides/text-generation/structured-output)。

在项目根目录运行：

```powershell
cargo run --manifest-path src-tauri/Cargo.toml --example chat_complete
cargo run --manifest-path src-tauri/Cargo.toml --example chat_complete_structured
cargo run --manifest-path src-tauri/Cargo.toml --example chat_stream
```

所有示例都从固定的 `src-tauri/.env` 路径读取配置，不依赖当前工作目录；同名进程环境变量优先于文件配置。`OPENAI_MODEL` 必填，`OPENAI_BASE_URL` 默认使用上述地址，无需密钥的本地服务可将 `OPENAI_API_KEY` 留空。`.env` 及其环境变体已被 Git 忽略，`.env.example` 可提交。示例会实际请求配置的模型 API。

可在 `--` 后传入自定义消息；不传消息时使用各示例内的默认提示：

```powershell
cargo run --manifest-path src-tauri/Cargo.toml --example chat_complete -- "你好，请介绍一下自己。"
cargo run --manifest-path src-tauri/Cargo.toml --example chat_complete_structured -- "为整理书房制定一个行动计划。"
cargo run --manifest-path src-tauri/Cargo.toml --example chat_stream -- "你好，请介绍一下自己。"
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
- `src/state/workspace.ts`：当前用户工作区的模型列表、选择状态和加载操作。
- `src/api/`：统一管理接口请求；`auth.ts` 封装登录服务 HTTP 请求，`chat-stream.ts` 封装 Tauri 流式模型调用。页面通过这里的模块调用接口。
- `src/pages/`：路由页面；`Workspace.vue` 提供共享状态并缓存聊天页，`Home.vue` 为聊天页，`Login.vue` 为登录页，`Settings.vue` 为设置页。
- `src/components/chat/`：对话类组件，目前包含模型选择器 `ModelSelector.vue`。
- `src/components/settings/`：设置类组件，目前包含模型配置表单 `ModelSettingsForm.vue`。
- `src/utils/model-settings.ts`：模型配置校验和按用户保存本机模型选择。
- `src/api/model-configs.ts`：模型配置接口客户端，区分配置摘要和含密钥的详情。
- `src/constants/system-prompt.ts`：内置系统提示词。
- `src/main.ts`：Vue 应用入口；全局样式为 `src/styles.css`。
- `src-tauri/src/`：Rust 入口。
- `src-tauri/src/api_config.rs`：API 配置结构体和配置校验。
- `src-tauri/src/llm.rs`：LLM 模块入口。
- `src-tauri/src/llm/complete.rs`：SDK 单次对话调用和异步命令。
- `src-tauri/src/llm/structured.rs`：结构化输出调用和行动计划解析。
- `src-tauri/src/commands.rs`：前端调用的 Tauri 命令、返回值适配及 Channel 消息。
- `src-tauri/tauri.conf.json`：窗口、应用标识和打包配置。

Windows 开发推荐 Node.js 22.19+（满足 UI 框架间接依赖的版本要求），并需要 Rust MSVC 工具链、Visual Studio C++ 构建工具和 WebView2，详见 [Tauri 环境要求](https://v2.tauri.app/start/prerequisites/)。
