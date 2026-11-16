# NovCode 1.27.1

本版本更新 Fleet 风格工作台、Java 启动流程、调试控制台与本地环境设置。

## 本次更新

- Java：自动识别启动类与所属 Maven 模块；运行前准备所需模块，防止在聚合 POM 上直接执行 Spring Boot；Windows 行号旁运行入口使用本机 Shell。
- Run：可视化编辑启动类、应用模块、参数、环境变量及启动前步骤；运行实例行直接提供重启和停止按钮，避免重复触发生成多个终端。
- Debug：程序输出整合到 Console，减少重复的终端分栏；保留断点、调用栈、变量及表达式控制台。
- 工具面板：修复多个终端实例的打开和关闭、工具切换、拖动分隔线及调试布局恢复。
- Preview：按需创建内嵌网页预览，支持多个实例；Markdown Preview 独立提供。
- 控制台：保留 ANSI 颜色，并支持日志级别颜色及独立的运行／调试字体。
- 设置：提供本机终端选择、自定义终端与工作目录选择；内置 JetBrains Mono 和 Inter，字体选择使用紧凑的单行列表。

## 下载

- Windows x64：`windows-x64-setup.exe` 为安装包；`win32-amd64.zip` 为完整便携包。
- Apple Silicon Mac：选择 `macos-arm64.dmg`。
- Intel Mac：选择 `macos-x64.dmg`。
- 每个附件提供 SHA-256 校验文件，包内 `SOURCE.txt` 和 `novcode-build.json` 记录对应源码提交。

Windows 包尚无发布者证书；macOS 包使用 ad-hoc 签名，未经过 Apple 公证。macOS 发布流程包含原生编译、签名结构及 DMG 校验；跨版本 GUI、输入法和 DPI 的全面实机验收尚未完成。各平台是否已提供，以本条 Release 实际附件为准。

JDK、Maven、Node.js、Python、Go 及项目依赖由使用者安装，语言服务／调试器按需下载。Windows 网页预览需要 WebView2 Runtime，macOS 使用 WKWebView；Docker 面板需要本机 Docker CLI 与引擎。默认不包含 AI 和云协作等可选功能。

安装及源码运行、打包命令见 [README](https://github.com/itrunswap/novcode#readme)，详细配置见 [使用说明](https://github.com/itrunswap/novcode/blob/main/docs/novcode/USER_GUIDE.zh-CN.md)。
