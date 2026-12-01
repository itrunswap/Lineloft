# NovCode 1.27.6

本版更新 Fleet 工作台的文件树、运行配置、工具面板和主题，并为 Maven 项目提供同步入口。

## 本次更新

- **Files** 目录展开和收起带有轻量动效。拖窄侧栏或横向滚动时，Git 标记固定在右侧。顶部的错误与警告汇总已移除，点击文件或折叠目录上的诊断标记可查看该位置的问题。
- **Smart Mode** 可以按项目启停。闪电菜单显示 Maven 工程和同步状态，支持手动刷新和重试。保存 `pom.xml` 后可以自动同步，多模块工程按父工程归组。
- **Run** 在任务未指定 shell 时，按项目、全局和系统默认的顺序选择终端。修改运行配置后，**Recent** 会使用最新保存的命令、参数和工作目录。打开 Java 启动类时，Run 菜单可以列出该文件可运行的入口。
- **终端与 Run 输出** 使用更短的标签，悬浮可查看完整命令和工作目录。终端标签可重命名，运行配置也可以自定义 **Tab title**。
- **工具面板** 支持从标签右键菜单批量关闭或拆分。编辑器标签的 **Close Saved** 关闭已保存的标签。
- **外观** 优化内置主题的语法与选区对比度，主题选择器增加 **Follow System**。字体设置显示终端和运行控制台的字体来源。

## 下载

- Windows x64：`windows-x64-setup.exe` 为安装包；`win32-amd64.zip` 为完整便携包。
- Apple Silicon Mac：选择 `macos-arm64.dmg`。
- Intel Mac：选择 `macos-x64.dmg`。
- 每个附件提供 SHA-256 校验文件，包内 `SOURCE.txt` 和 `novcode-build.json` 记录对应源码提交。

Windows 包尚无发布者证书；macOS 包使用 ad-hoc 签名，未经过 Apple 公证。macOS 发布流程包含原生编译、签名结构及 DMG 校验；跨版本 GUI、输入法和 DPI 的全面实机验收尚未完成。各平台是否已提供，以本条 Release 实际附件为准。

JDK、Maven、Node.js、Python、Go 及项目依赖由使用者安装，语言服务／调试器按需下载。Windows 网页预览需要 WebView2 Runtime，macOS 使用 WKWebView；Docker 面板需要本机 Docker CLI 与引擎。默认不包含 AI 和云协作等可选功能。

安装及源码运行、打包命令见 [README](https://github.com/itrunswap/novcode#readme)，详细配置见 [使用说明](https://github.com/itrunswap/novcode/blob/main/docs/novcode/USER_GUIDE.zh-CN.md)。
