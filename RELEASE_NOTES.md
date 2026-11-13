# NovCode initial source release

本版本提供 Fleet 风格工作台、多实例工具面板、项目工具链设置、简洁 Run 配置入口、调试控制台、文本比较与独立字体设置。

## 下载

- Windows x64：`windows-x64-setup.exe` 为安装包；`win32-amd64.zip` 为完整便携包。
- Apple Silicon Mac：选择 `macos-arm64.dmg`。
- Intel Mac：选择 `macos-x64.dmg`。
- 每个附件提供 SHA-256 校验文件，包内 `SOURCE.txt` 和 `novcode-build.json` 记录对应源码提交。

Windows 包尚无发布者证书；macOS 包使用 ad-hoc 签名，未经过 Apple 公证。macOS 包完成原生编译、签名结构及 DMG 校验；跨版本 GUI、输入法和 DPI 的全面实机验收尚未完成。

JDK、Maven、Node.js、Python、Go 及项目依赖由使用者安装，语言服务／调试器按需下载。Preview 当前支持 Markdown，Docker 面板需要本机 Docker CLI 与引擎。默认不包含 AI 和云协作等可选功能。

安装及源码运行、打包命令见 [README](https://github.com/itrunswap/novcode#readme)，详细配置见 [使用说明](https://github.com/itrunswap/novcode/blob/main/docs/novcode/USER_GUIDE.zh-CN.md)。
