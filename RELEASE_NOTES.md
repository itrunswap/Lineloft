# NovCode 1.27.5

本版更新 Fleet 工作台的可读性、字体设置和语言服务资源管理。

## 本次更新

- 改大 Fleet 界面字号时，文件树、面板标签、标题栏按钮和字体列表的行高与点击区域随之调整。
- Appearance 集中提供界面、编辑器、运行与调试控制台、终端四类字体。字体列表可输入名称前缀定位，重复首字母可轮换匹配项。Page Up 和 Page Down 按当前可见行数翻页，Home 和 End 跳到首尾。缺少已配置的字体时会提示。
- 内置 NovCode Islands Dark / Light、IDEA Dark / Light 和 Darcula 五套主题。文件树保留 Git 状态颜色，面板标签和编辑器选区随焦点变化。旧主题名称与用户显式覆盖的标签颜色继续生效。
- 调整了常用语法、语义标记在当前行、搜索命中、选区与调试行上的对比度。
- 内嵌网页预览遵循浏览器的默认页面配色。普通 HTML 页面使用清晰可读的底色，网页自定义的背景和文字颜色继续生效。
- 语言服务超过内存预算时优先回收已空闲的服务。已打开文档、正在处理的请求、固定服务和活动租约继续受到保护。
- 语言服务从崩溃中恢复后，可以反复开关智能模式。正常启动不会消耗崩溃重试次数，连续崩溃仍有三次自动重试上限。
- 发布前校验源码提交、构建记录与包校验和，并等待对应提交通过 Rust 和打包回归测试。

## 下载

- Windows x64：`windows-x64-setup.exe` 为安装包；`win32-amd64.zip` 为完整便携包。
- Apple Silicon Mac：选择 `macos-arm64.dmg`。
- Intel Mac：选择 `macos-x64.dmg`。
- 每个附件提供 SHA-256 校验文件，包内 `SOURCE.txt` 和 `novcode-build.json` 记录对应源码提交。

Windows 包尚无发布者证书；macOS 包使用 ad-hoc 签名，未经过 Apple 公证。macOS 发布流程包含原生编译、签名结构及 DMG 校验；跨版本 GUI、输入法和 DPI 的全面实机验收尚未完成。各平台是否已提供，以本条 Release 实际附件为准。

JDK、Maven、Node.js、Python、Go 及项目依赖由使用者安装，语言服务／调试器按需下载。Windows 网页预览需要 WebView2 Runtime，macOS 使用 WKWebView；Docker 面板需要本机 Docker CLI 与引擎。默认不包含 AI 和云协作等可选功能。

安装及源码运行、打包命令见 [README](https://github.com/itrunswap/novcode#readme)，详细配置见 [使用说明](https://github.com/itrunswap/novcode/blob/main/docs/novcode/USER_GUIDE.zh-CN.md)。
