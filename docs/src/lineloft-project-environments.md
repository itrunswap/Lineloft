# Lineloft：智能模式、项目环境与运行

这份说明对应新增的 `project_environment` 配置。它把项目识别、环境设置、语言服务、运行和调试连接起来；旧的 `tasks.json`、`debug.json` 和高级语言服务设置继续有效。

## 从界面完成配置 {#getting-started}

1. 打开项目文件夹，等待 Files 文件树完成扫描。
2. 打开 Settings，选择 **Toolchains**。也可以从闪电菜单进入 **Project Toolchains & Smart Mode…**，或在 Run 面板点击 **Project Environment…**。
3. 选择 **Global** 设置默认工具；选择项目标签设置整个项目。Fleet 界面不再提供模块范围下拉框，也不会显示其他窗口的项目。
4. 在 **Detected Projects & Environment** 查看识别出的项目。扫描尚未完成时点击 **Refresh Projects**。
5. 打开 JDK、Maven、Gradle、Node、TypeScript、Python、Go 或包管理器的下拉框。列表显示工具名称、来源和路径；通过 **Add…** 选择本机文件或文件夹，检查通过后保存并应用。
6. 点击 **Inspect Tools & Validate Paths** 检查配置路径，查看编辑器进程 PATH 中能找到的工具。此检查不执行项目脚本，也不下载工具。
7. 打开一个受支持的源文件。智能模式开启且项目受信任时，语言服务按需启动。
8. 在 Run 页选择项目任务；需要断点时使用 Debug、Attach 或 Launch 页。

配置会保存到选定的作用域。Global 不会被项目设置覆盖；子项目只覆盖自己明确填写的字段。

Fleet 界面的 Run、状态栏和源文件相关入口都进入所在项目的根设置。切换正在编辑的模块不会改变设置的保存位置。

工具下拉框先显示 **Add…**，再显示安装候选；候选第一行是名称和来源，第二行是路径。打开时高亮当前识别或选中的工具。长路径会截断，悬浮可查看完整路径。

下拉框的 **Options → Automatic detection** 保存为空字符串；**Options → Restore inherited setting** 或控件右侧的恢复按钮删除当前覆盖。仅打开下拉框或查看设置不会写入覆盖。悬浮在控件上可查看当前路径及自动检测、继承状态。

手动添加的安装记录保存在本机工具库中，可以添加多个版本，跨项目复用。
工具库共享的是可选安装路径，项目选中的版本仍单独保存。
**Options → Forget this saved installation** 只移除工具库记录，不卸载工具，也不修改其他项目的选中值。
修改本机 PATH 后，可点击 **Options → Refresh installed tools** 重新检查；从正在运行的进程继承的环境变量需要重启 Lineloft 才能更新。

JDK、Node、Go 和 Python 的版本检查在后台执行，并设有超时。
Maven/Gradle 通过发行包的 lib 目录读取版本；包管理器检测不会执行 Corepack 下载。
无效安装会显示错误，不会写入选中路径。远程项目继续通过远程 settings.json 配置。

## 识别哪些项目 {#project-detection}

| 文件                                                                     | 识别结果                      | Run 中的自动任务                                                          |
| ------------------------------------------------------------------------ | ----------------------------- | ------------------------------------------------------------------------- |
| `pom.xml`                                                                | Java / Maven                  | Test、Package；明确包含 Spring Boot 且不是聚合 POM 时提供 Spring Boot Run |
| `build.gradle`、`build.gradle.kts`                                       | Java / Gradle                 | Test、Build；根据构建文件中的插件声明提供 bootRun 或 run                  |
| `settings.gradle`、`settings.gradle.kts`                                 | Gradle 根项目                 | 出现在项目列表；任务来自含构建文件的项目                                  |
| `package.json`                                                           | JavaScript / TypeScript / Vue | `scripts` 中的命令，标明所在子项目                                        |
| `pyproject.toml`、`setup.py`、`requirements.txt`、`environment.yml/yaml` | Python                        | pytest 测试与 JUnit 结果报告                                              |
| `go.mod`                                                                 | Go                            | `go test -json ./...`、`go build ./...`                                   |
| `go.work`                                                                | Go 工作区                     | 出现在项目列表；任务来自各个 `go.mod` 模块                                |

识别使用已有文件树，不执行 Maven、Gradle、npm 或项目脚本。忽略依赖目录、虚拟环境和常见缓存目录。不需要先在编辑区打开文件；关闭所有文件后仍能发现工作区任务。

自动发现属于静态识别，不会执行构建脚本来枚举所有动态任务。Spring Boot 插件只在父 POM 中声明、Gradle 使用自定义插件、Python 使用特殊测试入口等情况，继续在 `tasks.json` 中定义明确的命令。

## Global、项目和子项目 {#configuration-scope}

继承顺序是：内置默认值 → Global → 项目根 → 更具体的子项目。

普通多模块项目在项目标签中统一配置一次 JDK、Maven 和其他工具即可。Fleet 设置中的修改保存到项目根的 `.lineloft/settings.json`，无需为每个模块创建设置文件。

已有子文件夹配置继续有效。若某个工具存在局部覆盖，控件下方显示 **subfolder override(s)**；展开后可查看目录和值，点击进入对应的 settings.json。这个入口用于检查已有差异，不会自动生成模块配置或改变项目设置范围。模块没有填写的字段仍继承父级。
Maven 的直接 `<modules>` 声明会把成员归入对应构建根；只有 `<parent>` 关系的嵌套项目仍独立显示。
Node 支持 package.json 的 workspaces 和 pnpm-workspace.yaml 的 packages，包括排除规则。
模块不会各占一个顶层项目标签。已有模块配置仍保留，未覆盖的字段从父级继承。
Maven 的 profile 动态模块、属性表达式和工作区外部模块仍需要完整构建模型；静态概览不会假装已完成 Maven 导入。

- 未填写的字段继承父级。
- **Reset** 删除当前作用域的覆盖，恢复继承。
- 空字符串 `""` 表示在当前作用域重新使用自动检测；它与删除字段不同。
- 相对路径以当前打开的工作区根文件夹为基准。多模块项目推荐通过 Add 选择绝对路径。
- 项目配置写入对应文件夹的 `.lineloft/settings.json`。本机绝对路径不一定适合提交给团队；通用默认路径可以留在 Global。
- 已明确指定的运行命令路径、任务环境变量、Maven `-s`/`--settings` 参数、调试 `javaExec`/`python`/`runtimeExecutable` 优先于项目默认值。

例如，项目根可以设置默认 JDK 和 Maven：

```json [settings]
{
  "project_environment": {
    "smart_mode": true,
    "discover_tasks": true,
    "prefer_wrapper": true,
    "java_home": "D:/develop/java/jdk-21",
    "maven_path": "D:/develop/apache-maven-3.9.16",
    "maven_settings": "D:/develop/maven-settings.xml"
  }
}
```

这些路径是示例，需换成本机安装路径。一个旧模块只需在自己的 `.lineloft/settings.json` 中覆盖 JDK：

```json [settings]
{
  "project_environment": {
    "java_home": "D:/develop/java/jdk-17"
  }
}
```

它仍继承 Maven 路径和 settings.xml。前端模块可以单独设置 Node 与包管理器：

```json [settings]
{
  "project_environment": {
    "node_path": "D:/develop/nodejs/node.exe",
    "package_manager": "pnpm"
  }
}
```

## Java、Maven 与 Gradle {#java-build-tools}

**Project JDK** 影响项目分析、构建的 `JAVA_HOME` 和 Java 应用调试。Java 语言服务本身可能要求更高版本 JDK，其服务运行环境保持独立。例如，Java 8 项目不需要让 JDT LS 自身改用 Java 8 启动。

**Maven Home or Executable** 接受 Maven 安装目录或 `mvn.cmd`/`bin/mvn`。**Maven User Settings** 接受完整的 settings.xml 路径：

- 导入时传给 Java 语言服务的 Maven 配置。
- Maven 运行任务中自动补入 `--settings`，已有 `-s`/`--settings` 时保留任务原值。
- Maven 安装路径用于命令行构建。Java 语言服务使用其自己的 Maven 导入组件，不能据此认为它会直接运行所选的 `mvn`。
- 仓库、镜像、认证与本地仓库目录仍配置在 Maven settings.xml 中。

默认 **Prefer Project Wrapper** 开启。自动发现的 Maven/Gradle 任务先找当前项目的 Wrapper，再向工作区根查找。希望使用本机 Maven/Gradle 时关闭此选项。

运行参数仍由任务负责，例如：

```json
[
  {
    "label": "Backend: development",
    "command": "mvn",
    "args": [
      "spring-boot:run",
      "-Dspring-boot.run.profiles=dev",
      "\"-Dspring-boot.run.jvmArguments=-Xms128m -Xmx512m\""
    ],
    "cwd": "$LINELOFT_WORKTREE_ROOT/backend",
    "save": "all"
  }
]
```

此任务可使用项目配置中的 Maven 和 JDK。聚合多模块工程先用 Maven 的 `-pl`、`-am` 构建依赖模块，再启动含主类的应用模块；项目环境设置不会自动改变 Maven 的模块构建语义。

## Python、Node 和 Go {#other-languages}

| 设置                 | 应选择的内容                                                                       | 生效位置                                                  |
| -------------------- | ---------------------------------------------------------------------------------- | --------------------------------------------------------- |
| Python Interpreter   | `.venv/Scripts/python.exe`、Conda 环境的 `python.exe`，或 Unix 环境的 `bin/python` | Python 任务、调试启动与 Pyright/BasedPyright 的解释器配置 |
| Node.js Executable   | `node.exe` 或 `bin/node`                                                           | Node 任务、Node 调试与工具查找 PATH                       |
| Package Manager      | `npm`、`pnpm`、`yarn`、`bun` 或可执行文件路径                                      | 自动发现的 package.json scripts                           |
| Go SDK or Executable | Go SDK 目录或 `go.exe`/`bin/go`                                                    | Go 任务与调试器的工具查找环境                             |

Python 未指定解释器时，自动测试任务先检查 `uv.lock`，存在时使用 `uv run python`；否则优先使用已有 `.venv`，再回退到 PATH 中的 Python。指定解释器后，自动测试直接使用该解释器。Conda/uv 环境需要先创建并安装项目依赖；选择解释器不会执行环境创建或依赖安装。

包管理器未指定时，从项目向工作区根查找 `packageManager` 与锁文件。因此 monorepo 子包可以继承根目录的 pnpm/yarn 设置。依赖安装、PnP SDK 生成和浏览器调试地址继续由对应工具和调试配置负责。

底部工具链区域若显示来自项目设置的工具，点击后进入对应设置。明确选择 **Automatic detection** 后，旧工具链选择器的缓存不再覆盖该作用域；恢复继承且没有父级覆盖时，保留原有工具链选择行为。

TypeScript 编译器与 Node 解释器是两项独立设置。**TypeScript Compiler** 可以添加 TypeScript 包目录或其 lib 目录，实际保存为含 tsserver.js 的 SDK 目录。项目依赖中的 node_modules/typescript/lib、Yarn 的 .yarn/sdks/typescript/lib 会出现在候选列表。选定 SDK 通过 `project_environment.typescript_sdk` 提供给 vtsls，以及 Vue 使用的 TypeScript 伴随服务。未指定时继续使用原有项目发现与托管回退机制。

## 闪电菜单中的业务状态 {#smart-mode}

1. **Smart Mode**：显示当前项目的智能模式状态；未启动服务、等待信任与已有服务分别显示。识别出的项目列表在 Toolchains 页面查看。
2. **Project Toolchains & Smart Mode…**：进入当前窗口的项目环境设置。**Service Resources & Memory…** 查看内存、资源预算和服务详情，避免在菜单中堆叠长说明。
3. **Checking for Update / Downloading**：检查或获取语言服务及其所需组件。
4. **Starting**：服务正在启动、建立协议连接。
5. **Working**：服务报告了后台工作，例如 Java 导入、依赖解析或索引。显示服务提供的标题、消息和百分比。
6. **Running**：服务进程可用。是否具备某个跳转、反编译或构建模型能力，仍由具体语言服务决定。
7. 服务显示 **Warning / Error** 时展开查看原因。修复网络或环境后，如果当前项目有已打开的对应源文件，可点击 **Retry Service Setup**。Maven 工程也可以直接从工程行重试同步。

**Pause All Services** 只暂停当前会话；**Restart All Services** 恢复或重启服务。它们与写入配置的 Smart Mode 默认值分开。

服务下载完成不等于 Java 项目导入完成。没有进度事件也不能证明整个工程已建立完整索引；检查日志和实际的定义跳转、补全、诊断结果。

### 同步 Maven 项目 {#sync-maven-projects}

打开本地项目后，闪电菜单中的 **Smart Mode for This Project** 控制当前项目。要恢复全局设置，选择 **Manage Services… → Use Global Smart Mode Default**。

父工程和它在 POM 中声明的子模块共用一行。工作区有多个独立 Maven 工程时，从 **Maven Projects…** 选择要同步的工程。保存父 POM 或成员模块的 `pom.xml` 后，Lineloft 会合并短时间内的改动，并向 Java 语言服务请求更新。也可以点击 Maven 行右侧的刷新图标。首次同步可以直接从菜单启动 Java 服务。项目需要已受信任、已启用 Smart Mode 且 Java 服务未暂停。要只使用手动同步，关闭 **Settings → Toolchains → Maven → Sync Maven Projects on Change**。

| 菜单状态        | 含义                                                        |
| --------------- | ----------------------------------------------------------- |
| Detected        | 已找到本地 Maven 构建文件                                   |
| Changes pending | POM 已变化，等待同步                                        |
| Synchronizing…  | 正在启动或联系 Java 服务，提交本次请求                      |
| Sync requested  | Java 服务已接受请求，可在服务进度中查看后续工作             |
| Model available | Java 服务已确认各模块的模型。POM 有变动的模块需再次收到确认 |
| Needs attention | 展开查看 POM 或服务报错。修复后点击 **Retry Maven Sync**    |

### Files 中的标记 {#files-status-indicators}

Fleet 布局在文件行右侧显示 Git 状态。修改显示圆点，新增或未跟踪显示加号。把鼠标移到标记上可查看具体状态。文件图标上的错误或警告来自语言诊断。收起目录时，目录图标汇总其中最高级别的问题。点击小标记可查看该位置的问题。要查看整个工作区的问题，请在命令面板中运行 `diagnostics: deploy`。

## 简洁 Run 弹窗 {#compact-run}

Fleet 界面右上角仍然只有原来的 Run 三角图标。点击打开 **Run & Debug**，依次显示当前窗口的 **Running**、**Recent**、**Saved** 和 **Discovered**；没有内容的分组不显示。

- 点击未运行的配置，或搜索后按 Enter：启动任务或调试配置。
- 点击 Running 中的实例：回到它的输出或调试面板。普通任务默认不并发；再次点击同一任务会显示已有实例。
- Running 行末的红色停止图标：仅停止这一项。两个及以上实例时，弹窗底部提供 **Stop All N**。
- 每行的 **…** 提供编辑、保存自动发现的配置、重启等操作；能匹配到调试配置的任务还提供 **Debug**。附加调试和其他适配器设置从 **Debug / Attach…** 进入。
- Esc、点击弹窗外部、关闭输出面板均不等于停止任务。

**Create Configuration…** 或行末 **Edit Configuration…** 会在中央编辑区打开配置标签页。可以修改名称、命令／入口、工作目录和参数；参数使用 JSON 字符串数组，例如 `["spring-boot:run", "-Dspring-boot.run.profiles=dev"]`。工作目录留空时使用项目上下文。高级选项可覆盖环境变量并允许并发实例。语言专有的 JVM、DAP 和构建选项继续通过 **Edit JSON…** 编辑。

保存仍使用项目的 `.lineloft/tasks.json` 或 `.lineloft/debug.json`，已有全局任务则保存在原文件；不会另建不兼容的运行配置格式。自动发现和外部导入的配置会保存为项目副本。重名、外部修改冲突和未保存的 JSON 编辑会提示处理，避免覆盖其他改动。保存只影响后续启动；现有进程继续使用启动时的参数。

重启普通任务先停止该实例并等待退出，超过 30 秒仍未退出则取消重启。调试实例的 Restart 使用原有调试适配器的重启能力。

### 运行输出

任务默认在输出第一行显示完整启动命令，包含参数；结束时显示实际退出码。`show_command: false` 和 `show_summary: false` 可以分别关闭这两项。

调试器请求在终端启动进程时，显示它实际提供的程序和参数；调试控制台在收到退出事件后显示退出码，连接关闭后显示 `Debugger disconnected.`。由适配器内部启动或附加到已有进程的会话，不会编造启动命令、端口或退出码。

## 工具面板与布局 {#workbench-tools}

左、右、下方区域的 **Open Tool** 和标签栏 **+** 使用同一工具列表。选择 New 中的工具会新建实例；选择 Active 中的条目则回到已有实例。工具标签在同一行横向排列，空间不足时横向滚动。终端会话也直接出现在这一行，不再占用第二层终端标签栏。

| 工具                                              | 功能                                                                                                                                   |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Files、Search、Git、History、Symbols、Breakpoints | 可打开多个视图，使用当前项目的数据；关闭某个视图不关闭其他视图。                                                                       |
| Terminal                                          | 新建终端实例；原有终端会话也显示在统一标签栏。固定标签隐藏关闭按钮，右键可取消固定或关闭。                                             |
| Debug                                             | 选择当前项目的调试会话，查看线程、栈、变量，继续、暂停、单步或停止。多个视图共享已有会话，不会重复启动程序。                           |
| Debugger Console                                  | 独立的调试输出与表达式求值视图，顶部选择会话。求值能力取决于适配器和当前调试状态。                                                     |
| Docker                                            | 使用本机 PATH 中的 Docker CLI 与当前 Docker context；查看容器、刷新、启动、停止、查看最近 200 行日志和 Inspect。需要本机 Docker 可用。 |
| Empty Diff                                        | 左右输入或粘贴文本，两侧高亮对应的删除和新增行；可交换两侧。用于临时比较，关闭后不保存比较内容。                                       |
| Preview                                           | 预览当前 Markdown 文件，随内容更新；切换到另一个 Markdown 文件时跟随切换。这一版不是通用网页浏览器。                                   |
| Solution                                          | 查看识别出的构建根、项目类型及清单文件，打开清单或进入工具链设置；不等同于 IntelliJ 的完整导入模型。                                   |

拖动区域之间的间隙调整大小，悬浮显示细分隔线，按下时高亮。拖到足够靠近边缘时自动收起；可通过顶部对应的面板按钮重新打开。普通打开、收起使用短滑动动画，直接拖动时跟随鼠标。

中央没有文件时使用 Lineloft 欢迎页，可新建文件、打开项目、克隆仓库、打开命令面板，以及选择最近的项目。

## 四类字体设置 {#fonts}

在 Settings 中选择 **Global**，搜索下列名称即可找到设置：

| 范围                                 | 设置入口/搜索词                     | JSON 字段                                            |
| ------------------------------------ | ----------------------------------- | ---------------------------------------------------- |
| 菜单、工具栏、文件树、设置等界面文字 | Appearance → UI Font                | `ui_font_family`、`ui_font_size`                     |
| 代码编辑区                           | Appearance → Buffer Font            | `buffer_font_family`、`buffer_font_size`             |
| 交互终端                             | Terminal → Font                     | `terminal.font_family`、`terminal.font_size`         |
| Run 输出与 Debugger Console          | Terminal → Run & Debug Console Font | `terminal.run_font_family`、`terminal.run_font_size` |

例如，在全局 settings.json 合并以下字段；不要覆盖已有的其他配置：

```json
{
  "ui_font_family": "Segoe UI",
  "ui_font_size": 15,
  "buffer_font_family": "Consolas",
  "buffer_font_size": 14,
  "terminal": {
    "font_family": "Consolas",
    "font_size": 13,
    "run_font_family": "Consolas",
    "run_font_size": 14
  }
}
```

字体必须已安装在本机。运行控制台未配置时继承终端字体，终端未配置时继承编辑器字体。修改后会更新显示，无需重新运行程序。语言服务输出、构建日志中的字符编码由工具本身决定，选择字体不会改变编码。

## 修改配置后如何验证 {#verification}

1. Inspect 检查是否选错目录或文件。
2. 打开目标子项目的源文件，查看底部工具链显示。
3. 闪电菜单中观察启动和后台进度；环境变化会参与语言服务的重建判断。
4. Run 执行一个构建或测试任务，检查终端里显示的命令与结果。
5. Debug 启动调试，确认断点能停住。Attach 使用目标进程自身的运行环境，不重新替换目标进程的解释器/JDK。

已经运行的应用、终端任务和调试会话不会因为修改设置而被替换。终端中的旧任务重跑可能保留当时的命令；改变 Wrapper/包管理器策略后，从 Run 列表重新选择新发现的任务。

## 当前边界与相关说明 {#scope}

这套流程使用 Lineloft/Lineloft 的语言服务和调试适配器，没有接入 Fleet 的 IntelliJ 后端。不同语言的导入、导航、调试能力仍有差异。

本机路径浏览和环境检查面向本地项目。远程项目不能用本机文件选择器配置远程 SDK。Windows、macOS 和 Linux 使用各自的路径与工具安装；当前没有把另外两平台的实机验证视为已经完成。

更多命令和配置格式参见 [Tasks](./tasks.md)、[Environment Variables](./environment.md)、[Java](./languages/java.md) 和 [Debugger](./debugger.md)。
