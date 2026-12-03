# Lineloft 完整使用手册

下文的路径和命令示例以 Windows x64 为主。全新配置默认使用 Fleet 工作台。打开 Settings → Appearance → Workbench，可在 Fleet Preview 与 Classic 之间切换，重启后生效。升级保留已有的工作台选择。

本手册面向使用 Lineloft 开发项目的用户，覆盖从安装、环境选择，到运行、调试、测试和 Git 提交的完整流程。配置格式已经按当前 Lineloft 源码核对。示例是可按项目修改的模板，不表示已在你的业务项目中执行过。

**阅读约定：**

- 命令默认在 **Windows CMD** 中执行。PowerShell 的差异单独说明。
- `E:\projects\demo`、`com.example.demo.DemoApplication`、模块名 `api`
  都是示例，需要替换为实际值。
- JSON 路径使用 `/`，例如 `D:/develop/java/jdk-21.0.11`；使用反斜杠时必须写成
  `\\`。
- 同一文件的多份配置示例是不同用法。请合并对象或数组元素，不能把两个完整 JSON 直接首尾粘贴。
- 项目环境、语言服务环境、集成终端环境是不同层次；选择一个环境后，应按对应章节检查实际执行程序。
- 本轮实机验收平台为 Windows。文末给出 macOS/Linux 的命令差异，但没有把未完成的三平台验收表述为已通过。

## 目录

1. [安装、启动与升级](#1-安装启动与升级)
2. [认识 Fleet 工作台](#2-认识-fleet-工作台)
3. [设置文件、项目配置与数据目录](#3-设置文件项目配置与数据目录)
4. [终端、环境变量与命令规则](#4-终端环境变量与命令规则)
5. [统一的运行任务与调试配置](#5-统一的运行任务与调试配置)
6. [Java：配置 JDK 与语言服务](#6-java配置-jdk-与语言服务)
7. [Maven：项目 Wrapper、本地 Maven 与仓库配置](#7-maven项目-wrapper本地-maven-与仓库配置)
8. [Spring Boot：运行、参数与断点调试](#8-spring-boot运行参数与断点调试)
9. [Java 多模块与多服务项目](#9-java-多模块与多服务项目)
10. [Gradle 与 Kotlin DSL 项目](#10-gradle-与-kotlin-dsl-项目)
11. [Python：本地解释器、venv、Conda、uv](#11-python本地解释器venvcondauv)
12. [Node.js、npm、pnpm 与 TypeScript](#12-nodejsnpmpnpm-与-typescript)
13. [Vue、前端调试与 JavaScript monorepo](#13-vue前端调试与-javascript-monorepo)
14. [Go：SDK、模块、运行与调试](#14-gosdk模块运行与调试)
15. [多语言仓库的配置方法](#15-多语言仓库的配置方法)
16. [断点、条件断点与附加调试](#16-断点条件断点与附加调试)
17. [测试结果与失败重跑](#17-测试结果与失败重跑)
18. [Git、搜索与日常编辑](#18-git搜索与日常编辑)
19. [性能、离线使用与服务管理](#19-性能离线使用与服务管理)
20. [常见问题排查](#20-常见问题排查)
21. [首次配置验收清单](#21-首次配置验收清单)
22. [macOS/Linux 差异、当前范围与参考资料](#22-macoslinux-差异当前范围与参考资料)

## 1. 安装、启动与升级

### 1.1 安装版

从 [GitHub Releases](https://github.com/itrunswap/Lineloft/releases) 下载对应平台的安装包。Windows 使用 `*-windows-x64-setup.exe`；macOS 根据处理器选择 `*-macos-arm64.dmg` 或 `*-macos-x64.dmg`。

运行安装器，完成后从 Windows 开始菜单打开
**Lineloft**。Windows 当前包未签名，macOS 使用未经公证的 ad-hoc 签名。文件名中的 `stable`
是源码通道名称，不代表签名状态。

日常使用安装版不需要 Rust、Visual
Studio 编译工具，也不需要重新构建 Lineloft。开发 Java、Python 等项目所需的 SDK 和依赖仍需要按后文准备。

### 1.2 ZIP 版

Release 附件中的便携 ZIP 为：

```text
lineloft-1.27.0-stable-win32-amd64.zip
```

完整解压后运行 `Lineloft\Lineloft.exe`。命令行入口在
`Lineloft\bin\lineloft.exe`。不要只复制主 EXE，其他打包文件也要保留。

例如解压到 `D:\Apps\Lineloft` 后，在 CMD 打开项目：

```cmd
"D:\Apps\Lineloft\bin\lineloft.exe" "E:\projects\demo"
```

### 1.3 启动本机已构建的最新版

在 CMD 执行：

```cmd
cd /d E:\projects\lineloft
start-lineloft.cmd --profile release -- "E:\projects\demo"
```

替换最后的项目目录即可。脚本不会重新编译；不传项目路径时默认打开 Lineloft 的
仓库源码目录。这个入口使用独立数据目录
`.dev-data\release`，不与普通安装版自动共享设置。

更新版本时先保存文件，正常退出同一数据配置下的旧窗口，再打开新版。否则启动请求可能交给仍在运行的旧进程，看起来像“更新后没有变化”。

源码构建命令另见
[构建、启动与打包说明](../../README.md)，不属于使用编辑器的必需步骤。

### 1.4 正确打开项目

1. 点击左上角主菜单，使用 **File → Open** 打开项目文件夹。
2. Maven 项目打开包含最外层 `pom.xml` 的目录；Gradle 项目打开包含
   `settings.gradle` 或 `settings.gradle.kts` 的目录。
3. Python 打开包含 `pyproject.toml`、`requirements.txt` 或应用入口的目录。
4. npm/pnpm 打开包含相应 `package.json`
   和锁文件的目录；工作区项目通常打开仓库根目录。
5. Go 打开包含 `go.mod` 或 `go.work` 的目录。
6. 打开一份源文件，再检查右下角语言和运行环境。

项目信任提示决定是否允许项目使用完整开发能力。对自己确认来源的项目按实际需要选择信任；受限模式下某些语言服务、任务或调试功能不可用。

不要只打开 `src/main/java`，再期待编辑器识别根目录外的 Maven 模块和构建文件。

## 2. 认识 Fleet 工作台

### 2.1 界面入口

| 区域                 | 用途                                        | 常见操作                             |
| -------------------- | ------------------------------------------- | ------------------------------------ |
| 左上主菜单           | 文件、编辑、视图、代码、运行、Git 等操作    | 打开项目、保存、切换视图             |
| 顶部三个面板按钮     | 显示或隐藏左、下、右工具面板                | 为代码区域腾出空间                   |
| 顶部网格按钮         | 统一入口：Goto、Actions、Tools、Text Search | 查文件、执行命令、打开工具、全文搜索 |
| 顶部中间             | 当前项目、工作树、分支等上下文              | 打开对应选择器                       |
| 右上闪电             | 语言服务与开发环境状态                      | 查看启动、下载、错误或服务状态       |
| 右上 Run 三角形      | Run & Debug                                 | 选择任务、调试配置或附加目标         |
| 右上搜索、通知、设置 | 搜索入口、通知记录、设置入口                | 检查错误、修改设置                   |
| 左侧 Files           | 文件树                                      | 展开目录、打开文件、查看 Git 状态    |
| 中间                 | 编辑器、设置页、其他编辑内容                | 多标签编辑、分屏                     |
| 底部与右侧           | Terminal、Git、Test Results 等工具          | 运行输出、测试、调试                 |

空工具面板中的 **Open Tool** 和工具标签旁的 `+`
用于打开工具。工具可以放到左、右或下方面板；工具标签的右键菜单提供固定、取消固定、关闭和移动等操作。

同一种工具可以通过 `+` 再次创建。多个 Terminal 与其他工具排列在同一行；点击某个终端标签的 `×` 只关闭该终端，其他标签继续保留。新终端自动激活自己的标签。固定标签先取消固定，或通过右键菜单关闭。

拖动两块面板之间的空隙可以调整尺寸。分隔线位于空隙正中，悬浮时显示灰线，按下拖动时显示高亮线；拖至收起阈值会隐藏该区域，可用顶部面板按钮重新展开。

| 工具             | 打开后的行为                                                                                                                                |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Debug            | 没有调试会话时显示 Run & Debug 入口；运行后查看调用栈和变量。多个视图可以选择同一调试会话，不会因此再启动一个程序。                         |
| Debugger Console | 独立的表达式求值视图，使用该会话在 Debug 中选中的线程和栈帧。程序日志在 Debug → Console 中查看。关闭工具标签与停止调试是两个独立操作。      |
| Docker           | 读取本机 Docker 容器。找不到 CLI 时使用 Locate Docker… 选择可执行文件；连接失败时检查 Docker 引擎，通过 Show Details 查看原因，再 Refresh。 |
| Empty Diff       | 创建独立的左右文本比较区。两侧都可以粘贴、编辑或通过 Open… 载入文本；载入的是比较副本，不会直接修改原文件。                                 |
| Preview          | 内嵌网页预览。输入开发服务器地址后按 Enter；支持前进、后退、刷新和外部浏览器入口。每个实例保留自己的页面。                                  |
| Markdown Preview | 跟随当前 Markdown 文件显示预览。关闭文件或切换到其他类型文件后，显示打开 Markdown 的提示。                                                  |

网页 Preview 在首次加载网址时才启动系统浏览器组件；仅打开空 Preview 不会启动浏览器。先用 Run 启动开发服务器，例如 Vite，然后在 Preview 中输入 `http://localhost:5173`。收起面板或切换标签会隐藏页面，关闭 Preview 标签会释放对应浏览器视图。若连接失败，检查端口与开发服务器状态，再点击 Reload。

多个 Preview 标签有独立的地址、前进/后退记录和页面状态；收起后重新展开不会重新加载。当前原生网页视图在与编辑器菜单、提示或拖动层重叠时会暂时隐藏，浮层关闭后恢复，以保证菜单可以正常操作。这部分与 Fleet 的叠加显示仍有差异。

Windows 需要 Microsoft Edge WebView2 Runtime；如果提示运行时缺失，请安装微软提供的 Evergreen Runtime 后重试。macOS 使用系统 WKWebView；Linux 需要 WebKitGTK 4.1 和 X11 会话，目前原生 Wayland 嵌入尚不支持，可使用 Open in Browser。网页下载交给外部浏览器处理。预览不向网页暴露编辑器、终端或本地文件操作接口，也不会代替 Run 自动启动服务器。

**隐藏面板不等于停止程序。**
收起 Terminal 或 Debug 面板后，里面启动的服务可能仍在运行。

Debug 默认分为两栏：左侧是 Frames / Breakpoints，右侧是 Console / Variables / Evaluate。旧版默认的第三列 Terminal 会自动并入 Console；自定义分组保留原有排列。

- **Console**：查看当前调试会话的程序输出。通过终端启动的程序保留原终端的颜色、滚动、搜索和键盘输入；不需要另外打开一个 Terminal 工具。需要输入的程序（例如 Python `input()`）在这里输入。
- **Variables**：查看所选线程、所选栈帧的变量。首次暂停会显示此标签；之后主动选择 Console 或 Evaluate，后续暂停不会反复切走。
- **Evaluate**：暂停并选中栈帧后，手动输入表达式计算结果。这里的输入发送给调试器，不会写入程序标准输入。表达式计算结果与程序日志分开保存。
- 有前置构建时，Console 的来源菜单保留 **Build output**；有运行终端时，也可以切到 **Debugger output** 查看适配器消息。默认仍显示程序输出，避免再次增加一列。
- 附加到外部已运行的程序时，原终端日志不一定能被接管；应在原终端或日志文件中查看。通过调试协议返回的输出仍显示在 Console。

通过调试子视图右侧的展开按钮可以放大 Console；也可以拖动标签自行安排上下分割。每个会话独立保存输出，切换会话不会混合日志。程序退出后保留输出供检查；超长调试协议输出会滚动淘汰旧内容，终端输出使用终端自身的滚动缓存。

### 2.2 状态栏

编辑源文件时，底部左侧是文件路径，各级目录可以点击。右侧按当前文件显示换行符、光标位置、编码、语言和运行环境等信息。没有活动文件时，文件相关内容为空是正常行为。

- 点击语言，如 `Java`、`Python`、`TypeScript`，可检查或调整文件语言。
- 点击最右侧环境项，选择或添加 JDK、Python 解释器、Node.js 或 Go SDK。
- 切换语言只改变文件的语言识别，不会安装业务依赖，也不会自动改变 Maven 的编译目标。
- `UTF-8` 表示文件编码；它与 Java 启动参数 `-Dfile.encoding=UTF-8` 是两个层次。

### 2.3 为什么只看到一个文件标签

单击 Files 中的文件可能进入“预览标签”，后续单击另一个文件会复用它。双击文件或双击预览标签即可保留。

希望每次单击都保留独立标签时，在设置中搜索 **Enable Preview From Project Panel**
并关闭，或合并以下配置：

```json
{
  "preview_tabs": {
    "enable_preview_from_project_panel": false
  }
}
```

### 2.4 设置、主题和全屏

设置在中间编辑区以标签页打开。使用 **Global**
修改个人设置，使用项目范围修改当前项目设置。需要直接编辑配置时选择 **Edit in
settings.json**。

可以在 Appearance → Theme 选择 Lineloft Islands Dark、Lineloft Islands Light、IDEA Dark、IDEA Light 或 Darcula。已有配置中的 Lineloft Dark 和 Lineloft Light 会自动对应到 Islands 主题。调整工作台布局时，选择 Fleet Preview 或 Classic 后按提示重启。

在 Appearance → Interface Font 调整界面字号。Fleet 的默认值为 13 个逻辑像素，文件树、面板标签和选择列表会随字号放大。Advanced Spacing 可以单独调整界面间距。在字体列表中连续输入名称开头可以定位字体，重复首字母可以切换同一前缀的选项。Page Up / Page Down 翻页，Enter 应用，Esc 关闭。

```json
{
  "workbench_ui": "fleet",
  "theme": "Lineloft Islands Dark",
  "workbench_font_size": 13,
  "buffer_font_size": 14
}
```

`F11` 切换全屏。全屏会覆盖任务栏并隐藏普通窗口按钮；再次按 `F11`
退出，再使用右上角最大化按钮。普通最大化会保留 Windows 任务栏区域。

本文优先使用菜单和 Actions 名称描述操作。快捷键会随 Lineloft、VSCode、JetBrains 等基础键位方案变化，以本机界面显示为准。

## 3. 设置文件、项目配置与数据目录

点击右上角齿轮，选择 **Display Language…（界面语言…）**，在弹窗中选择 **简体中文**。可以点击选项，或搜索后用方向键和 Enter 确认。按 Esc 关闭弹窗。已有窗口会立即切换，当前文件、终端和运行任务会保留。需要切回英文时，在同一个弹窗选择 **English**。

也可以在 **Settings → Global → General → Display Language** 找到此项，或在设置搜索框输入 `ui_language`。在 Windows 默认键位下，按 `Ctrl+Shift+P` 后输入 `中文` 或 `English`，同样可以找到切换界面语言的命令。

语言选项写入用户设置。`"ui_language": "en"` 为默认英文，`"zh-CN"` 为简体中文，`"system"` 按操作系统的首选显示语言选择，缺少匹配时使用英文。工作台操作和状态使用所选语言，项目名称、启动命令和第三方工具的输出保留原文。

### 3.1 三类项目配置文件

在打开的项目根目录创建：

```text
demo/
├─ .lineloft/
│  ├─ settings.json
│  ├─ tasks.json
│  └─ debug.json
├─ pom.xml / package.json / pyproject.toml / go.mod
└─ src/
```

| 文件                      | 顶层结构       | 内容                     |
| ------------------------- | -------------- | ------------------------ |
| `.lineloft/settings.json` | JSON 对象 `{}` | 项目设置、语言服务设置等 |
| `.lineloft/tasks.json`    | JSON 数组 `[]` | 运行、构建、测试任务     |
| `.lineloft/debug.json`    | JSON 数组 `[]` | 启动调试、附加调试配置   |

**不要直接复制 VS Code 的配置外壳。** 当前 Lineloft 的 `debug.json` 不使用
`{"version":...,"configurations":[...]}`；启动前构建使用 `build`，不是
`preLaunchTask`。底层调试器的参数也要确认当前适配器是否接受。

工作区设置通常覆盖相应的全局设置，但具体字段是否允许在项目范围设置仍以设置页和 schema 提示为准。调试配置里明确指定的解释器、可执行文件或环境变量也可能覆盖状态栏选择。

### 3.2 Windows 配置与日志

| 使用方式                | 设置与数据                                                  |
| ----------------------- | ----------------------------------------------------------- |
| 普通安装版/默认启动     | 设置：`%APPDATA%\Lineloft\settings.json`                    |
| 普通安装版/默认启动     | 数据：`%LOCALAPPDATA%\Lineloft`                             |
| 普通安装版/默认启动     | 日志：`%LOCALAPPDATA%\Lineloft\logs\Lineloft.log`           |
| 本仓库 Release 启动脚本 | `<仓库>\.dev-data\release`                                  |
| 显式 `--user-data-dir`  | 指定目录内的 `config\settings.json`、`logs\Lineloft.log` 等 |

需要隔离测试配置时，可用 CLI 的 `--user-data-dir`
指定另一个目录。不同目录相当于不同个人配置，主题、已安装环境和历史记录不一定相同。

提交团队共享配置时，可以提交任务标签、相对路径和通用调试配置；个人 SDK 绝对路径、账号和凭据应留在个人环境或不提交的配置中。不要将示例中的本机
`D:/develop/...` 直接作为整个团队的统一路径。

## 4. 终端、环境变量与命令规则

### 4.1 本机已经核对的工具

以下是编写手册时核对的本机路径，不是 Lineloft 自带工具清单：

| 工具     | 本机路径                                  | 核对版本                      |
| -------- | ----------------------------------------- | ----------------------------- |
| 项目 JDK | `D:\develop\java\jdk-21.0.11`             | 21.0.11，含 `java` 和 `javac` |
| Maven    | `D:\develop\maven\bin\mvn.cmd`            | 3.9.16                        |
| Node.js  | `D:\develop\nvm4j\nodejs\node.exe`        | 24.16.0                       |
| Conda    | `D:\develop\miniconda3\Scripts\conda.exe` | 26.3.2                        |

项目应采用自身要求的版本，不能因为本机有 Node 24 或 JDK
21 就直接升级项目。uv、Go 和各项目虚拟环境请在实际使用的终端中另行检查。

### 4.2 使用 CMD 作为集成终端

通过 Open Tool 打开 Terminal。希望新终端默认使用 CMD 时配置：

```json
{
  "terminal": {
    "shell": {
      "program": "cmd.exe"
    },
    "working_directory": "current_project_directory"
  }
}
```

保存后新建终端。已经打开的终端不会自动重新加载环境。

### 4.3 查看实际执行的程序

在 CMD 中执行需要检查的行：

```cmd
where java
java -version
javac -version
where mvn
mvn -version
where python
python -c "import sys; print(sys.executable); print(sys.version)"
where node
node -p "process.execPath"
where npm
npm.cmd --version
where pnpm
pnpm.cmd --version
where go
go version
where uv
uv --version
conda --version
```

某一行提示不存在，只表示这个工具不在当前终端的 PATH；不需要为所有项目都安装所有工具。

PowerShell 中查路径使用 `Get-Command java` 等；运行当前目录的文件使用 `.\`
前缀，例如 `.\mvnw.cmd`。如果 PowerShell 拦截 `npm.ps1`，可直接使用
`npm.cmd`，不必为了运行 npm 更改整机脚本策略。

### 4.4 临时设置环境，不修改整机

CMD 示例：

```cmd
set "JAVA_HOME=D:\develop\java\jdk-21.0.11"
set "PATH=%JAVA_HOME%\bin;D:\develop\maven\bin;%PATH%"
java -version
mvn -version
```

这些设置仅影响当前 CMD 和从它启动的子进程。需要 Lineloft 继承该环境时，先正常退出同一配置下的 Lineloft，再从这个 CMD 启动。桌面快捷方式启动的进程不会自动继承另一个终端刚刚设置的变量。

**不要在任务 JSON 中写 `"PATH": "D:/tools;%PATH%"` 并期待自动展开。** 当前任务的
`env` 是字面字符串映射。优先用绝对
`command`、明确的运行环境选择，或在启动进程前设置 PATH。

## 5. 统一的运行任务与调试配置

### 5.1 从界面运行任务

1. 打开项目。Maven、Gradle 和 package scripts 可从构建文件发现任务；运行当前文件时，再激活对应源文件。
2. 点击右上角 Run 三角形，打开 **Run & Debug**。
3. 搜索任务名，单击任务或用方向键选择后按 Enter 运行。
4. 在终端查看命令、工作目录、输出和退出状态。
5. 持续运行的 Web 服务或后端可在 Run 菜单的运行实例旁点击 Stop，也可以在终端按 `Ctrl+C` 停止；收起面板不是停止。

默认情况下，同一工作目录下的同名任务只保留一个运行实例。启动过程中再次点击不会重复创建终端；运行中再次选择该任务会切回已有输出。任务结束后重跑会复用原标签，输出替换为本次运行内容。不同工作目录的同名任务彼此独立，移到其他工具面板的任务标签也会参与复用。

需要明确启动多个实例时，同时设置 `"allow_concurrent_runs": true` 和 `"use_new_terminal": true`。仅设置 `"use_new_terminal": true` 会为结束后的下一次运行保留独立标签，不会允许同一任务同时运行多份。已有的重复标签不会自动关闭，确认对应进程结束后可手动关闭。

项目可自动发现部分 Maven、Gradle、Go 和 package scripts 任务。发现范围与活动文件、项目根目录和构建文件有关。点击任务右侧的 `…`，选择编辑配置，可以在页面修改并保存，无需先编写 JSON。

#### 5.1.1 使用运行配置页面

1. 点击右上角 Run，找到应用任务，点击它右侧的 `…`，打开编辑配置。
2. Maven Java 应用使用 **Application module → Choose Module** 选择包含启动类的子模块；**Main class → Choose Main Class** 选择完整类名。只有一个 Spring Boot 入口时会自动填入；存在多个入口时请选择目标。**Working directory** 独立控制程序运行目录，可以保留项目根目录，或通过 **Browse…** 选择文件夹，不再用于决定启动哪个模块。
3. 点击 **Add Argument** 添加参数，每行一个参数。例如 `--server.port=8080` 是一行；启用自动引用时，包含空格的路径不需要手动加引号。旧的 shell 表达式任务保留原有解释方式，可在高级选项中查看。
4. 点击 **Add Variable**，分别填写环境变量名称和值。JDK、Maven、Node.js、Python 等默认继承项目设置，可通过 **Project Toolchains…** 打开设置页面选择。
5. Spring Boot 的 Maven 运行任务可直接填写 **Spring profiles**（如 `dev`）、**Maven profiles**（如 `local`）、**Program arguments**（如 `--server.port=8080`）和 **JVM options**（如 `-Xmx1g`）。两个 profiles 分别控制应用环境和 Maven 构建配置。Java 调试配置也提供 **JVM options**。
6. **Before launch** 默认选择 **Automatic**。点击 **Save and Run** 或 **Save and Debug** 保存并启动。

**Open Source Configuration** 会先保存页面修改，再打开对应 `.lineloft/tasks.json` 或 `.lineloft/debug.json`。源文件中的其他配置和未知字段会保留；如果源文件同时被修改，页面会报告冲突，避免覆盖，请保存源文件并重新打开配置页面。

Java 源码行号旁的 Run 使用当前类作为入口。本地 Maven 项目会先构建所需模块，再使用该模块的 classpath 启动，不要求安装 Bash；Windows 不再执行 Java 扩展提供的 `/bin/sh` 脚本。独立 Java 文件使用 JDK 的源码启动方式，需要支持该功能的 JDK。Gradle 项目请使用发现的 Gradle Run / Spring Boot Run 任务；本次 Maven 入口选择不替代 Gradle 的 JavaExec 配置。远程项目保留远端扩展的启动方式。

如果旧配置在父级 `packaging=pom` 项目执行 `spring-boot:run`，新版会在启动前提示选择应用模块。打开该任务的编辑页面，确认自动识别的子模块和启动类后点击 **Save and Run**。更改任务名称不会改变应用模块。主类识别针对常规 `src/main/java` 源码；生成的主类可在页面手动填写。

| Before launch | 行为                                                                                                                                                                               |
| ------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Automatic     | Maven 多模块 Spring Boot 运行会从已声明的聚合根构建所需模块，再启动应用；Java 调试在能识别 Maven 应用模块时也会准备构建。已有调试 build 任务优先保留。其他命令保留自身的构建行为。 |
| Skip Build    | 跳过编辑器添加的前置构建。运行命令自身仍可能执行编译，例如 `spring-boot:run`。适用于已有外部构建流程的项目。                                                                       |
| Custom Steps  | 在页面添加前置命令、参数和工作目录，按顺序执行。相对目录以应用工作目录为基准；空目录继承应用目录。任意步骤失败都会阻止应用启动。                                                   |

Maven 自动准备相当于在正确的聚合 POM 上执行 `-pl 应用模块 -am -Dmaven.test.skip=true install`，随后运行原启动命令。它不执行 `clean`，也不发布到远程仓库；构建和运行显示在同一个任务标签，输出用 `[Build]` 和 `[Run]` 区分。第一次准备可能需要下载依赖，后续由构建工具复用已有结果。更改兄弟模块源码后再次 Run，会重新执行必要的构建流程。

自动聚合识别目前使用当前打开目录内 POM 的直接 `<modules>` 声明。由 profile、属性动态生成的模块，或位于打开目录之外的聚合根，需要在 **Custom Steps** 中指定构建命令和目录；普通 Java 调试仍需要语言服务成功导入项目。附加调试不执行前置构建。

### 5.2 一个完整任务

以下内容保存为项目根目录的 `.lineloft/tasks.json`：

```json
[
  {
    "label": "环境: 查看项目 Java",
    "command": "D:/develop/java/jdk-21.0.11/bin/java.exe",
    "args": ["-version"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": {
      "JAVA_HOME": "D:/develop/java/jdk-21.0.11"
    },
    "shell": {
      "program": "cmd.exe"
    },
    "save": "all",
    "use_new_terminal": false,
    "allow_concurrent_runs": false,
    "reveal": "always",
    "hide": "never"
  }
]
```

| 字段                    | 含义与建议                                                             |
| ----------------------- | ---------------------------------------------------------------------- |
| `label`                 | Run 面板中的名称，使用容易区分的项目/模块前缀                          |
| `command`               | 要执行的程序或脚本；当前 CMD 任务中，含空格的程序路径需要实际双引号    |
| `args`                  | 参数数组；旧配置按 shell 语法拼接；页面启用自动引用后每项作为独立参数  |
| `literal_args`          | 为 `true` 时自动引用参数，适合页面表单；默认 `false` 兼容原 shell 配置 |
| `before_launch`         | 页面中的自动、跳过或自定义前置步骤；省略时使用自动策略                 |
| `cwd`                   | 程序工作目录，决定相对路径和项目文件从哪里查找                         |
| `env`                   | 本次任务附加的环境变量，值使用字符串                                   |
| `shell`                 | 指定任务的 shell；本手册 Windows 示例使用 CMD                          |
| `save`                  | `all` 运行前保存所有文件；也支持 `current`、`none`                     |
| `use_new_terminal`      | 是否为任务创建新终端                                                   |
| `allow_concurrent_runs` | 是否允许相同任务并发；服务任务通常先设 `false`                         |
| `reveal`                | `always`、`no_focus`、`never`，控制终端展示                            |
| `hide`                  | `never`、`always`、`on_success`，控制完成后是否收起                    |
| `test_report`           | 把测试输出或报告接入 Test Results，详见第 17 章                        |

不需要给普通自定义任务添加
`tags`。它们用于特定任务匹配场景，随意添加可能使任务不按预期出现在列表中。

**旧的 Windows CMD 任务（未设置 `literal_args: true`）不会自动把数组的每一项引用为一个完整命令行参数。** 页面中使用自动引用的配置不需要以下额外引号。
JSON 外层双引号只定义字符串，不会传给 CMD。参数本身包含空格时，需要在字符串内部使用
`\"` 保留运行时双引号。例如 Maven 的完整写法是：

```json
["\"-Dspring-boot.run.jvmArguments=-Xms128m -Xmx512m -Dfile.encoding=UTF-8\""]
```

这一段是 `args` 的值示例，不是完整任务文件。若遗漏内部引号，`-Xmx512m`
可能被 Maven
当作自身选项解析，出现 `Unknown lifecycle phase "mx512m"`。这里只说明 CMD
终端任务；`debug.json` 的 `vmArgs` 和调试适配器参数不应照此额外加引号。

### 5.3 常用变量

| 变量                                                | 用途                          |
| --------------------------------------------------- | ----------------------------- |
| `$LINELOFT_WORKTREE_ROOT`                           | 当前工作树根目录              |
| `$LINELOFT_FILE`                                    | 当前文件的完整路径            |
| `$LINELOFT_DIRNAME`                                 | 当前文件所在目录              |
| `$LINELOFT_RELATIVE_FILE`                           | 相对于工作树的文件路径        |
| `$LINELOFT_STEM`                                    | 当前文件去掉扩展名后的名称    |
| `$LINELOFT_ROW`                                     | 当前光标行                    |
| `$LINELOFT_CUSTOM_PYTHON_ACTIVE_LINELOFT_TOOLCHAIN` | Python 上下文中当前解释器路径 |

变量前缀仍沿用 `LINELOFT`，不要改成
`$LINELOFT_WORKTREE_ROOT`。文件相关变量需要有活动文件；Python 专属变量需要 Python 上下文。参数和工作目录支持这些变量，但不要据此推断
`env` 中的任意字符串也会替换。

### 5.4 调试入口和构建前置任务

Run & Debug 中：

- **Run**：执行任务。
- **Debug**：选择保存的调试配置。
- **Attach**：附加到已有进程或监听端口。
- **Launch**：按当前调试器能力创建启动会话。

持久配置写入 `.lineloft/debug.json`。每项至少需要清晰的 `label`、适配器 `adapter`
和 `request`；其余字段取决于语言。当前常用适配器名是
`Java`、`Debugpy`、`JavaScript`、`Delve`，区分大小写。

启动前构建可写为已有任务名称：`"build": "Maven: Compile"`，也可以写成内嵌任务对象。前置任务必须能够退出：编译、生成文件适合放进
`build`；长期运行的 Spring Boot、Vite 服务不适合，否则调试会一直等待。

当前手册不使用 VS Code 的 `dependsOn`、`compound` 或 `preLaunchTask`
配置。需要依次执行多个命令时，可以分成独立任务，或编写项目自己的 `.cmd` 脚本。在
`.cmd` 内调用另一个 `.cmd` 时使用 `call`，并检查
`errorlevel`，避免第一步失败后继续。

## 6. Java：配置 JDK 与语言服务

### 6.1 先区分四个位置

| 位置              | 用途                            | 如何配置                                                  |
| ----------------- | ------------------------------- | --------------------------------------------------------- |
| 项目 JDK          | 编译/运行项目所使用的 Java 版本 | 状态栏选择、构建配置、具体运行任务                        |
| Maven 的启动 JDK  | 执行 Maven 自身的 JVM           | `JAVA_HOME`，以 `mvn -version` 为准                       |
| Java 语言服务 JDK | 运行补全、分析和导入服务 JDTLS  | 当前版本默认托管；手动配置 `lsp.jdtls.settings.java_home` |
| 调试应用 JDK      | 启动被调试的业务进程            | 状态栏选择，或 `debug.json` 的 `javaExec`                 |

当前托管的 JDTLS 1.60.0 最低支持 JDK 21。自动模式会准备独立的服务 JDK 25。手动模式可以使用本机 JDK 21 或更新版本，项目仍按自己的 Java 版本要求编译和运行。

### 6.2 在界面选择本地 JDK

1. 打开项目中的 `.java` 文件。
2. 点击右下角 Java 运行环境项。
3. 选择已发现的 JDK，或者使用添加 JDK/工具链入口浏览本机目录。
4. 本机 JDK 21 可以选择 `D:\develop\java\jdk-21.0.11`。
5. 选择的是包含 `bin\java.exe`、`bin\javac.exe`
   的 JDK 根目录，不是项目源码目录，也不是只有运行时的 JRE。
6. 等待右上角语言服务准备和项目导入完成，再检查补全、跳转和错误提示。

状态栏选择会参与当前语言的运行环境配置；对于 Maven 命令仍建议检查
`mvn -version`，对于自定义调试配置检查是否写死了
`javaExec`。已经打开的终端不会因为选择变化而自动重建。

### 6.3 明确指定项目运行时和 Maven 导入配置

个人设置或相应项目设置中的完整示例：

```json
{
  "lsp": {
    "jdtls": {
      "settings": {
        "java": {
          "configuration": {
            "runtimes": [
              {
                "name": "JavaSE-21",
                "path": "D:/develop/java/jdk-21.0.11",
                "default": true
              }
            ],
            "maven": {
              "userSettings": "D:/config/maven/settings.xml"
            }
          },
          "import": {
            "maven": {
              "enabled": true
            },
            "gradle": {
              "enabled": false
            }
          }
        }
      }
    }
  }
}
```

先按第 7 章创建 `D:/config/maven/settings.xml`，或把 `userSettings`
改成你已有的文件。没有自定义 Maven 设置时可以删除 `maven.userSettings` 这一段。

多个 JDK 可增加到 `runtimes` 数组，名称与实际版本一致，如
`JavaSE-17`、`JavaSE-21`；Java 8 的名称为
`JavaSE-1.8`。通常只设一个默认项。显式配置 `runtimes`
后，不能再假设状态栏选择会覆盖这份配置。

### 6.4 手动指定语言服务 JDK

离线或公司统一管理服务 JDK 时，准备 JDK 21 或更新版本，并将 `java_home` 指向实际安装目录。关闭自动下载且未设置 `java_home` 时，服务尝试使用工作区环境里的 `JAVA_HOME`。

```json
{
  "lsp": {
    "jdtls": {
      "settings": {
        "java_home": "D:/SDK/jdk-21",
        "jdk_auto_download": false,
        "min_memory": "128m",
        "max_memory": "512m"
      }
    }
  }
}
```

`D:/SDK/jdk-21` 用于示例，请替换为实际目录。 `max_memory` 控制 JDTLS 进程的 JVM 堆上限。

## 7. Maven：项目 Wrapper、本地 Maven 与仓库配置

### 7.1 先判断项目使用哪一种 Maven

| 方式                    | 识别方法                              | 在项目根目录执行                          |
| ----------------------- | ------------------------------------- | ----------------------------------------- |
| Maven Wrapper           | 有 `mvnw.cmd`、`mvnw`、`.mvn/wrapper` | `mvnw.cmd -version`                       |
| 本地 Maven，已加入 PATH | CMD 能找到 `mvn`                      | `mvn -version`                            |
| 本地 Maven，未加入 PATH | 知道安装路径                          | `"D:\develop\maven\bin\mvn.cmd" -version` |

Wrapper 用于固定项目的 Maven 版本，首次可能需要下载 Maven 发行包；它不会替你选择业务 JDK。团队已有 Wrapper 时通常按项目约定使用。

Lineloft 当前自动发现 Maven 任务时，会优先寻找项目/祖先目录的 Wrapper，没有 Wrapper 才使用
`mvn`。如果你明确要使用本地 Maven，在自定义任务的 `command` 中填写本地 `mvn.cmd`
路径即可。当前流程通过任务选择 Maven 执行文件，不依赖一个与 IntelliJ
IDEA 相同的 Maven Home 设置页面。

参见 [Maven Wrapper 官方说明](https://maven.apache.org/tools/wrapper/)。

### 7.2 在本机使用已安装的 Maven

CMD 示例：

```cmd
cd /d E:\projects\demo
set "JAVA_HOME=D:\develop\java\jdk-21.0.11"
set "PATH=%JAVA_HOME%\bin;D:\develop\maven\bin;%PATH%"
mvn -version
mvn -B test
```

`mvn -version` 应显示你预期的 Java version 和 Java home。它与另一个窗口中
`java -version` 的输出不一定相同，所以检查应在实际运行 Maven 的终端进行。

不想配置 PATH 时：

```cmd
cd /d E:\projects\demo
set "JAVA_HOME=D:\develop\java\jdk-21.0.11"
"D:\develop\maven\bin\mvn.cmd" -B test
```

希望从开始菜单启动 Lineloft 后也能长期使用本机 Maven，可在 Windows 搜索中打开“编辑账户的环境变量”：

1. 在用户变量中设置 `JAVA_HOME` 为 `D:\develop\java\jdk-21.0.11`，不要包含末尾的
   `\bin`。
2. 编辑用户 `Path`，按需加入 `D:\develop\java\jdk-21.0.11\bin` 和
   `D:\develop\maven\bin`。
3. 保留已有 Path 项，不要整段覆盖。
4. 保存后重新打开 CMD，执行 `where java`、`where mvn`、`mvn -version`
   检查实际命中的程序。
5. 保存并退出旧 Lineloft 进程，再从开始菜单启动，以继承新的环境。

存在多套 JDK 时，以 `mvn -version`
的结果为准；对需要固定 JDK 的项目继续在任务中明确
`JAVA_HOME`。正常运行现代 Maven 不要求额外设置
`M2_HOME`；Maven 安装目录和本地依赖仓库仍是两个不同目录。

### 7.3 `settings.xml` 放在哪里

Maven 常见设置位置：

- 用户设置：`%USERPROFILE%\.m2\settings.xml`。
- Maven 安装目录的全局设置：`D:\develop\maven\conf\settings.xml`。
- 指定自定义用户设置：命令加 `-s "D:\config\maven\settings.xml"`。

默认本地依赖仓库是
`%USERPROFILE%\.m2\repository`。这里保存依赖和本地安装的构件，不是 Maven 程序安装目录。

如果希望统一放到 `D:\maven-repository`，创建以下完整文件：

```xml
<?xml version="1.0" encoding="UTF-8"?>
<settings xmlns="http://maven.apache.org/SETTINGS/1.2.0"
          xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
          xsi:schemaLocation="http://maven.apache.org/SETTINGS/1.2.0 https://maven.apache.org/xsd/settings-1.2.0.xsd">
  <localRepository>D:/maven-repository</localRepository>
</settings>
```

然后验证：

```cmd
mvn -s "D:\config\maven\settings.xml" help:effective-settings
mvn -s "D:\config\maven\settings.xml" -B test
```

**编辑器导入与命令行构建需要分别配置。** Maven 命令的 `-s`
影响这次命令；第 6.3 节的 `java.configuration.maven.userSettings`
影响 Java 语言服务的 Maven 项目导入。二者指向同一个文件，才能减少“终端能编译、编辑器依赖却红了”的差异。

Maven 的安装、用户和命令行配置关系见
[Maven 配置说明](https://maven.apache.org/configure.html) 与
[settings.xml 参考](https://maven.apache.org/settings.html)。

### 7.4 公司私服与镜像

只有确实使用公司仓库时才加入这部分。下面的 URL 和 ID 是占位示例，必须换成管理员提供的地址，不能原样使用：

```xml
<?xml version="1.0" encoding="UTF-8"?>
<settings xmlns="http://maven.apache.org/SETTINGS/1.2.0">
  <localRepository>D:/maven-repository</localRepository>
  <mirrors>
    <mirror>
      <id>company-repository</id>
      <mirrorOf>*</mirrorOf>
      <url>https://maven.example.com/repository/maven-public/</url>
    </mirror>
  </mirrors>
  <servers>
    <server>
      <id>company-repository</id>
      <username>${env.MAVEN_REPO_USER}</username>
      <password>${env.MAVEN_REPO_TOKEN}</password>
    </server>
  </servers>
</settings>
```

`server.id` 必须与访问的仓库/镜像 ID 匹配。`mirrorOf=*`
会把匹配的请求交给该仓库，所以它应是能够代理项目所需仓库的聚合地址。凭据通过个人环境提供，不写进共享的项目任务。公司需要代理时，在
`settings.xml` 的 `proxies`
中配置公司给定的参数；仅设置 Lineloft 的网络代理不一定会影响 Maven JVM。

### 7.5 常用 Maven 命令

以下以项目有 Wrapper 为例；使用本地 Maven 时，把开头替换为 `mvn` 或完整
`mvn.cmd` 路径。

| 目的                           | CMD 命令                          |
| ------------------------------ | --------------------------------- |
| 检查 Maven/JDK                 | `mvnw.cmd -version`               |
| 编译生产代码                   | `mvnw.cmd -B compile`             |
| 运行单元测试                   | `mvnw.cmd -B test`                |
| 打包并执行正常测试阶段         | `mvnw.cmd -B package`             |
| 打包，跳过测试执行             | `mvnw.cmd -B package -DskipTests` |
| 安装构件到本地仓库             | `mvnw.cmd -B install`             |
| 执行包含集成测试检查的生命周期 | `mvnw.cmd -B verify`              |
| 查看依赖树                     | `mvnw.cmd dependency:tree`        |
| 查看有效构建配置               | `mvnw.cmd help:effective-pom`     |
| 查看启用的 Maven profiles      | `mvnw.cmd help:active-profiles`   |
| 选择 Maven profile             | `mvnw.cmd -Pdev package`          |
| 强制检查更新                   | `mvnw.cmd -U package`             |
| 缓存完整时离线构建             | `mvnw.cmd -o package`             |
| 额外错误信息                   | `mvnw.cmd -e test`                |

`clean` 会删除项目构建产物，日常修改后不必每次都执行。`-DskipTests`
通常仍会编译测试代码；`-Dmaven.test.skip=true`
的跳过范围更大，不能把二者当成同一个参数。`install`
是安装构件到本地 Maven 仓库，不是安装 Lineloft 或部署服务。

### 7.6 把 Maven 命令加入 Run 面板

以下是使用 **项目 Wrapper** 的完整 `.lineloft/tasks.json`：

```json
[
  {
    "label": "Maven: Compile",
    "command": "$LINELOFT_WORKTREE_ROOT/mvnw.cmd",
    "args": ["-B", "compile"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": { "JAVA_HOME": "D:/develop/java/jdk-21.0.11" },
    "shell": { "program": "cmd.exe" },
    "save": "all"
  },
  {
    "label": "Maven: Unit Tests",
    "command": "$LINELOFT_WORKTREE_ROOT/mvnw.cmd",
    "args": ["-B", "test"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": { "JAVA_HOME": "D:/develop/java/jdk-21.0.11" },
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "test_report": {
      "format": "junit",
      "path": "**/target/surefire-reports/TEST-*.xml"
    }
  },
  {
    "label": "Maven: Local Package",
    "command": "D:/develop/maven/bin/mvn.cmd",
    "args": [
      "-s",
      "D:/config/maven/settings.xml",
      "-B",
      "package",
      "-DskipTests"
    ],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": { "JAVA_HOME": "D:/develop/java/jdk-21.0.11" },
    "shell": { "program": "cmd.exe" },
    "save": "all"
  }
]
```

前两项使用 Wrapper，第三项特意使用本机 Maven，便于区分。没有 Wrapper 的项目应改掉前两项
`command`；没有自定义 `settings.xml` 时删除第三项中的 `-s` 和紧随的文件路径。

### 7.7 Maven JVM 参数与项目参数

- `MAVEN_OPTS`、`.mvn/jvm.config` 控制 Maven 自身的 JVM。
- `.mvn/maven.config` 放 Maven 命令行选项；Maven 3.9 的写法建议每行一个参数。
- `maven.compiler.release` 控制编译目标，需要编译插件和所用 JDK 支持。
- Spring Boot fork 出的应用 JVM 参数使用 `spring-boot.run.jvmArguments`。
- Lineloft 直接启动调试的 JVM 参数使用 `debug.json` 中的 `vmArgs`。

例如 `.mvn/jvm.config` 内容为：

```text
-Xms128m
-Xmx768m
-Dfile.encoding=UTF-8
```

这不表示你的 Spring Boot 应用也被限制为 768 MB。

### 7.8 Maven Toolchains：编译 JDK 与 Maven 自身分开

需要 Maven 本身运行在一个 JDK、编译或测试使用另一个 JDK 时，可采用 Maven
Toolchains。示例 `%USERPROFILE%\.m2\toolchains.xml`：

```xml
<?xml version="1.0" encoding="UTF-8"?>
<toolchains>
  <toolchain>
    <type>jdk</type>
    <provides>
      <version>21</version>
    </provides>
    <configuration>
      <jdkHome>D:/develop/java/jdk-21.0.11</jdkHome>
    </configuration>
  </toolchain>
</toolchains>
```

还需要项目的 POM 和相关插件选择、使用该工具链，单独创建这个文件不会改变所有 Maven 命令。优先使用团队已经定义的插件配置，避免在未知项目中随意更改编译器版本。机制与选择规则见
[Maven Toolchains](https://maven.apache.org/guides/mini/guide-using-toolchains.html)。

## 8. Spring Boot：运行、参数与断点调试

### 8.1 首次打开项目的顺序

1. 打开包含根 `pom.xml` 的目录。
2. 选择项目 JDK，确认 `mvnw.cmd -version` 或 `mvn -version` 使用正确 JDK。
3. 如有私服，配置第 7 章的 Maven 设置，并同步给 Java 导入服务。
4. 在终端先完成一次 `mvnw.cmd -B test` 或项目约定的构建。
5. 打开带 `main` 方法的启动类，等待 Java 导入完成。
6. 通过下述任务启动；出现应用启动成功日志后，再访问实际端口。

数据库、Redis、消息队列和外部配置中心仍由项目自身要求决定。Lineloft 不会自动启动这些依赖。

### 8.2 最简单的 Maven 启动

```cmd
cd /d E:\projects\demo
set "JAVA_HOME=D:\develop\java\jdk-21.0.11"
mvnw.cmd spring-boot:run
```

没有 Wrapper 时，用本机 Maven：

```cmd
"D:\develop\maven\bin\mvn.cmd" spring-boot:run
```

前提是项目已经正确配置 Spring Boot Maven 插件和入口类。

### 8.3 启动参数应该放在哪里

| 类型           | 例子                                | Maven 启动时                          | 直接 Java 调试时                   |
| -------------- | ----------------------------------- | ------------------------------------- | ---------------------------------- |
| JVM 参数       | `-Xmx512m`、`-Dfile.encoding=UTF-8` | `spring-boot.run.jvmArguments`        | `vmArgs`                           |
| 应用参数       | `--server.port=8081`                | `spring-boot.run.arguments`           | `args`                             |
| Spring profile | `dev`                               | `spring-boot.run.profiles` 或应用参数 | `args` 或 `SPRING_PROFILES_ACTIVE` |
| 环境变量       | `APP_ENV=dev`                       | 任务 `env` 或启动终端环境             | `env`                              |
| 工作目录       | 应用模块目录                        | 任务 `cwd`，并核对插件设置            | `cwd`                              |
| Maven profile  | POM 中的 `dev`                      | `-Pdev`                               | 构建前置任务中的 Maven 参数        |

**Maven profile 与 Spring profile 不相同。** `-Pdev`
选择 POM 的 profile；`--spring.profiles.active=dev` 选择 Spring 配置。不要把
`-Xmx` 放到应用 `args` 中。

完整 CMD 示例：

```cmd
mvnw.cmd spring-boot:run "-Dspring-boot.run.profiles=dev" "-Dspring-boot.run.jvmArguments=-Xms128m -Xmx512m -Dfile.encoding=UTF-8" "-Dspring-boot.run.arguments=--server.port=8081 --logging.level.root=INFO"
```

参数对应关系见
[Spring Boot Maven 插件运行说明](https://docs.spring.io/spring-boot/maven-plugin/run.html)。

### 8.4 保存为可重复使用的运行任务

```json
[
  {
    "label": "Boot: Run Dev",
    "command": "$LINELOFT_WORKTREE_ROOT/mvnw.cmd",
    "args": [
      "spring-boot:run",
      "-Dspring-boot.run.profiles=dev",
      "\"-Dspring-boot.run.jvmArguments=-Xms128m -Xmx512m -Dfile.encoding=UTF-8\"",
      "-Dspring-boot.run.arguments=--server.port=8081"
    ],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": {
      "JAVA_HOME": "D:/develop/java/jdk-21.0.11",
      "APP_ENV": "dev"
    },
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "use_new_terminal": true,
    "allow_concurrent_runs": false,
    "reveal": "always",
    "hide": "never"
  }
]
```

在 Run 面板选择 **Boot: Run Dev**。想换成本地 Maven，只改
`command`，其余参数保持一致。

### 8.5 直接调试启动类

保存以下配置到 `.lineloft/debug.json`，修改主类和 `projectName`：

```json
[
  {
    "label": "Boot: Debug Dev",
    "adapter": "Java",
    "request": "launch",
    "mainClass": "com.example.demo.DemoApplication",
    "projectName": "demo",
    "javaExec": "D:/develop/java/jdk-21.0.11/bin/java.exe",
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "vmArgs": "-Xms128m -Xmx512m -Dfile.encoding=UTF-8",
    "args": ["--spring.profiles.active=dev", "--server.port=8081"],
    "env": { "APP_ENV": "dev" },
    "stopOnEntry": false,
    "build": {
      "command": "$LINELOFT_WORKTREE_ROOT/mvnw.cmd",
      "args": ["-B", "compile"],
      "cwd": "$LINELOFT_WORKTREE_ROOT",
      "env": { "JAVA_HOME": "D:/develop/java/jdk-21.0.11" },
      "shell": { "program": "cmd.exe" },
      "save": "all"
    }
  }
]
```

`mainClass` 是含包名的类名，不是 `.java` 文件路径。`projectName`
应与 Java 导入后的项目名一致，常见情况下与 Maven `artifactId`
相同，但不能仅凭文件夹名猜测；多模块尤其需要核对。

打开启动类或业务方法，在可执行行左侧设置断点，在 **Debug** 页运行 **Boot: Debug
Dev**。HTTP 接口中的断点只有在请求到达该接口时才会命中。

此方式通过 Java 调试适配器启动应用，与执行 `spring-boot:run`
不是同一条启动链。如果项目依赖 Maven 插件额外处理启动参数、classpath 或生成资源，可使用下面的 Maven 启动后附加方式。

### 8.6 Maven 启动后附加调试

先在 CMD 启动带 JDWP 的应用，以下语法用于现代 JDK：

```cmd
mvnw.cmd spring-boot:run "-Dspring-boot.run.jvmArguments=-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=127.0.0.1:5005" "-Dspring-boot.run.profiles=dev"
```

看到等待调试连接的日志后，在 `.lineloft/debug.json` 增加：

```json
[
  {
    "label": "Boot: Attach 5005",
    "adapter": "Java",
    "request": "attach",
    "hostName": "127.0.0.1",
    "port": 5005
  }
]
```

选择该配置附加。`suspend=y` 会在调试器连接前等待；需要应用立即运行时改为
`suspend=n`。这里的 5005 是调试端口，不是 HTTP 服务端口。JDK
8 的地址语法与现代 JDK 有差异，应按实际 JDK 调整。

### 8.7 运行打包后的 JAR

```cmd
mvnw.cmd -B package -DskipTests
"D:\develop\java\jdk-21.0.11\bin\java.exe" -Xms128m -Xmx512m -jar target\demo-0.0.1-SNAPSHOT.jar --spring.profiles.active=dev --server.port=8081
```

JAR 名称必须换成实际产物。JVM 参数在 `-jar`
之前，应用参数在 JAR 文件之后。只需要运行时，也可以将这条 Java 命令拆成
`command` 和 `args` 保存为任务。

## 9. Java 多模块与多服务项目

### 9.1 典型目录

```text
demo-parent/
├─ pom.xml                 聚合/父 POM
├─ mvnw.cmd
├─ .mvn/
├─ .lineloft/
├─ common/
│  └─ pom.xml              公共库
├─ api/
│  ├─ pom.xml              Spring Boot 应用
│  └─ src/main/java/.../ApiApplication.java
└─ worker/
   ├─ pom.xml              另一个应用
   └─ src/main/java/.../WorkerApplication.java
```

打开 `demo-parent`。父 POM 的
`modules`、模块依赖和构建插件应由项目正确声明，编辑器不会仅凭文件夹自动建立 Maven 依赖关系。

### 9.2 先构建依赖，再只启动目标模块

在根目录执行：

```cmd
mvnw.cmd -B -pl api -am install -DskipTests
mvnw.cmd -pl api spring-boot:run "-Dspring-boot.run.profiles=dev"
```

- `-pl api` 选择应用模块，也可以使用项目适合的模块路径或坐标写法。
- `-am` 同时构建这个模块在当前 reactor 中依赖的模块。
- 先 `install` 可让后续单模块启动解析到已构建的本地依赖。
- **不要直接对父项目执行 `-am spring-boot:run`。**
  它可能连公共库模块也尝试启动，出现找不到主类等错误。

Maven reactor 的行为见
[Maven 多模块说明](https://maven.apache.org/guides/mini/guide-multiple-modules.html)。

### 9.3 多模块运行任务

```json
[
  {
    "label": "API: Prepare Dependencies",
    "command": "$LINELOFT_WORKTREE_ROOT/mvnw.cmd",
    "args": ["-B", "-pl", "api", "-am", "install", "-DskipTests"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": { "JAVA_HOME": "D:/develop/java/jdk-21.0.11" },
    "shell": { "program": "cmd.exe" },
    "save": "all"
  },
  {
    "label": "API: Run Dev",
    "command": "$LINELOFT_WORKTREE_ROOT/mvnw.cmd",
    "args": [
      "-f",
      "api/pom.xml",
      "spring-boot:run",
      "-Dspring-boot.run.profiles=dev",
      "-Dspring-boot.run.arguments=--server.port=8081"
    ],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": { "JAVA_HOME": "D:/develop/java/jdk-21.0.11" },
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "use_new_terminal": true,
    "allow_concurrent_runs": false
  },
  {
    "label": "API: Tests With Dependencies",
    "command": "$LINELOFT_WORKTREE_ROOT/mvnw.cmd",
    "args": ["-B", "-pl", "api", "-am", "test"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": { "JAVA_HOME": "D:/develop/java/jdk-21.0.11" },
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "test_report": {
      "format": "junit",
      "path": "**/target/surefire-reports/TEST-*.xml"
    }
  }
]
```

第一次先运行 Prepare Dependencies，成功后再运行 Run
Dev。修改公共库后重新准备依赖。测试任务中的 `-am`
会同时运行依赖模块的测试，这是预期行为。

### 9.4 多模块调试配置

```json
[
  {
    "label": "API: Debug Dev",
    "adapter": "Java",
    "request": "launch",
    "mainClass": "com.example.api.ApiApplication",
    "projectName": "api",
    "javaExec": "D:/develop/java/jdk-21.0.11/bin/java.exe",
    "cwd": "$LINELOFT_WORKTREE_ROOT/api",
    "vmArgs": "-Xms128m -Xmx512m",
    "args": ["--spring.profiles.active=dev", "--server.port=8081"],
    "build": "API: Prepare Dependencies"
  }
]
```

该示例依赖上一节同名任务。`cwd`
决定应用读取相对文件的位置；构建任务仍在根目录执行。`projectName`
填实际导入名，不能把父项目名称用于所有子模块。

启动多个服务时，每个服务建立独立的任务和调试标签，分别设置主类、工作目录、HTTP 端口和调试端口。需要同时运行 API 与 worker 时运行不同任务，不必允许同一个 API 任务重复并发。

## 10. Gradle 与 Kotlin DSL 项目

支持识别 `build.gradle` 和 `build.gradle.kts`。优先使用项目
`gradlew.bat`；它固定的是 Gradle 版本，仍需要匹配的 JDK。

CMD 常用操作：

```cmd
cd /d E:\projects\gradle-demo
set "JAVA_HOME=D:\develop\java\jdk-21.0.11"
gradlew.bat --version
gradlew.bat projects
gradlew.bat tasks
gradlew.bat --no-daemon test
gradlew.bat --no-daemon build
gradlew.bat :api:bootRun --args="--spring.profiles.active=dev --server.port=8081"
```

项目必须实际存在 `:api:bootRun`，且使用了对应插件。`build.gradle.kts`
表示构建脚本使用 Kotlin DSL，不代表应用一定是 Kotlin。

当前托管 Java 服务默认关闭 Gradle 导入。需要 Java 语言服务导入 Gradle 项目时，合并：

```json
{
  "lsp": {
    "jdtls": {
      "settings": {
        "java": {
          "import": {
            "gradle": {
              "enabled": true
            }
          }
        }
      }
    }
  }
}
```

保存后重启 Java 服务或重新打开项目，等待导入。JDK、Gradle、插件之间的版本兼容仍由项目约束决定。

任务示例：

```json
[
  {
    "label": "Gradle: Tests",
    "command": "$LINELOFT_WORKTREE_ROOT/gradlew.bat",
    "args": ["--no-daemon", "test"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": { "JAVA_HOME": "D:/develop/java/jdk-21.0.11" },
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "test_report": {
      "format": "junit",
      "path": "**/build/test-results/test/TEST-*.xml"
    }
  }
]
```

直接 Java 调试和 JDWP 附加的方法仍可使用，但主类、项目名和构建前置任务应对应 Gradle 项目。停止不用的 Gradle
daemon 可在相应项目运行 `gradlew.bat --stop`；收起 Lineloft 面板不会停止它。

## 11. Python：本地解释器、venv、Conda、uv

### 11.1 先选择环境管理方式

| 项目情况                                      | 建议按项目原有方式使用 | 在 Lineloft 中选择什么               |
| --------------------------------------------- | ---------------------- | ------------------------------------ |
| 简单脚本，已有独立 Python                     | 明确解释器路径         | 对应 `python.exe`                    |
| `requirements.txt` 项目                       | 为项目创建 venv        | `.venv/Scripts/python.exe`           |
| 已有 `environment.yml`，依赖 Conda 科学计算包 | Conda 环境             | 该环境的 `python.exe`                |
| 已有 `pyproject.toml` 和 `uv.lock`            | uv 同步环境            | uv 创建的 `.venv/Scripts/python.exe` |
| 团队另有 Poetry/PDM 等约定                    | 保留原管理方式         | 它实际创建的环境解释器               |

通常一个项目采用一种主要环境管理方式。不要把同一环境一会儿交给 Conda，一会儿交给 uv 重新同步，再用全局 pip 安装来修补。

### 11.2 在界面选择 Python

1. 打开项目的 `.py` 文件。
2. 点击右下角 Python 环境项。
3. 选择发现的环境；没有列出时用添加/浏览入口定位具体 `python.exe`。
4. 等待语言服务更新，再检查导入提示。
5. 通过实际运行任务打印 `sys.executable`，确认应用使用的解释器。

**状态栏选中环境，不代表任意自定义任务中的 `python` 都自动指向它。**
如果任务明确使用某个绝对解释器，或 shell 的 PATH 指向另一套 Python，应用会使用那个解释器。下面的任务优先显式写清楚路径。

### 11.3 本地 Python 与 venv

先确认用于创建环境的 Python 版本。在已安装相应 Python Launcher 和 Python
3.12 的机器上：

```cmd
cd /d E:\projects\python-demo
py -3.12 -m venv .venv
.venv\Scripts\python.exe -m pip install -r requirements.txt
.venv\Scripts\python.exe -m pip install pytest
.venv\Scripts\python.exe -c "import sys; print(sys.executable)"
.venv\Scripts\python.exe main.py
```

没有 `py` 时，用已安装的 Python 完整路径执行
`-m venv .venv`。已有项目环境时无需重新创建；没有 `requirements.txt`
时跳过对应行，按项目声明安装依赖。开发依赖已经在项目文件中声明时，按项目方式安装即可，不必重复单独安装 pytest。

CMD 激活和退出：

```cmd
.venv\Scripts\activate.bat
python -c "import sys; print(sys.executable)"
deactivate
```

PowerShell 激活方式为：

```powershell
.\.venv\Scripts\Activate.ps1
```

不依赖激活脚本，也可以在 PowerShell 中直接执行：

```powershell
& '.\.venv\Scripts\python.exe' main.py
```

激活主要是调整当前终端环境。直接使用环境里的 `python.exe`
同样可以运行程序和安装包。机制见
[Python venv 文档](https://docs.python.org/3/library/venv.html)。

### 11.4 venv 运行和测试任务

假设项目入口为 `main.py`，环境为项目根目录 `.venv`：

```json
[
  {
    "label": "Python: Show Interpreter",
    "command": "$LINELOFT_WORKTREE_ROOT/.venv/Scripts/python.exe",
    "args": ["-c", "\"import sys; print(sys.executable); print(sys.version)\""],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" }
  },
  {
    "label": "Python: Run",
    "command": "$LINELOFT_WORKTREE_ROOT/.venv/Scripts/python.exe",
    "args": ["main.py", "--port", "8000"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": { "APP_ENV": "dev", "PYTHONUNBUFFERED": "1" },
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "allow_concurrent_runs": false
  },
  {
    "label": "Python: Pytest",
    "command": "$LINELOFT_WORKTREE_ROOT/.venv/Scripts/python.exe",
    "args": ["-m", "pytest", "-q", "--junitxml=reports/pytest.xml"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "test_report": { "format": "junit", "path": "reports/pytest.xml" }
  }
]
```

`--port 8000`
只是应用参数示例，只有程序实际支持该参数时才保留。项目使用包入口时，把 `main.py`
改成 `-m`、`your_package` 两个参数。

希望任务跟随状态栏解释器时，可以单独使用：

```json
[
  {
    "label": "Python: Run Current File With Selected Environment",
    "command": "$LINELOFT_CUSTOM_PYTHON_ACTIVE_LINELOFT_TOOLCHAIN",
    "args": ["$LINELOFT_FILE"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all"
  }
]
```

运行时先激活 `.py`
文件并选择解释器；当前是设置页或其他语言文件时，不要依赖 Python 专属变量一定存在。

### 11.5 Python 调试

```json
[
  {
    "label": "Python: Debug Main",
    "adapter": "Debugpy",
    "request": "launch",
    "python": "$LINELOFT_WORKTREE_ROOT/.venv/Scripts/python.exe",
    "program": "$LINELOFT_WORKTREE_ROOT/main.py",
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "args": ["--port", "8000"],
    "env": { "APP_ENV": "dev", "PYTHONUNBUFFERED": "1" },
    "console": "integratedTerminal",
    "justMyCode": true
  },
  {
    "label": "Python: Debug Pytest",
    "adapter": "Debugpy",
    "request": "launch",
    "python": "$LINELOFT_WORKTREE_ROOT/.venv/Scripts/python.exe",
    "module": "pytest",
    "args": ["-q", "tests/test_example.py"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "console": "integratedTerminal",
    "justMyCode": true
  }
]
```

`program` 用于脚本路径，`module` 相当于
`python -m ...`，同一个配置选一种。测试路径换成实际文件。

FastAPI 使用 uvicorn 时，可以选择 `module: "uvicorn"`，`args` 使用
`app.main:app`、`--host`、`127.0.0.1`、`--port`、`8000`
等实际参数。初次断点验证先不加自动重载，避免父子进程切换影响观察。

`justMyCode: true` 主要查看自己的代码，需要进入依赖库时改为
`false`。字段含义参见
[Debugpy 配置](https://github.com/microsoft/debugpy/wiki/Debug-configuration-settings)。普通托管启动不要求手动往每个项目安装 debugpy；下面自行启动 debugpy 服务的附加方案则需要目标环境中有这个包。

### 11.6 Conda 环境

在已经初始化 Conda 的终端或 Miniconda Prompt 中：

```cmd
conda env list
conda create -n demo-py python=3.12 pip
conda activate demo-py
python -c "import sys; print(sys.executable)"
python -m pip install -r requirements.txt
python main.py
```

已有 `environment.yml` 的项目优先使用：

```cmd
conda env create -f environment.yml
conda env list
```

环境名称以文件内容为准。环境已经存在时按项目要求更新，不要反复执行创建命令。将
`conda env list` 显示的环境路径与 `sys.executable`
对照，再在 Lineloft 选择对应解释器。

不依赖当前终端激活状态的启动方法：

```cmd
"D:\develop\miniconda3\Scripts\conda.exe" run --no-capture-output -n demo-py python main.py
```

对应任务：

```json
[
  {
    "label": "Conda: Run",
    "command": "D:/develop/miniconda3/Scripts/conda.exe",
    "args": [
      "run",
      "--no-capture-output",
      "-n",
      "demo-py",
      "python",
      "main.py"
    ],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all"
  },
  {
    "label": "Conda: Pytest",
    "command": "D:/develop/miniconda3/Scripts/conda.exe",
    "args": [
      "run",
      "--no-capture-output",
      "-n",
      "demo-py",
      "python",
      "-m",
      "pytest",
      "--junitxml=reports/conda-pytest.xml"
    ],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "test_report": { "format": "junit", "path": "reports/conda-pytest.xml" }
  }
]
```

使用环境目录而非名字时，把 `-n demo-py` 换为 `-p` 和实际环境目录。

某些 Conda 包依赖激活脚本设置的 DLL 搜索路径或其他变量。只选 `python.exe`
不一定等价于完整激活：出现“终端能运行、调试缺 DLL”时，先用 `conda run`
验证，再选择从已激活环境启动 Lineloft，或使用下一节的附加调试。

参见
[Conda 环境管理](https://docs.conda.io/projects/conda/en/stable/user-guide/tasks/manage-environments.html)
和
[conda run](https://docs.conda.io/projects/conda/en/stable/commands/run.html)。

### 11.7 Conda 中启动后附加 Python 调试

在项目目录执行，确保 `demo-py` 是目标环境：

```cmd
conda run -n demo-py python -m pip install debugpy
conda run --no-capture-output -n demo-py python -m debugpy --listen 127.0.0.1:5678 --wait-for-client main.py
```

然后使用：

```json
[
  {
    "label": "Python: Attach 5678",
    "adapter": "Debugpy",
    "request": "attach",
    "connect": { "host": "127.0.0.1", "port": 5678 },
    "justMyCode": true
  }
]
```

此时环境由 Conda 启动过程建立，Lineloft 连接已经运行的 Python 进程。附加结束后应用是否继续运行取决于断开方式；需要结束服务时回到启动终端停止它。

### 11.8 uv 项目

未安装 uv 时，先按
[uv 官方安装说明](https://docs.astral.sh/uv/getting-started/installation/)
选择 Windows 安装方式。安装完成后重新打开终端和 Lineloft，确认 `uv --version`
可执行；安装 uv 本身和为项目执行 `uv sync` 是两个步骤。

已有 `pyproject.toml` 和 `uv.lock` 的项目：

```cmd
cd /d E:\projects\uv-demo
uv --version
uv sync --locked
uv run --locked python -c "import sys; print(sys.executable)"
uv run --locked python main.py
uv run --locked python -m pytest --junitxml=reports/uv-pytest.xml
```

测试命令要求 pytest 已经声明并同步到环境。`--locked`
要求现有锁文件与项目声明一致，不一致时会报错而不是静默改锁；团队确实需要更新依赖时再有意识地修改声明和锁文件。

只有创建全新项目时才使用下面的初始化步骤：

```cmd
mkdir uv-demo
cd uv-demo
uv init
uv python pin 3.12
uv add requests
uv add --dev pytest
uv sync
```

之后在 Lineloft 选择项目的 `.venv\Scripts\python.exe`。通常提交
`pyproject.toml`、`uv.lock` 和团队使用的 Python 版本声明，不提交 `.venv`。

任务示例：

```json
[
  {
    "label": "uv: Run",
    "command": "uv",
    "args": ["run", "--locked", "python", "main.py"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all"
  },
  {
    "label": "uv: Pytest",
    "command": "uv",
    "args": [
      "run",
      "--locked",
      "python",
      "-m",
      "pytest",
      "--junitxml=reports/uv-pytest.xml"
    ],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "test_report": { "format": "junit", "path": "reports/uv-pytest.xml" }
  }
]
```

`uv` 不在 Lineloft 继承的 PATH 中时，将 `command` 改成 `where uv`
查到的完整路径。调试可以直接采用第 11.5 节的 `.venv` 配置，但要先完成
`uv sync --locked`；调试启动本身不等于替你完成依赖同步。

旧式 requirements 工作流也可使用 `uv venv` 和
`uv pip install -r requirements.txt`。它与 `uv add/sync`
的项目管理方式不同，应按仓库已有约定选择。参考
[uv 项目指南](https://docs.astral.sh/uv/guides/projects/) 与
[同步和锁文件](https://docs.astral.sh/uv/concepts/projects/sync/)。

### 11.9 新终端自动发现 venv

可以配置新终端检测项目中的虚拟环境目录：

```json
{
  "terminal": {
    "shell": { "program": "cmd.exe" },
    "detect_venv": {
      "on": {
        "directories": [".venv", "venv"],
        "activate_script": "default",
        "conda_manager": "auto"
      }
    }
  }
}
```

这项功能面向新建终端的环境检测，不表示任何名字的 Conda 环境都会自动激活。需要确定性时仍使用解释器绝对路径或
`conda run`。

## 12. Node.js、npm、pnpm 与 TypeScript

### 12.1 选择 Node.js 与包管理器

1. 查看项目 README、`package.json` 的 `engines` 和 `packageManager`。
2. 打开 `.js`、`.ts` 或 `.vue` 文件，在状态栏选择合适的 Node.js。
3. 在新终端检查 `node -v`、`node -p "process.execPath"`。
4. 选择仓库规定的包管理器和版本，检查 `npm.cmd -v` 或 `pnpm.cmd -v`。
5. 安装依赖后再运行 scripts。

Node 解释器、npm/pnpm 命令、语言服务使用的托管 Node 是不同对象。状态栏选择 Node 不等于安装 pnpm，也不保证任意外部终端里的 npm 已切换到那套 Node。`packageManager`
声明也不能代替本机准备对应工具。

有些 Node 安装提供 Corepack，有些没有；先检查
`corepack --version`，不要把它当成所有版本都自带的命令。已有团队版本管理工具时继续使用，不要为了使用编辑器换掉现有管理方案。

尚未安装 pnpm 时，可按 [pnpm 官方安装说明](https://pnpm.io/installation)
安装。已有项目应使用其指定版本，例如 npm 安装命令的形式是
`npm.cmd install -g pnpm@版本号`，将“版本号”替换为项目要求。只有新项目且没有版本约束时，才考虑不带版本的
`npm.cmd install -g pnpm`，它会安装当时的默认发行版本。

下文 `pnpm.cmd` 适用于提供该 Windows 启动脚本的安装方式。如果 `where pnpm`
显示的是独立的 `pnpm.exe`，就把示例中的 `pnpm.cmd` 换成 `pnpm.exe`
或它的完整路径，不必另装一套来匹配文档。

### 12.2 如何选择安装命令

| 项目文件                     | 常用方式                             |
| ---------------------------- | ------------------------------------ |
| `package-lock.json`          | `npm.cmd ci`，按锁文件重建依赖       |
| npm 项目尚无锁文件           | `npm.cmd install`，生成/更新锁文件   |
| `pnpm-lock.yaml`             | `pnpm.cmd install --frozen-lockfile` |
| pnpm 项目尚无锁文件          | `pnpm.cmd install`                   |
| `yarn.lock` 或 Yarn PnP 项目 | 按仓库规定的 Yarn 版本和安装方式     |

不要在同一次常规安装中交替运行 npm 和 pnpm，产生两份不同锁文件。`npm ci`
会重新建立 `node_modules`，其行为与普通增量安装不同。说明见
[npm ci](https://docs.npmjs.com/cli/v10/commands/npm-ci/)。

### 12.3 启动 npm / pnpm scripts

在 `package.json` 所在目录运行：

```cmd
cd /d E:\projects\web-demo
npm.cmd run
npm.cmd run dev
npm.cmd run build
npm.cmd run test
```

`npm run` 可列出项目提供的 scripts。只有 `package.json` 定义了
`dev`、`build`、`test`，对应命令才可使用；并非每个项目都叫这些名字。

传参数示例：

```cmd
npm.cmd run dev -- --port 5173
pnpm.cmd run dev --port 5173
```

npm 的 `--` 将后续参数交给脚本。pnpm 的脚本参数写法参见
[pnpm run](https://pnpm.io/cli/run)，npm 的行为参见
[npm scripts](https://docs.npmjs.com/cli/v10/commands/npm-run-script/)。

### 12.4 Run 面板任务

以下是 pnpm 项目的例子：

```json
[
  {
    "label": "Web: Dev",
    "command": "pnpm.cmd",
    "args": ["run", "dev", "--port", "5173"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": { "APP_ENV": "dev" },
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "use_new_terminal": true,
    "allow_concurrent_runs": false
  },
  {
    "label": "Web: Build",
    "command": "pnpm.cmd",
    "args": ["run", "build"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all"
  }
]
```

npm 项目把 `command` 换为 `npm.cmd`，需要向脚本传参数时在 `args` 中加入分隔用的
`--`。找不到命令时使用 `where pnpm`、`where npm` 检查，或将 `command` 改为对应
`.cmd` 的绝对路径。

### 12.5 JavaScript 服务的启动参数

普通 Node 应用：

```cmd
node --max-old-space-size=512 src\server.js --port 3000
```

`--max-old-space-size` 在脚本路径前，是 Node 参数；`--port`
在脚本之后，是应用参数，只有应用支持它才有作用。此参数只控制 V8 的相关堆限制，不代表 Node 整个进程或 Lineloft 总内存最多 512
MB。

直接调试示例：

```json
[
  {
    "label": "Node: Debug Server",
    "adapter": "JavaScript",
    "type": "node",
    "request": "launch",
    "program": "$LINELOFT_WORKTREE_ROOT/src/server.js",
    "runtimeExecutable": "D:/develop/nvm4j/nodejs/node.exe",
    "runtimeArgs": ["--max-old-space-size=512"],
    "args": ["--port", "3000"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": { "NODE_ENV": "development" },
    "console": "integratedTerminal"
  }
]
```

修改或删除 `runtimeExecutable`
时要有意识地决定是否跟随所选 Node 环境；写死的路径会使此配置始终使用那份 Node。

### 12.6 TypeScript 的编译后调试

对于普通 Node TypeScript 项目，可采用“先编译，再调试 JavaScript 和 source
map”的方式。下面是新建最小项目的配置；现有项目应保留原有构建体系。

`package.json` 最小示例，随后安装团队约定版本的 TypeScript 和 Node 类型包：

```json
{
  "name": "typescript-demo",
  "version": "1.0.0",
  "private": true,
  "type": "module",
  "scripts": {
    "build": "tsc -p tsconfig.json",
    "start": "node dist/main.js"
  }
}
```

新建项目中可执行
`npm.cmd install --save-dev typescript @types/node`；团队已有锁文件时按锁文件安装，不要无意升级依赖。

`tsconfig.json` 示例：

```json
{
  "compilerOptions": {
    "target": "ES2022",
    "module": "NodeNext",
    "moduleResolution": "NodeNext",
    "rootDir": "src",
    "outDir": "dist",
    "sourceMap": true,
    "inlineSources": true,
    "strict": true
  },
  "include": ["src/**/*.ts"]
}
```

调试配置：

```json
[
  {
    "label": "TypeScript: Debug Compiled Main",
    "adapter": "JavaScript",
    "type": "node",
    "request": "launch",
    "program": "$LINELOFT_WORKTREE_ROOT/dist/main.js",
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "runtimeExecutable": "D:/develop/nvm4j/nodejs/node.exe",
    "sourceMaps": true,
    "outFiles": ["$LINELOFT_WORKTREE_ROOT/dist/**/*.js"],
    "console": "integratedTerminal",
    "build": {
      "command": "npm.cmd",
      "args": ["run", "build"],
      "cwd": "$LINELOFT_WORKTREE_ROOT",
      "shell": { "program": "cmd.exe" },
      "save": "all"
    }
  }
]
```

在 `src/main.ts`
的可执行行设置断点。断点为空心或位置不对时，先确认构建成功，`dist/main.js.map`
存在，并且 `program`、`outFiles`
对应本次构建结果。使用 tsx、ts-node、打包器的项目需要对应的加载器或 sourcemap 配置，不能直接照搬
`dist/main.js`。

`sourceMap` 的产物和用途见
[TypeScript 官方配置说明](https://www.typescriptlang.org/tsconfig/sourceMap.html)。

## 13. Vue、前端调试与 JavaScript monorepo

### 13.1 Vue/Vite 项目的日常流程

1. 打开项目根目录并按锁文件安装依赖。
2. 打开 `.vue` 文件，等待 Vue/TypeScript 语言服务准备完成。
3. 运行项目的 `dev` script。
4. 在终端确认实际监听地址，例如 `http://localhost:5173`。
5. 在浏览器检查页面，回到编辑器修改 `.vue` 文件。
6. 发布前运行项目的类型检查、测试和构建脚本。

Vite 的开发启动不等于完整类型检查；项目使用 `vue-tsc` 时，按项目脚本执行它。参见
[Vite 指南](https://vite.dev/guide/)。

### 13.2 浏览器断点调试

先运行 Vite，再启动浏览器调试。以下示例使用本机 Chrome 的常见安装路径；如果本机路径不同，需要修改：

```json
[
  {
    "label": "Vue: Debug Browser",
    "adapter": "JavaScript",
    "type": "pwa-chrome",
    "request": "launch",
    "url": "http://localhost:5173",
    "webRoot": "$LINELOFT_WORKTREE_ROOT",
    "runtimeExecutable": "C:/Program Files/Google/Chrome/Application/chrome.exe",
    "sourceMaps": true
  }
]
```

打开需要调试的组件，在 `<script>` 或 `<script setup>`
中的可执行代码设置断点，再在调试浏览器中触发相应操作。模板、样式或未执行的分支不一定存在可停靠位置。

不要把 `npm run dev` 放到调试配置的 `build`
中，它通常不会退出。服务端渲染项目有浏览器和 Node 服务端两部分，应为两者建立不同调试配置；`.vue`
不能直接当成 Node 的 `program` 执行。

### 13.3 Vitest 报告任务

项目已经安装 Vitest 时：

```json
[
  {
    "label": "Web: Vitest Report",
    "command": "pnpm.cmd",
    "args": [
      "exec",
      "vitest",
      "run",
      "--reporter=junit",
      "--outputFile=reports/vitest.xml"
    ],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "test_report": { "format": "junit", "path": "reports/vitest.xml" }
  }
]
```

这里直接执行项目安装的 Vitest，不依赖 script 额外的参数转发。npm 项目也可使用已有
`test` script 加 `--` 转发对应参数。验收一次性测试时使用
`run`，不要用持续等待变更的 watch 模式来判断任务是否完成。

报告参数见 [Vitest reporters](https://vitest.dev/guide/reporters.html)。

### 13.4 pnpm workspace

典型结构：

```text
web-workspace/
├─ package.json
├─ pnpm-workspace.yaml
├─ pnpm-lock.yaml
├─ apps/
│  ├─ web/package.json
│  └─ admin/package.json
└─ packages/
   └─ ui/package.json
```

`pnpm-workspace.yaml` 示例：

```yaml
packages:
  - "apps/*"
  - "packages/*"
```

在根目录安装依赖，再按包名运行：

```cmd
pnpm.cmd install --frozen-lockfile
pnpm.cmd --filter @demo/web run dev
pnpm.cmd --filter @demo/web... run build
```

`@demo/web` 来自子项目 `package.json` 的 `name`，不是默认等于目录名。过滤器尾部
`...` 包含相关依赖包，应确认这些包存在需要的构建脚本。规则见
[pnpm filtering](https://pnpm.io/filtering)。

任务可以采用根目录过滤方式：

```json
[
  {
    "label": "Monorepo: Web Dev",
    "command": "pnpm.cmd",
    "args": ["--filter", "@demo/web", "run", "dev"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "use_new_terminal": true
  }
]
```

或者设置 `cwd` 为
`$LINELOFT_WORKTREE_ROOT/apps/web`，直接运行该包的脚本。两种方式选一种并保持一致。浏览器调试的
`webRoot` 也应对应真正的应用源码根，例如 `apps/web`。

### 13.5 Yarn PnP 与环境文件

Yarn PnP 项目没有传统
`node_modules`，构建、语言服务和调试器各自需要正确理解解析方式。应使用仓库指定的 Yarn 版本、项目提供的 SDK/编辑器集成和启动命令。终端构建通过不等于所有补全和调试功能已经兼容；当前不能承诺任意 PnP、任意插件组合都可直接使用。

`.env`
的读取由应用框架或启动方式决定，普通 npm 任务不会统一替所有程序加载它。Vite 等工具暴露给浏览器的环境变量可能进入前端产物，不应把服务端密钥放到前端公开变量中。

## 14. Go：SDK、模块、运行与调试

### 14.1 选择 Go SDK

打开 `.go` 文件，在右下角运行环境中选择本地 Go SDK。目录选择指向包含
`bin\go.exe` 的 SDK 根目录。

Lineloft 可管理语言服务和调试器，不意味着每台机器已经安装项目所需的 Go
SDK。检查：

```cmd
go version
go env GOROOT GOPATH GOMOD GOWORK GOPROXY GOTOOLCHAIN
```

没有 SDK 时，按 [Go 官方安装说明](https://go.dev/doc/install)
安装项目需要的版本，再重新打开终端检查。已有多版本管理工具时沿用原工具，并在 Lineloft 选择对应 SDK。

Go modules 项目不必放到 GOPATH 下。`GOROOT` 是 SDK 目录，`GOPATH`
是工作区/缓存相关路径，不要互相填写。标准安装通常不需要手工覆盖 `GOROOT`。

项目 `go.mod` 的 Go 版本和 `toolchain`
声明可能触发工具链选择/下载。离线场景需提前准备；临时设置 `GOTOOLCHAIN=local`
会限制使用本地工具链，版本不满足时会失败，不是兼容所有版本的开关。

### 14.2 常用命令

假设入口目录为 `cmd/api`：

```cmd
cd /d E:\projects\go-demo
go mod download
go run ./cmd/api
go test ./...
go build -o api.exe ./cmd/api
```

`go mod tidy` 会调整 `go.mod` 和
`go.sum`，适合有意维护依赖时使用，不必作为每次打开项目的动作。

### 14.3 Go 任务配置

```json
[
  {
    "label": "Go: Run API",
    "command": "go",
    "args": ["run", "./cmd/api"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "env": { "APP_ENV": "dev" },
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "use_new_terminal": true,
    "allow_concurrent_runs": false
  },
  {
    "label": "Go: Test All",
    "command": "go",
    "args": ["test", "-json", "./..."],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "test_report": { "format": "go_json" }
  },
  {
    "label": "Go: Build API",
    "command": "go",
    "args": ["build", "-o", "api.exe", "./cmd/api"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all"
  }
]
```

Go 的结构化测试结果直接读取 `go test -json` 输出，所以这里不写报告
`path`。希望强制重新执行而不是使用 Go 的测试缓存时，在参数中增加 `-count=1`。

### 14.4 Go 调试

```json
[
  {
    "label": "Go: Debug API",
    "adapter": "Delve",
    "request": "launch",
    "mode": "debug",
    "program": "$LINELOFT_WORKTREE_ROOT/cmd/api",
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "args": ["--port", "8080"],
    "env": { "APP_ENV": "dev" },
    "stopOnEntry": false
  },
  {
    "label": "Go: Debug Package Tests",
    "adapter": "Delve",
    "request": "launch",
    "mode": "test",
    "program": "$LINELOFT_WORKTREE_ROOT/internal/service",
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "args": ["-test.run", "TestExample"]
  }
]
```

应用参数、包目录和测试名均需替换。Delve 的 `debug`
模式会为调试构建程序，不需要把 `go run` 当成它的前置任务。

如果 Delve 报 Go 版本不支持，应检查 Go
SDK 与调试器版本组合，不能把关闭版本检查作为默认修复方式。本轮验证使用过 Go
1.25.0、gopls 0.20.0、Delve 1.25.2；其他版本需按具体项目复核。

### 14.5 `go.work` 多模块

例如仓库包含 `app/go.mod` 和 `shared/go.mod`，在父目录创建工作区：

```cmd
go work init ./app ./shared
go test ./app/... ./shared/...
go run ./app/cmd/api
```

已有 `go.work` 时不要重新初始化。根目录本身没有 `go.mod`
时，不能假设从根目录执行 `go test ./...`
总能覆盖所有模块；明确列出工作区模块或进入各模块执行。工作区机制见
[Go workspaces](https://go.dev/doc/tutorial/workspaces)。

## 15. 多语言仓库的配置方法

### 15.1 明确各自的工作目录

例如：

```text
product/
├─ .lineloft/
├─ backend/       Maven / Spring Boot
├─ web/           pnpm / Vue
├─ scripts/       uv / Python
└─ worker/        Go
```

打开 `product`，共享任务放在根目录 `.lineloft`。运行时为每个任务明确
`cwd`，不要让所有命令都默认在根目录找 `pom.xml` 或 `package.json`。

### 15.2 可以直接改造的组合任务

以下假定 backend 有 Wrapper、web 用 pnpm、scripts 已有 uv.lock、worker 有 go.mod：

```json
[
  {
    "label": "Product / Backend: Run",
    "command": "$LINELOFT_WORKTREE_ROOT/backend/mvnw.cmd",
    "args": ["spring-boot:run", "-Dspring-boot.run.profiles=dev"],
    "cwd": "$LINELOFT_WORKTREE_ROOT/backend",
    "env": { "JAVA_HOME": "D:/develop/java/jdk-21.0.11" },
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "use_new_terminal": true
  },
  {
    "label": "Product / Web: Dev",
    "command": "pnpm.cmd",
    "args": ["run", "dev"],
    "cwd": "$LINELOFT_WORKTREE_ROOT/web",
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "use_new_terminal": true
  },
  {
    "label": "Product / Scripts: Run",
    "command": "uv",
    "args": ["run", "--locked", "python", "main.py"],
    "cwd": "$LINELOFT_WORKTREE_ROOT/scripts",
    "shell": { "program": "cmd.exe" },
    "save": "all"
  },
  {
    "label": "Product / Worker: Run",
    "command": "go",
    "args": ["run", "./cmd/worker"],
    "cwd": "$LINELOFT_WORKTREE_ROOT/worker",
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "use_new_terminal": true
  }
]
```

这四项独立运行，不隐含启动先后关系。前端依赖后端时先启动后端；程序端口和数据库等依赖按仓库要求准备。

### 15.3 环境选择与团队共享

- 切换语言源文件后检查右下角环境，不要把当前 Java 环境误认为所有模块共用的全局环境。
- 固定关键任务的 `cwd`；需要可移植配置时由团队约定 PATH、Wrapper 和工具版本。
- 存在多个项目根时，`$LINELOFT_WORKTREE_ROOT`
  指向当前上下文的工作树，不是所有打开文件夹的共同父目录。
- 调试配置中的相对路径、source
  map、Python 包导入和 Java 资源文件都受工作目录影响。
- 项目配置写好后提交到版本库，个人 SDK 路径和凭据单独管理。

## 16. 断点、条件断点与附加调试

### 16.1 一次正常的断点调试

1. 保存源文件，并确认项目能够在没有调试器的情况下运行。
2. 在实际会执行的代码行左侧 gutter 点击设置断点。
3. 从 Run & Debug 选择正确的 **Debug** 配置。
4. 应用启动后执行触发操作，例如发起 HTTP 请求、点击网页按钮或调用函数。
5. 暂停后检查调用栈、局部变量和监视表达式。
6. 使用继续、单步跳过、单步进入、单步跳出控制执行。
7. 完成后停止调试，确认应用进程也按预期退出。

如果只有 Run 任务在运行，没有启动调试器，编辑器中的断点不会自动生效。

### 16.2 条件断点和日志点

通过断点的上下文菜单打开条件编辑入口，填写适合当前语言的表达式。例子：

| 语言                    | 条件示例                           | 前提                                            |
| ----------------------- | ---------------------------------- | ----------------------------------------------- |
| Java                    | `count > 10`                       | `count` 在断点作用域内，项目名和 classpath 正确 |
| Python                  | `count > 10 and user_id == "demo"` | 使用 Python 表达式语法                          |
| JavaScript / TypeScript | `count > 10 && userId === "demo"`  | 断点已绑定到实际运行脚本                        |
| Go                      | `count > 10`                       | 当前 Delve 支持该表达式，变量在作用域内         |

不要把 Python 的 `and`
写进 JavaScript 条件。命中次数条件、日志点和复杂表达式的支持取决于调试适配器，不能将所有高级能力视为各语言完全一致。条件表达式尽量简单，避免调用会改变业务状态的函数。

### 16.3 附加调试速查

| 目标                  | 先启动的监听方式                 | Lineloft 配置                             |
| --------------------- | -------------------------------- | ----------------------------------------- |
| Java / Spring Boot    | JVM JDWP，示例 `127.0.0.1:5005`  | `Java`、`attach`、`hostName`、`port`      |
| Python                | `python -m debugpy --listen ...` | `Debugpy`、`attach`、`connect`            |
| Node.js / 编译后的 TS | `node --inspect-brk=...`         | `JavaScript`、`attach`、`address`、`port` |
| Go 本地进程           | 运行中的目标进程                 | `Delve`、本地 attach、真实 PID            |

不同协议的端口不能混用。例如 Spring Boot 的 HTTP
8080 端口不能用作 Java 调试端口。

### 16.4 Node.js / TypeScript 附加示例

先构建 TypeScript，再在 CMD 启动：

```cmd
npm.cmd run build
node --inspect-brk=127.0.0.1:9229 dist\main.js
```

配置：

```json
[
  {
    "label": "Node: Attach 9229",
    "adapter": "JavaScript",
    "type": "pwa-node",
    "request": "attach",
    "address": "127.0.0.1",
    "port": 9229,
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "sourceMaps": true,
    "outFiles": ["$LINELOFT_WORKTREE_ROOT/dist/**/*.js"]
  }
]
```

`--inspect-brk` 在开始执行前等待调试；`--inspect`
允许先运行。普通 JavaScript 项目按实际源码情况调整或删除
`outFiles`。适配器参数参考
[JavaScript Debug 配置](https://github.com/microsoft/vscode-js-debug/blob/main/OPTIONS.md)。

### 16.5 Go 本地附加

可以使用 Attach 页按进程选择目标。需要固定配置时，下面的 `12345`
必须替换为当前目标进程真实 PID：

```json
[
  {
    "label": "Go: Attach Local Process",
    "adapter": "Delve",
    "request": "attach",
    "mode": "local",
    "processId": 12345,
    "cwd": "$LINELOFT_WORKTREE_ROOT"
  }
]
```

优化后的二进制可能使变量或断点表现受限。为专门调试构建时，可以按项目要求使用
`go build -gcflags="all=-N -l" -o api-debug.exe ./cmd/api`，再启动该产物。

Delve 的 DAP 模式与旧版 headless
RPC 协议不是同一接口。需要远程调试时，应按当前调试器支持的连接方式配置，不要仅因为端口可连通就认为协议匹配。

### 16.6 停止和断开

Launch 会话通常由调试器启动应用；Attach 会话连接的是外部已运行的程序，断开不一定结束业务进程。结束后检查启动终端的状态，必要时在那个终端使用
`Ctrl+C`。

浏览器调试启动的浏览器、Gradle
daemon、用户自己启动的数据库也不应被简单等同于“编辑器残留进程”。排查时看进程归属、命令行和是否仍有工作，而不是只看任务管理器里出现了
`java.exe` 或 `node.exe`。

## 17. 测试结果与失败重跑

### 17.1 打开 Test Results

通过 Tools 或面板的 Open Tool 打开 **Test Results**，也可以在 Actions 中搜索
**tasks: show test
results**。运行声明了报告格式的测试任务后，查看测试套件、通过/失败项和失败信息。

建议按以下顺序处理：

1. 确认测试命令实际执行完毕。
2. 在 Test Results 选择失败用例。
3. 查看断言差异和源位置，跳转到相关文件。
4. 修改代码并保存。
5. 在 Run 面板再次运行同一测试任务。
6. 确认新结果覆盖了这次失败，而不是只看旧报告。

调试一个测试与运行带报告的测试任务是两个操作：通过 Debugpy/Delve 启动测试调试，并不自动等价于生成 Test
Results 所需报告。

### 17.2 支持的报告格式

| 格式        | 常见框架                                        | 配置方式                           |
| ----------- | ----------------------------------------------- | ---------------------------------- |
| `junit`     | Maven Surefire/Failsafe、Gradle、pytest、Vitest | 指定 XML 文件或 glob               |
| `jest_json` | Jest JSON 输出                                  | 指定 JSON 报告路径                 |
| `go_json`   | `go test -json`                                 | 可直接读取任务输出，不必写文件路径 |

报告路径相对于 **任务的 `cwd`**。例如任务在 `backend`
执行，`target/surefire-reports/...` 也是相对 `backend`，不是相对仓库根目录。

### 17.3 Maven 单元测试与集成测试

单元测试一般由 Surefire 生成：

```json
[
  {
    "label": "Maven: Unit Report",
    "command": "$LINELOFT_WORKTREE_ROOT/mvnw.cmd",
    "args": ["-B", "test"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "test_report": {
      "format": "junit",
      "path": "**/target/surefire-reports/TEST-*.xml"
    }
  },
  {
    "label": "Maven: Integration Report",
    "command": "$LINELOFT_WORKTREE_ROOT/mvnw.cmd",
    "args": ["-B", "verify"],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "test_report": {
      "format": "junit",
      "path": "**/target/failsafe-reports/TEST-*.xml"
    }
  }
]
```

第二项需要项目已经配置 Failsafe；仅添加任务不会让不存在的集成测试插件自动出现。这两项未固定
`JAVA_HOME`，使用前确认当前 Java 任务环境，或按前文增加显式配置。

运行指定单元测试可在 Maven 命令加入
`-Dtest=ExampleTest`；多模块时如果其他模块没有该测试，可能触发“没有匹配测试”的错误，应缩小模块范围或按项目的 Surefire 策略处理。

### 17.4 Jest 示例

项目已有 `test` script 调用 Jest 时，完整任务为：

```json
[
  {
    "label": "Jest: JSON Report",
    "command": "npm.cmd",
    "args": [
      "run",
      "test",
      "--",
      "--watch=false",
      "--json",
      "--outputFile=jest-results.json"
    ],
    "cwd": "$LINELOFT_WORKTREE_ROOT",
    "shell": { "program": "cmd.exe" },
    "save": "all",
    "test_report": { "format": "jest_json", "path": "jest-results.json" }
  }
]
```

如果 `test`
实际执行的不是 Jest，不能使用这些 Jest 专有参数。pytest、Vitest、Go 的完整配置分别见第 11、13、14 章。

### 17.5 为什么终端失败了却没有测试报告

常见原因：

- 依赖安装、编译或环境检查阶段已失败，测试框架根本没运行。
- 框架没有启用指定报告格式。
- 报告写到了另一目录，`test_report.path` 与 `cwd` 不匹配。
- 测试处于 watch 模式，任务还没有结束。
- 只有历史报告，没有本次新产物；结果读取会避免把陈旧文件当成新结果。
- 报告过大或结构不支持，需要拆分测试或查看原始文件。当前读取存在大小/用例数量边界，不是无限量报告浏览器。

`test_report`
负责导入已有报告，不能把任意控制台文本自动转换成某个框架的结构化结果。

## 18. Git、搜索与日常编辑

### 18.1 从编辑到 Git 提交

1. 打开包含 `.git` 的项目根目录。
2. 通过 Open Tool 打开 Git。
3. 查看修改文件和差异，确认只有需要提交的改动。
4. 保存源文件并运行相关测试。
5. 暂存需要提交的文件或改动。
6. 输入清晰的提交说明，执行 Commit。
7. 需要同步远端时，再执行相应 Fetch/Pull/Push 操作。

**Commit 创建本地提交，Push 才发送到远端。**
代码通过测试并不表示自动提交；提交也不表示已经部署。

如果 Git 提示目录所有者不同，先核对提示路径是否就是你的仓库，再决定是否信任该目录。认证和凭据由本机 Git 与远端账户配置负责。

### 18.2 分支与工作树

顶部中间的分支/工作树入口可打开对应选择器。切换分支前检查未提交修改；不同 worktree 是不同工作目录，任务的
`cwd` 和项目相对路径也随之变化。

仓库包含多个独立 Git 根时，在 Git 面板确认当前操作的是哪一个，避免在后端仓库中提交本应属于前端仓库的内容。

### 18.3 搜索、跳转与重命名

- Goto 用于定位文件等目标；Actions 用于搜索操作命令。
- Text Search 用于项目全文搜索；当前文件查找由编辑器搜索入口提供。
- 定义跳转、引用查找和符号重命名依赖语言服务及项目导入结果。
- 纯文本替换不会理解语言语义，修改符号时优先使用语言服务提供的重命名能力。
- Java 依赖未解析、Python 解释器选错或 TypeScript
  workspace 根不正确时，先修复环境，再判断跳转是否异常。

<a name="multibuffers"></a>

#### 从搜索结果编辑多个文件

1. 打开 **Text Search**，搜索要修改的文本。
2. 在项目搜索结果的编辑区展开文件，像编辑普通文件一样修改匹配片段。
3. 保存后，修改写入对应的源文件。可以在 Git 面板逐个核对文件差异。

只需查看其中一处的完整上下文时，可以使用 **Open Excerpts** 打开当前片段所在的文件。

### 18.4 格式化、保存与字体

通过 Actions 搜索格式化操作。希望保存时格式化，可在设置页启用，或合并：

```json
{
  "format_on_save": "on"
}
```

仍需项目有可用的格式化器或语言服务支持。Java、Vue、Python 的格式化工具可能需要首次下载或项目依赖，不能只凭开关判断已经配置完成。

Appearance 中的 Editor Font 控制代码字体，Interface Font 控制界面，Terminal Font 控制交互终端，Run & Debug Console Font 控制任务和调试输出。Fleet 的界面字号写入 `workbench_font_size`，Classic 的界面字号写入 `ui_font_size`，编辑器字号写入 `buffer_font_size`。文件编码、CRLF/LF 与代码格式化是不同问题。团队已有
`.editorconfig` 或格式化配置时按项目规范保持一致。

### 18.5 首次使用 Git 时的身份配置

确认已安装 Git，并在项目目录检查：

```cmd
git --version
git status
git config --get user.name
git config --get user.email
```

没有提交身份时，可以只为当前仓库配置，不影响其他项目。将示例值换成自己的提交身份：

```cmd
git config --local user.name "你的提交名称"
git config --local user.email "your-name@example.com"
```

这两个字段是提交作者信息，不是远端登录凭据。推送所需的 SSH
key、凭据管理器或令牌仍按远端平台的登录方式配置。

## 19. 性能、离线使用与服务管理

### 19.1 内存应该怎样理解

需要区分以下几部分：

1. Lineloft 界面和编辑器主进程。
2. Java、Python、TypeScript、Vue、Go 等语言服务。
3. 调试适配器和被调试程序。
4. Maven、Gradle、测试进程和开发服务器。
5. 浏览器、数据库等其他工具。

内存占用需要区分编辑器主进程、语言服务和运行中的项目程序。它们随版本、项目大小、打开的语言及后台任务变化，不能用单一空白窗口的数据代表真实项目。

因此，“轻量编辑器约 500 MB”不能等同于“五种语言分析、Spring
Boot、浏览器和测试全部加起来都不超过 500 MB”。JDTLS 的
`max_memory`、Node 的堆参数也都不是整棵进程树的硬上限。

### 19.2 降低资源占用的操作顺序

1. 停止不再使用的运行任务和调试会话。
2. 关闭不需要的项目窗口，减少并行打开的大型仓库。
3. 在闪电/服务状态入口查看哪些语言服务正在运行，按需要停止或重启。
4. 对暂时不用的语言减少活动文件和后台工作；打开的文件、未完成请求可能让服务继续保持活跃。
5. 不需要 Gradle daemon 时通过项目 Wrapper 执行 `--stop`。
6. 降低应用自身的内存配置前，先确认应用是否有足够空间正常工作。

当前服务管理中的资源预算用于管理策略和提示，不应被理解为 Windows 强制内存隔离。隐藏面板、折叠目录、切换主题都不能代替停止后台进程。

### 19.3 首次下载与离线准备

第一次使用某种语言，可能需要准备扩展、语言服务、服务 JDK、调试器或格式化依赖；项目首次构建也可能下载 Maven 构件、Python 包、Node 包或 Go 模块。

离线前建议在相同用户数据配置下分别完成：

- 打开目标语言文件，等待语言服务准备完成。
- 成功构建和运行目标项目。
- 至少启动一次需要使用的调试器。
- 运行需要的格式化、测试流程。
- 保留语言工具缓存和项目包管理器缓存。

此前受限网络验证能使用已缓存的核心服务，但 Emmet 更新和 Java 的部分格式化依赖准备仍可能失败。没有缓存的功能不能凭“编辑器可以启动”推断为离线可用。

### 19.4 网络和仓库配置分别处理

| 下载对象                 | 主要检查位置                               |
| ------------------------ | ------------------------------------------ |
| 编辑器扩展、托管语言工具 | Lineloft 网络设置、通知和日志              |
| Maven 构件               | `settings.xml` 的镜像、代理和凭据          |
| Gradle 依赖              | 项目仓库配置、Gradle 用户配置              |
| Python 包                | pip/uv/Conda 自身的索引、channel、代理配置 |
| npm/pnpm 包              | 项目或用户 `.npmrc`、registry 配置         |
| Go 模块                  | `GOPROXY`、私有模块相关配置                |

公司的代理地址或私服策略应按团队配置；不建议为解决某一次失败直接关闭证书校验。配置 Lineloft 的代理并不自动覆盖所有子进程的包管理器配置。

### 19.5 清理空间时保留什么

先退出需要更新或清理的程序，再按类别处理：

- **安装文件**：保留最新可用安装包和必要的恢复入口。
- **Lineloft 源码构建缓存**：只影响重新构建编辑器；不需要开发编辑器时可按构建文档清理，但不要误删当前运行入口。
- **项目构建产物**：如 Java `target`、前端 `dist`，删除后需重建。
- **依赖目录与下载缓存**：如
  `.m2/repository`、`node_modules`、虚拟环境，删除后可能需要重新联网准备。
- **用户数据**：设置、历史、数据库和工具缓存可能在同一数据目录，不应为了释放空间整体删除。

日常开发不需要同时保留多套 Lineloft Debug/Release 构建。具体源码构建目录说明见
[源码组织](../../README.md#源码组织)。

## 20. 常见问题排查

| 现象                                                       | 优先检查                            | 处理方法                                                       |
| ---------------------------------------------------------- | ----------------------------------- | -------------------------------------------------------------- |
| 顶部最小化/最大化/关闭按钮消失，任务栏看不到               | 是否处于全屏                        | 按 `F11` 退出，再普通最大化                                    |
| 新版启动后看起来仍是旧版                                   | 同一配置是否仍有旧进程              | 保存并正常退出旧窗口，再打开新版                               |
| 设置没有出现在另一个启动入口                               | 是否使用不同 user-data-dir          | 从对应入口的设置页检查实际配置                                 |
| Files 点多个文件只有一个标签                               | 预览标签                            | 双击保留，或关闭项目面板预览标签设置                           |
| Run 找不到自动发现的任务                                   | 打开的根目录和活动文件              | 打开源文件，核对构建文件位置，必要时加自定义任务               |
| `mvn` 不是内部或外部命令                                   | PATH 或 Maven 未安装                | 用本地 `mvn.cmd` 绝对路径，或项目 Wrapper                      |
| Wrapper 第一次启动失败                                     | 下载网络、JDK、Wrapper 文件是否完整 | 检查 `.mvn/wrapper` 和版本输出，不把它当作已离线安装的 Maven   |
| Maven 使用错 JDK                                           | `mvn -version` 中的 Java home       | 修改当前任务的 `JAVA_HOME`，新建终端后复核                     |
| 终端 Maven 成功，编辑器大量依赖报红                        | JDTLS 的 Maven 设置、项目导入       | 同步 `userSettings`，打开根 POM 所在项目，等待/重启导入        |
| Java 服务提示 JDK 版本过低                                 | 服务 JDK 低于该 JDTLS 版本的要求    | 选择托管服务 JDK，或为 JDTLS 1.60.0 指定本地 JDK 21 或更新版本 |
| `invalid target release` / `release version not supported` | 构建 JDK 与编译目标                 | 选择支持目标 release 的编译 JDK或项目 toolchain                |
| 多模块启动提示找不到 main class                            | 公共库是否被当作应用启动            | 先 `-pl api -am install`，再仅启动 api                         |
| Java 调试找不到主类                                        | 主类全名、projectName、构建结果     | 核对 Java 导入名，成功构建对应模块，必要时使用 JDWP 附加       |
| 修改 JVM 内存参数无效                                      | 参数传给了 Maven 还是应用           | 区分 MAVEN_OPTS、Boot jvmArguments、debug vmArgs               |
| `Address already in use`                                   | 旧服务是否仍在运行                  | 停止原任务，或明确改用另一个端口                               |
| Python 导入包失败                                          | 实际 `sys.executable`               | 用该解释器执行 `-m pip`，不要给另一个 Python 安装包            |
| 选了 Python 环境，任务仍用 base                            | 任务 command 和终端 PATH            | 使用环境绝对路径或 Python 专属任务变量                         |
| Conda 包在调试中缺 DLL                                     | 环境是否完整激活                    | 用 `conda run` 验证，必要时附加调试                            |
| uv 提示锁文件不一致                                        | pyproject.toml 与 uv.lock           | 按项目规则更新锁文件，或恢复正确版本；不要直接掩盖错误         |
| `npm.ps1` 被 PowerShell 拦截                               | 实际执行的是 PowerShell shim        | 使用 `npm.cmd`，任务可指定 CMD                                 |
| pnpm 命令不存在                                            | 包管理器是否安装、是否在 PATH       | 使用团队规定的 pnpm 安装和版本，或明确可执行文件路径           |
| `npm run dev` 提示 missing script                          | package.json 是否有该 script        | 执行 `npm run` 查看；切到真正应用目录                          |
| TypeScript/Vue 断点为空心                                  | sourcemap、实际执行脚本、webRoot    | 构建最新产物，核对 outFiles/webRoot，触发目标代码              |
| 前端页面能打开，但类型错误没发现                           | dev 服务是否做类型检查              | 运行项目的 typecheck/build 脚本                                |
| Go 提示找不到主模块                                        | cwd、go.mod、go.work                | 进入模块目录或明确 go.work 模块路径                            |
| Go 调试器拒绝当前 Go 版本                                  | SDK 与 Delve 兼容                   | 使用已支持的版本组合，不默认跳过版本检查                       |
| 测试命令失败，Test Results 是空的                          | 是否在编译阶段失败、报告路径        | 查看终端，核对报告格式和任务 cwd                               |
| 测试一直不结束                                             | 是否 watch 模式                     | 换一次性运行参数，如 `vitest run`                              |
| 收起底部后内存仍高                                         | 终端/LSP/服务是否仍在运行           | 分别停止实际工作，不把隐藏面板当作结束进程                     |
| 无法在 Gradle 项目补全 Java                                | 导入开关、JDK 和 Gradle 兼容        | 开启项目需要的 Gradle 导入，再检查日志                         |
| Java 服务崩溃后仍异常                                      | 闪电状态与日志、失败原因            | 先重启对应服务；持续异常时保存日志并重新打开项目               |
| 全局搜索/语言分析明显慢                                    | 大型生成目录和实际工作区范围        | 按项目需要配置搜索/文件排除，避免把所有构建产物当源码          |

### 20.1 一次有效的故障信息记录

准备以下信息通常比反复重装更有用：

1. Lineloft 使用哪个安装包/启动入口，是否自定义数据目录。
2. 打开的项目根目录和相关构建文件名称。
3. 在实际运行环境中的版本输出，例如
   `mvn -version`、`sys.executable`、`node -v`、`go version`。
4. 失败任务的 `command`、`args`、`cwd`，以及已去掉凭据的环境配置。
5. 终端第一处关键错误和 Lineloft 同一时间的日志。
6. 问题发生在普通 Run、启动调试还是 Attach。

日志路径见第 3 章。不要一开始就删除整个用户数据目录，否则会同时丢失排查线索和已下载工具。

## 21. 首次配置验收清单

### 21.1 Java / Spring Boot

- [ ] 打开的是根项目，不是单独的源码子目录。
- [ ] `mvnw.cmd -version` 或本地 `mvn -version` 显示正确 JDK。
- [ ] Maven 构建所用设置和 Java 导入所用设置一致。
- [ ] `test` 或项目约定构建成功，依赖可解析。
- [ ] Java 文件补全、定义跳转正常。
- [ ] Run 启动成功，实际 HTTP 请求返回预期结果。
- [ ] Debug 能在业务代码断点暂停，能查看变量。
- [ ] 多模块配置只启动应用模块，公共库先构建。
- [ ] 测试报告显示结果；修改一个测试相关逻辑后重跑结果会更新。
- [ ] 停止运行后端口释放，不需要靠重启电脑解决端口占用。

### 21.2 Python

- [ ] 选定 venv、Conda 或 uv 的一种主要工作流。
- [ ] 状态栏解释器和实际 `sys.executable` 符合预期。
- [ ] 依赖安装到目标环境，普通运行成功。
- [ ] 调试使用同一环境，断点可命中。
- [ ] pytest 生成本次 XML，Test Results 能展示失败和通过。
- [ ] Conda 的特殊 DLL/激活依赖已经单独检查。

### 21.3 TypeScript / Vue

- [ ] Node 与包管理器版本满足项目要求。
- [ ] 只按仓库规定的锁文件安装依赖。
- [ ] 能列出并运行真实存在的 scripts。
- [ ] dev、类型检查、测试、build 各自成功。
- [ ] TS sourcemap 或 Vue 浏览器断点可命中。
- [ ] monorepo 的 cwd、包名过滤器和 webRoot 正确。
- [ ] 停止开发任务后，不再保留无用的开发服务器。

### 21.4 Go

- [ ] Go SDK、gopls、Delve 的版本组合可用。
- [ ] `go env GOMOD GOWORK` 对应当前项目。
- [ ] 运行、构建、`go test -json` 成功。
- [ ] Delve 能命中断点并查看变量。
- [ ] 多模块测试覆盖明确列出的模块。

### 21.5 完整日常流程

对于每个项目，按以下闭环验收一次：

```text
打开项目
  → 选择环境
  → 安装/同步依赖
  → 编辑并保存
  → Run 验证输出
  → Debug 命中断点
  → 执行测试并定位失败
  → 修改代码后重跑
  → 检查 Git 差异并提交
  → 停止任务和调试，确认服务退出
```

这份清单用于验收你的项目，不能用一个小样例通过来代替所有业务项目的兼容性检查。

## 22. macOS/Linux 差异、当前范围与参考资料

### 22.1 命令迁移速查

| Windows CMD                  | macOS/Linux 常见写法                          |
| ---------------------------- | --------------------------------------------- |
| `mvnw.cmd`                   | `./mvnw`                                      |
| `gradlew.bat`                | `./gradlew`                                   |
| `.venv\Scripts\python.exe`   | `.venv/bin/python`                            |
| `.venv\Scripts\activate.bat` | `source .venv/bin/activate`，适用于相应 shell |
| `npm.cmd`、`pnpm.cmd`        | `npm`、`pnpm`                                 |
| `set "JAVA_HOME=..."`        | `export JAVA_HOME="..."`                      |
| `set "PATH=...;%PATH%"`      | `export PATH="...:$PATH"`                     |
| `where java`                 | `command -v java`                             |
| `cmd.exe` 任务 shell         | 使用系统实际 shell，不保留 Windows 的 cmd.exe |
| `D:/...`、`E:/...`           | 对应机器真实的绝对路径                        |

JDK 的目录结构、浏览器可执行文件和系统快捷键也不同。项目若维护三平台任务，应按平台配置命令和路径，不能仅把盘符删除就认为完成迁移。

### 22.2 当前版本能力边界

- 本手册的界面和配置格式针对当前 Lineloft，不等同于 JetBrains
  Fleet 的所有功能，也不是 IntelliJ IDEA 配置文档。
- 普通发行构建默认未装配部分 AI、协作、MCP、Notebook、Dev
  Container 入口；不存在的入口不能按其他产品教程推断为可用。
- 当前插件体系不直接等同于 JetBrains 插件或 VS Code VSIX 安装体系。
- 已有五语言 Windows 工作流和部分附加/条件断点验证记录；Gradle/Kotlin
  DSL、Conda、uv、复杂 monorepo/PnP 的覆盖仍受具体版本和项目组合限制。
- 当前没有完成 macOS/Linux 实机完整验收，不能将 Windows 结果推广成三个平台全部通过。
- 最新 Windows
  Release 的安装、启动、关闭、基础性能和服务生命周期已有记录；仍应按第 21 章验证自己的大型业务项目。

### 22.3 本项目文档

- [构建、启动与打包](../../README.md)：源码构建、打包命令与源码目录。
- [项目环境与工具面板](../src/lineloft-project-environments.md)：项目工具链、运行配置和字体设置。
- [发布说明](../../RELEASE_NOTES.md)：下载包与当前验证范围。

### 22.4 配置核对依据

本手册按以下本地实现核对 Lineloft 自身的配置，不直接照搬其他编辑器的配置外壳：

- [任务定义](../../crates/task/src/task_template.rs)：任务字段、shell、保存和报告格式。
- [任务发现](../../crates/project/src/task_discovery.rs)：Maven/Gradle/Go/Node 的发现规则。
- [托管 Java 服务](../../crates/extension_host/src/wasm_host/managed_lsp.rs)：服务 JDK 与内存设置。
- [运行时工具链](../../crates/language/src/toolchain/runtime.rs)：Java/Node/Go 运行时选择。
- [调试会话配置](../../crates/project/src/debugger/dap_store.rs)：调试启动和运行时环境应用。
- [工作台设置](../../crates/settings_content/src/settings_content.rs)：Fleet/Classic 等设置定义。

Maven、Spring
Boot、Python、uv、Conda、npm/pnpm、Vite/Vitest、Go 和调试器的官方资料已在对应章节给出链接。以仓库自身的版本声明和当前工具输出为准；更换工具大版本后应重新核对其参数和兼容性。

<a name="ssh-remote-development"></a>

### 22.5 通过 SSH 打开远程项目

1. 先在本机终端用 `ssh developer@server.example` 确认可以登录。使用非默认端口时加上 `-p` 和端口号。
2. 在 Lineloft 选择 **File → Open Remote… → Connect SSH Server**，输入 SSH 命令，连接后选择项目目录。
3. 已安装并配置 Lineloft 命令行入口时，也可以直接打开远程路径。

```sh
lineloft "ssh://developer@server.example/home/developer/project"
```

连接需要在远程主机上运行与客户端版本和远程主机架构匹配的 Lineloft 服务程序。当前 GitHub Releases 提供桌面安装包，远程程序需从同一源码提交构建。可在远程主机执行 `cargo build --locked --release -p remote_server`，将产物放入远程用户的 `~/.lineloft_server/` 目录，命名为 `lineloft-remote-server-<发行通道>-<客户端完整版本>`。Windows 远程主机的文件名还需带 `.exe`。

出现 `Lineloft remote server packages are not available yet` 时，检查远程程序的文件名、执行权限和目标架构。对照客户端的 `lineloft --version` 输出选择版本。旧的 `--dev-server-token` 启动方式已停止使用。
