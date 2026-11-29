# Tauri Agent App

简单的 AI Agent 对话界面，使用 Tauri 2、Vue 3、Nuxt UI 4、Tailwind CSS 4、Vite、TypeScript 和 Rust。

选择已配置的模型后，输入消息并点击“发送”或按 Enter。前端通过 Tauri 的 chat_stream 命令调用 Rust 流式接口，通过 Channel 接收文字分片并实时追加到同一条 AI 回复中。等待首个分片时显示“正在思考…”，流结束后恢复发送状态；中途失败会保留已有回复并显示错误。Shift + Enter 换行，空白消息不会发送。消息仅保留在当前页面中，每次请求只包含本条用户消息。

主页面左侧栏上方预留历史对话区域，暂不实现历史记录；底部为用户栏。点击用户栏，在悬浮菜单中选择“设置”即可进入设置页面。设置页左侧目前仅有“模型配置”菜单，右侧支持添加、修改或删除模型配置，填写配置名称、模型 ID、OpenAI 兼容 API 根地址和 API Key。无需密钥的本地服务可留空 API Key。

输入区左下角可选择模型。设置页通过“返回对话”回到主页面，当前消息与输入草稿会保留。

模型配置及当前选择使用 localStorage 保存在此设备，刷新或重启后恢复。API Key 在界面中遮蔽显示，但在本地缓存中以明文保存；清除应用缓存会移除配置。开发页面与打包应用使用各自的本地缓存。

## 开发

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
- 前端内置系统提示词统一定义在 `src/system-prompt.ts`，发送请求时自动附加，不在界面展示或提供编辑入口。Rust 通过 `ApiConfig.system_prompt` 接收提示词，普通、结构化及流式调用均在 user 消息前发送非空的 system 消息；省略或留空时兼容原有行为。
- `llm` 调用函数的 `message` 参数统一接受 `&str`：字符串字面量直接传入，已有 `String` 使用 `&message` 借用即可，无需为调用克隆消息。
- 前端可调用的 Tauri 命令统一定义在 `commands.rs`，由 `lib.rs` 集中注册。
- `llm::complete::chat_complete(config, message)` 返回 `anyhow::Result<String>`，使用 async-openai 的 Chat Completions 接口，只发送一条 user 消息，明确关闭流式返回，返回完整文字，由 `commands::chat_complete` 调用。
- `llm::structured::chat_complete_structured(config, message)` 使用 JSON Schema 约束模型输出，返回 `anyhow::Result<ActionPlan>`。
- `commands::chat_stream` 调用 `llm::stream::chat_stream`，通过 Tauri Channel 发送 `delta`、`done` 或 `error` 消息；120 秒超时覆盖请求建立和完整响应流。
- 异步任务运行在 Tauri 的 Tokio 运行时上；请求超时为 120 秒。
- 日志使用 tracing 与 tracing-subscriber，默认只记录本应用的调用状态，可通过 RUST_LOG 调整级别。应用日志不记录 API Key、请求正文或回复正文。

## Rust 示例

`src-tauri/examples/` 中的示例直接调用 Rust 函数，无需启动 Tauri 窗口：

- `chat_complete.rs`：调用 `chat_complete`，打印模型返回的原始文字。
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

## 构建

```sh
npm run build
npm run tauri build
```

`npm run build` 先由 Vite 生成 Nuxt UI 主题和前端资源，再使用 vue-tsc 检查 Vue 组件和 TypeScript。`npm run tauri build` 构建桌面程序及安装包，输出位于 `src-tauri/target/release/`。

## 目录

- `src/App.vue`：对话界面及消息交互。
- `src/components/`：模型选择和模型配置组件。
- `src/components/SettingsPage.vue`：设置页面及左侧功能菜单。
- `src/model-settings.ts`：模型配置校验和本地缓存读写。
- `src/main.ts`：Vue 应用入口；全局样式为 `src/styles.css`。
- `src-tauri/src/`：Rust 入口。
- `src-tauri/src/api_config.rs`：API 配置结构体和配置校验。
- `src-tauri/src/llm.rs`：LLM 模块入口。
- `src-tauri/src/llm/complete.rs`：SDK 单次对话调用和异步命令。
- `src-tauri/src/llm/structured.rs`：结构化输出调用和行动计划解析。
- `src-tauri/src/commands.rs`：前端调用的 Tauri 命令、返回值适配及 Channel 消息。
- `src-tauri/tauri.conf.json`：窗口、应用标识和打包配置。

Windows 开发推荐 Node.js 22.19+（满足 UI 框架间接依赖的版本要求），并需要 Rust MSVC 工具链、Visual Studio C++ 构建工具和 WebView2，详见 [Tauri 环境要求](https://v2.tauri.app/start/prerequisites/)。
