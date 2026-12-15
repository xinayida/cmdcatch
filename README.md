# CmdCatch（命令捕手）

自动捕获 AI Agent 回复中的命令行指令、按项目归类存储，并支持通过全局快捷键或系统菜单栏一键呼出、进入对应工程目录并填充/执行终端命令。

> 第一期支持 **macOS + Antigravity**；架构已预留 `AgentAdapter` 与终端启动器扩展点，便于后续扩展到 Claude Code / Cursor / Gemini CLI 与 Windows 平台。

## 目录结构

```text
cmdcatch/
├── crates/
│   ├── core/        # 共享核心库：SQLite(WAL)、Transcript 增量解析、代码块切分、安全检测、Antigravity 适配器、macOS 终端启动器
│   └── hook-cli/    # cmdcatch-hook 零依赖原生二进制，供 Antigravity Stop Hook 调用
└── apps/
    └── desktop/     # Tauri v2 (Rust + React/TypeScript) macOS 菜单栏与全局快捷键浮窗应用
```

## 核心交互

* **全局快捷键**（默认 `⌃⌘K`，即 `Control+Command+K`）：呼出居中 Spotlight 风格指令面板，支持模糊搜索、项目筛选、置顶收藏、编辑备注、删除。
* **系统菜单栏图标**：点击弹出原生精简菜单，按最近活跃项目快速选择指令，或打开主面板/偏好设置。
* **终端执行与安全降级**：
  * **默认（点击 / `Enter`）**：打开终端并 `cd` 到工程目录（未归类则直接打开），将命令**预填充到输入框不回车**。
  * **`⌘ + Enter`**：打开终端并**立即执行**；若命中高危命令（如 `rm -rf`、`git push -f`、`sudo` 等）或包含占位符（如 `<branch-name>`、`YOUR_API_KEY`），自动降级为仅预填充不回车。

## macOS 本地开发与构建

```bash
# 1. 安装前端依赖
pnpm --dir apps/desktop install

# 2. 运行 Rust 核心与 Hook CLI 测试
cargo test -p cmdcatch-core -p cmdcatch-hook

# 3. 先编译 hook 二进制，再启动桌面端开发模式
cargo build -p cmdcatch-hook
pnpm --dir apps/desktop tauri dev

# 4. 打包 macOS 正式版
cargo build --release -p cmdcatch-hook
pnpm --dir apps/desktop tauri build
```

首次启动桌面端后，在顶部提示条或「偏好设置 → Agent Hook 插件管理」点击 **一键安装 Hook**，会自动写入 `~/.gemini/config/plugins/cmdcatch/`（`plugin.json` 与 `hooks.json`）。
