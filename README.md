# Lineloft

Lineloft（行间）是一款使用 Rust 和 GPUI 开发的开源代码编辑器。它提供 Fleet 风格和经典工作台，支持 Java、TypeScript、Vue、Go、Python 等语言。项目设置、运行任务和调试配置存放在 `.lineloft` 目录。

![Lineloft 黑柠应用图标](assets/images/lineloft_badge.png)

**[下载 Windows / macOS 安装包](https://github.com/itrunswap/Lineloft/releases)** · [项目与运行配置](docs/src/lineloft-project-environments.md) · [完整使用说明](docs/lineloft/USER_GUIDE.zh-CN.md)

**1.27.12** 更新为 Lineloft 黑柠标志。点击右上角齿轮的 **Display Language…（界面语言…）**，可在弹窗中选择 **简体中文**、**English** 或 **跟随系统**，选择后立即应用到所有窗口。中英文资源随程序内置，离线可用。[发布说明](RELEASE_NOTES.md)

## 下载与安装

在 Releases 中选择对应平台的附件，不要把 GitHub 自动生成的 `Source code.zip` 当成安装包。

| 平台                | 文件                      | 使用方式                                                     |
| ------------------- | ------------------------- | ------------------------------------------------------------ |
| Windows 10/11 x64   | `*-windows-x64-setup.exe` | 双击安装，无需管理员权限；从开始菜单启动 Lineloft。          |
| Windows 便携版      | `*-win32-amd64.zip`       | 完整解压后运行 `Lineloft/Lineloft.exe`，不要只复制单个 EXE。 |
| macOS Apple Silicon | `*-macos-arm64.dmg`       | 打开 DMG，将 Lineloft 拖入 Applications。                    |
| macOS Intel         | `*-macos-x64.dmg`         | 打开 DMG，将 Lineloft 拖入 Applications。                    |

macOS 最低部署版本为 12.0。每个附件有对应的 `.sha256` 校验文件。Windows 尚无发布者签名；macOS 使用 ad-hoc 签名，尚未通过 Apple Developer ID 签名与公证，首次启动可能被系统拦截。确认来源后可按系统提供的“仍要打开”流程操作；不要关闭整个系统的安全保护。

语言服务及调试器会按需下载；JDK、Maven、Node.js、Python、Go 和项目依赖需要根据项目安装。下载完成、语言服务启动和项目导入是不同阶段，可在闪电菜单查看状态。

全新配置默认使用 Fleet 工作台。打开 **Settings → Appearance → Workbench**，选择 **Classic** 并重启即可切换布局。在 Theme 中可以选择 **Lineloft Islands Dark / Light**、**IDEA Dark / Light** 或 **Darcula**。在 Appearance 中可以分别调整界面、编辑器、运行与调试控制台、终端的字体。Fleet 界面字号默认 13 个逻辑像素。

## 已实现的功能

- Fleet / Classic 工作台切换；左右下工具面板、多个工具实例、拖动收起、单行工具标签。
- 文件树、搜索、Git、历史、符号、断点、终端、Debug、Debugger Console。
- 自动识别项目与运行目标，手动编辑运行配置，运行实例切换、停止和重启。
- 全局与当前项目的工具链设置；JDK、Maven、Node、Python、Go 的环境发现与选择。
- 文本比较、按需加载的内嵌网页 Preview、Markdown Preview、Docker CLI 容器视图及构建根视图。
- 界面、编辑器、终端、运行／调试控制台的独立字体设置。

网页 Preview 在输入网址并加载后才启动浏览器组件；支持多个独立页面，关闭标签释放对应视图。Windows 需要 WebView2 Runtime，macOS 使用 WKWebView，Linux 使用 WebKitGTK 4.1（目前支持 X11，原生 Wayland 可使用外部浏览器）。Markdown 文件使用单独的 Markdown Preview。Docker 需要本机 Docker CLI 和可用引擎；Solution 显示识别出的构建根，不是 IntelliJ 项目模型。语言导航和调试能力取决于对应语言服务／调试适配器。500 MB 是优化目标，不是所有项目和语言服务组合的内存保证。

## Troubleshooting

- 启动提示软件渲染时，Windows 检查 DirectX 显卡驱动，Linux 检查可用的 Vulkan 设备。若在远程桌面或虚拟机中运行，请检查该会话是否可访问 GPU。
- Linux 无法启动文件监视时，运行 `sysctl fs.inotify.max_user_instances fs.inotify.max_user_watches` 查看系统限制。可以先关闭闲置工作区，释放监视实例。
- Windows 在网络共享或 WSL 路径上出现文件监视错误时，用本机磁盘上的项目复核。WSL 项目可通过 Lineloft 的 WSL 远程入口打开。

## 从源码运行

仓库根目录直接包含 `Cargo.toml`、`crates/`、`assets/` 和 `script/`，不需要再进入 `app/`。首次构建需要联网获取锁定的依赖。

```sh
git clone https://github.com/itrunswap/Lineloft.git lineloft
cd lineloft
```

### Windows CMD

安装 Python 3.12+、Git、Rustup，以及 Visual Studio 2022 Build Tools 的“使用 C++ 的桌面开发”和 Windows SDK。仓库的 `rust-toolchain.toml` 固定 Rust 版本；构建脚本自动发现 MSVC，并校验下载的 CMake、ConPTY 和许可证工具。

```bat
python script\lineloft\develop.py doctor
build-lineloft.cmd --jobs 2
start-lineloft.cmd
```

打开指定项目：

```bat
start-lineloft.cmd -- "E:\projects\demo"
```

开发版与日常安装版的数据隔离：开发版使用仓库 `.dev-data/dev`，Release 启动脚本使用 `.dev-data/release`。运行已打包的 Lineloft 则使用正常的用户配置位置。

### macOS

安装完整 Xcode（包含 Metal 工具链）、Python 3.12+、Rustup、CMake 与 Protobuf。只有 Command Line Tools 可能缺少 Metal 编译器。

```sh
brew install python@3.13 cmake protobuf
xcrun --sdk macosx --find metal
python3 script/lineloft/develop.py doctor
python3 script/lineloft/develop.py build --jobs 2
python3 script/lineloft/develop.py run -- /path/to/project
```

### Linux

```sh
./script/linux
python3 script/lineloft/develop.py build --jobs 2
python3 script/lineloft/develop.py run
```

Ubuntu CI 包含 Linux 原生编译检查。GitHub Releases 提供 Windows x64、macOS Apple Silicon 和 macOS Intel 安装包，Linux 使用上述源码构建入口。

## 构建发布包

发布包必须由对应操作系统和 CPU 架构构建。Windows 不能直接生成可用的 macOS 应用；macOS arm64 与 Intel 分别使用对应 runner。建议至少预留 40 GB 磁盘空间，内存不足时使用 `--jobs 1`。

### Windows 安装包与便携包

安装 Inno Setup 6，将 `ISCC.exe` 所在目录加入当前 CMD 的 PATH。使用未被旧版本进程占用的构建目录。

```bat
build-lineloft.cmd --profile release --jobs 2
package-lineloft.cmd --profile release --installer --output dist\lineloft\windows-release
start-lineloft.cmd --profile release
```

只需要便携 ZIP 时省略 `--installer`。输出目录必须尚不存在，避免覆盖旧包。`--offline` 可复用已下载的构建依赖，例如 `build-lineloft.cmd --profile release --offline --jobs 1`。

较小内存的机器可在构建前设置以下环境变量，以关闭发布包中的调试符号和跨 crate LTO，仍保留 Release 优化；GitHub 构建使用相同设置。首次启用这些变量会使旧缓存重新编译：

```bat
set CARGO_PROFILE_RELEASE_DEBUG=0
set CARGO_PROFILE_RELEASE_LTO=false
set CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
set CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=0
build-lineloft.cmd --profile release --jobs 1
```

### macOS 应用与 DMG

```sh
python3 script/lineloft/develop.py build --profile release --jobs 2
python3 script/lineloft/package.py --profile release --dmg --output dist/lineloft/macos-release
```

生成 `.app`、`.dmg`、`.tar.gz`、校验文件和包内源码提交记录。脚本检查签名结构及 DMG 完整性，不执行安装。

### GitHub Releases

1. 将源码提交到 `main`，确认 Actions 中的 **Source checks** 对这个提交通过。
2. 推送与 Cargo 版本一致的标签（例如 `v1.27.12`）会自动启动三种原生构建。某个平台缺少构建机时，可在 Actions → **Release Lineloft** 选择已有标签及对应架构单独重试。Apple Silicon 默认使用 macOS 15 构建机，也可以手动选择 macOS 26。
3. 工作流在 Windows、macOS Apple Silicon、macOS Intel 上构建原生包并上传到同一个草稿 Release。
4. 所有必需平台的附件及校验文件就绪后自动发布；失败时保留草稿与构建日志，避免把不完整发布标成可用版本。

CI 使用优化的 `release` 配置，并关闭调试符号与跨 crate LTO、限制并发，以适应标准 runner 内存。私有仓库运行 GitHub 托管构建机需要账户有可用的 Actions 额度；构建任务若因账单／预算限制未启动，需要仓库所有者先处理 GitHub Billing 设置。默认不构建 AI、云协作等可选功能；高级功能通过 `--features ai,mcp,collaboration,notebooks,dev-containers` 按需选择，不改变默认轻量包。

## 源码组织

| 目录                 | 内容                                                 |
| -------------------- | ---------------------------------------------------- |
| `crates/`            | 编辑器、工作台、语言服务、调试、终端及共用 Rust 组件 |
| `assets/`            | 图标、主题、字体、默认设置和语言资源                 |
| `script/lineloft/`   | 依赖准备、构建、许可证审计和跨平台打包脚本           |
| `.github/workflows/` | 源码检查与原生发布构建                               |
| `docs/`              | 使用说明及架构／开发参考                             |

构建缓存、安装包、用户配置、临时五语言验收工程、运行日志、截图和本机测量报告不进入源码仓库。正式单元／回归测试与源文件一起维护，不随安装包分发。

产品默认配置在 `assets/settings/default.json`。Classic 工作台的预设在设置加载时应用，用户显式设置优先于预设。Classic 的退场以五语言核心流程、三平台输入与窗口、主题、工作区恢复和资源验收为前提，还需完成两个 Beta 迭代及旧配置和布局迁移验证。

## 从旧版迁移配置

Windows 的配置目录是 `%APPDATA%\Lineloft`，macOS 与 Linux 默认使用 `~/.config/lineloft`。从旧版迁移前，先预览要复制的文件，再加 `--apply` 执行。以下为 Windows CMD 示例：

```bat
python script\lineloft\import_config.py --source "%APPDATA%\NovCode" --destination "%APPDATA%\Lineloft"
python script\lineloft\import_config.py --source "%APPDATA%\NovCode" --destination "%APPDATA%\Lineloft" --apply
```

项目配置可用同一命令，以项目内的 `.novcode` 为来源、`.lineloft` 为目标。导入时会保留原文件及 JSONC 注释，遇到已有目标配置会停止。许可证、设置迁移和开发入口见 [完整使用说明](docs/lineloft/USER_GUIDE.zh-CN.md)。

## 来源与许可证

Lineloft 基于[上游公开源码](https://github.com/zed-industries/zed)的 `c84af5b99cbc366d675064e52b23664a015b6e35` 独立开发。

各组件沿用其 [GPL](LICENSE-GPL)、[Apache](LICENSE-APACHE) 或第三方许可证。发布包附带这些许可证与对应源码提交。云账号、自动更新和遥测上传默认关闭。扩展与语言工具按需访问其发布源。
