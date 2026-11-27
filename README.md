# Tauri Agent App

简单的 AI Agent 对话界面，使用 Tauri 2、Vue 3、Nuxt UI 4、Tailwind CSS 4、Vite、TypeScript 和 Rust。

选择已配置的模型后，输入消息并点击“发送”或按 Enter。前端通过 Tauri 的 complete 命令将配置与本条消息交给 Rust，由 async-openai SDK 完成调用并一次性返回文字。Shift + Enter 换行，空白消息不会发送。消息仅保留在当前页面中，每次请求只包含本条用户消息。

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
- `complete::complete(config, message)` 是异步 Tauri 命令，使用 async-openai 的 Chat Completions 接口，只发送一条 user 消息，明确关闭流式返回，返回完整文字。
- 异步任务运行在 Tauri 的 Tokio 运行时上；请求超时为 120 秒。
- 日志使用 tracing 与 tracing-subscriber，默认只记录本应用的调用状态，可通过 RUST_LOG 调整级别。应用日志不记录 API Key、请求正文或回复正文。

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
- `src-tauri/src/complete.rs`：SDK 单次对话调用和异步命令。
- `src-tauri/tauri.conf.json`：窗口、应用标识和打包配置。

Windows 开发推荐 Node.js 22.19+（满足 UI 框架间接依赖的版本要求），并需要 Rust MSVC 工具链、Visual Studio C++ 构建工具和 WebView2，详见 [Tauri 环境要求](https://v2.tauri.app/start/prerequisites/)。
