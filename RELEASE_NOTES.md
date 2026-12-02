# NovCode 1.27.10

本版提供简体中文界面。点击右上角齿轮，选择 **Display Language… → 简体中文**。也可以在 **Settings → Global → General → Display Language** 调整。

## 本次更新

- **全局界面语言** 支持简体中文、English 和跟随系统，默认使用英文。切换立即应用到所有窗口，启动时恢复上次选择。
- **中文工作台** 覆盖设置、首次使用指引、文件树、编辑器菜单、运行与调试、智能模式、项目和工作树选择，以及常用 Git 操作。项目名、分支名、命令和第三方日志保留原文。
- **中英文搜索** 在命令面板可用 `中文` 或 `English` 找到切换语言的操作，也可在设置中搜索中英文名称或配置键 `ui_language`。
- [GPUI] 内置简体中文翻译目录，支持离线切换，并保留 macOS 原生菜单的系统角色与动作绑定。
- **帮助文档** Help 菜单、搜索结果的编辑提示和 CLI 远程连接错误均链接到 NovCode 使用手册。
- **终端任务** 在 macOS 和 Linux 上，收到进程被信号终止的退出状态时，任务会标记为已结束并显示信号信息。
- **工作台默认设置** 统一默认主题、字体和布局来源。Classic 预设适用于使用 Classic 的窗口，显式用户配置优先。
- **语言服务** Java 和 Vue 扩展按兼容范围应用托管策略。遇到不兼容版本时，Smart Mode 显示原因。锁定的 JDTLS 支持本地 JDK 21。
- **默认构建** AI、协作和开发容器等功能按编译选项启用。网页预览按可见状态调整 Linux 事件轮询，并在 Wayland 上提供外部浏览器入口。

## 下载

- Windows x64 安装包以 `windows-x64-setup.exe` 结尾，便携包以 `win32-amd64.zip` 结尾。
- Apple Silicon Mac 使用 `macos-arm64.dmg`。
- Intel Mac 使用 `macos-x64.dmg`。
- 每个附件提供 SHA-256 校验文件，包内 `SOURCE.txt` 和 `novcode-build.json` 记录对应源码提交。

Windows 包尚无发布者证书；macOS 包使用 ad-hoc 签名，未经过 Apple 公证。macOS 发布流程包含原生编译、签名结构及 DMG 校验；跨版本 GUI、输入法和 DPI 的全面实机验收尚未完成。各平台是否已提供，以本条 Release 实际附件为准。

JDK、Maven、Node.js、Python、Go 及项目依赖由使用者安装，语言服务／调试器按需下载。Windows 网页预览需要 WebView2 Runtime，macOS 使用 WKWebView；Docker 面板需要本机 Docker CLI 与引擎。默认不包含 AI 和云协作等可选功能。

安装及源码运行、打包命令见 [README](https://github.com/itrunswap/novcode#readme)，详细配置见 [使用说明](https://github.com/itrunswap/novcode/blob/main/docs/novcode/USER_GUIDE.zh-CN.md)。
