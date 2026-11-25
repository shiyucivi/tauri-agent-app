# Tauri Agent App

空白 Tauri 2 桌面项目，使用 Vite、TypeScript 和 Rust。启动后显示 800 × 600 的白色空窗口。

## 开发

```sh
npm install
npm run tauri dev
```

仅启动前端：`npm run dev`。

## 构建

```sh
npm run build
npm run tauri build
```

`npm run build` 检查 TypeScript 并构建前端。`npm run tauri build` 构建桌面程序及安装包，输出位于 `src-tauri/target/release/`。

## 目录

- `src/`：前端入口和样式；页面入口为 `index.html`。
- `src-tauri/src/`：Rust 入口。
- `src-tauri/tauri.conf.json`：窗口、应用标识和打包配置。

Windows 开发需要 Node.js 22.12+、Rust MSVC 工具链、Visual Studio C++ 构建工具和 WebView2，详见 [Tauri 环境要求](https://v2.tauri.app/start/prerequisites/)。
