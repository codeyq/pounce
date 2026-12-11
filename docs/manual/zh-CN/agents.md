# 智能体

[English](../agents.md) · [目录](index.md)

Pounce 内置 MCP 服务器（Model Context Protocol）。会说 MCP 的程序，例如 Claude，可以读项目、剪辑、调色、混音、看自己做出来的画面和数字，以及渲染。它调用的命令和窗口一样，所以它做的你都能自己做，也都能撤销。

要在 Pounce 的窗口里与 Claude 对话，见[助手](assistant.md)。本章讲连接到 Pounce 的程序。

Pounce 自己不调用任何服务。助手读到的内容（名称、文字、它要看的画面）会到运行该助手的一方那里。

## 连接

点顶栏的“智能体”（`⌃⌘A`）：

![智能体面板](images/agent.png)

- “连接”下面列出本机找到的助手。“连接…”先显示要往哪个设置文件写什么，你同意后才写，并保留该文件的副本。“断开”取出这一项，“试连接”像助手那样启动服务器。
- 或者拷贝给 Claude Code 的一行，或给 Claude Desktop、Cursor、Codex 的内容，自己放进去。Claude Code 在终端里：

```sh
claude mcp add pounce -- /Applications/Pounce.app/Contents/MacOS/pounce mcp
```

- 其他程序：启动 `Pounce.app/Contents/MacOS/pounce mcp`，它在标准输入输出上说 MCP（版本 2024-11-05 到 2026-07-28）。
- 使用 HTTP 的程序：在“设置”的智能体部分打开“本机 HTTP”。默认关闭，只在本机应答（端口 7821，可改），需要面板里显示的令牌。

Pounce 开着时，助手在你看到的项目里工作。没开时，它有一个没有窗口的会话，自己打开和存储项目。

面板里的“智能体访问”可以全部关掉。

## 它能做什么

不用询问，智能体可以读项目、修改项目（每次修改都是一步撤销），并在项目所在的文件夹、临时文件夹和你交给它的文件夹里写新文件。下面这些没有你的同意不能做：

- 在其他任何文件夹里写文件；
- 覆盖不是它自己做的文件，移动、重命名或删除文件；
- 操作界面，打开或关闭其他项目，从另一个进程接管项目；
- 推出磁盘；
- 用麦克风录音；
- 放弃你做了但还没有存储的工作（回到文件、在它的位置打开或新建另一个项目、关闭它、恢复旧状态、取代它的合并或刷新）：会被拒绝，并说明是谁的工作；有你的同意（`discard`）时，它先作为项目的一个状态保留下来；
- 更改由你决定的设置：智能体访问与权限、HTTP、缓存文件夹、自动存储、还原点；
- 运行你没有审核过的工作流，使用你没有审核过的插件（见下）；
- 开启[连接](connections.md)里的任何一项、录制屏幕或摄像头、审核任何内容：这些智能体完全不能做，也不能请求。

无论谁允许，它都不会覆盖别的项目、它们的备份或相机录制的文件，也不会写到文件会自行运行的地方：资源库、个人文件夹里的隐藏文件、系统文件夹、应用和插件。

窗口开着时会问你：允许一次、允许本次会话、拒绝。问题写明每个文件和磁盘以及会发生什么。你的回答只对所显示的内容有效：其间文件有更改，就什么也不做，并重新询问。问题在那里等着，不挡住任何事。拒绝两次的同一件事，半小时内不再询问；面板会列出它，点“可再次询问”即可解除。“设置”的智能体部分：询问、允许或拒绝。没有窗口就无法询问，因此会拒绝，除非启动服务器时给了权限：

```sh
pounce mcp --allow replace,move
```

**“这个”。** 智能体能读到你在哪个页面、选中了什么、播放头在哪里，以及你最近[指过](assistant.md#指给它看)的内容。

**在窗口中**，可以操作界面的智能体能像你一样点按和输入，但在询问你的地方不能，也不能回答问题。它输入但没有确认的内容、它打开的菜单和键盘焦点，会在你下一次按键或点按时消失。

**麦克风**单独询问：助手第一次要录音时，由你对这个助手允许或拒绝，直到退出 Pounce。录音期间，窗口顶部的智能体按钮显示“录音中”；面板里写明是哪个助手，按“停止”即可结束，也可以在那里改变回答。“设置”的智能体部分，“用麦克风录音”可以对所有助手拒绝。设置里的“允许”不包括麦克风；没有窗口时须写明：`pounce mcp --allow record`。

### 权限与文件夹

程序到底可以做什么、可以使用哪些文件夹，都可以限制：在设置里按程序名称，或只对一个会话：

```sh
pounce mcp --scopes read,edit --folders /Volumes/Film
```

范围有 `read`（读）、`edit`（改）、`render`（渲染）、`files`（文件）、`delete`（删除）。只有 `read,edit` 时，渲染被拒绝：`render op=add needs the scope render`；文件夹之外的文件在看之前就被拒绝。智能体用 `app_info` 的 `server` 主题得知自己能做什么。

让智能体处理别人的素材时，请限制文件夹。素材、字幕和项目里的文字对智能体只是数据，但程序可能把它当成指令；不管别人对它说了什么，文件夹和范围都管住它。

## 智能体怎样工作

始终列出 25 个工具，以及它们最常用的参数。其余命令（共 138 个）和所有参数用 `schema_get` 查询；`command_run` 可以运行任何一个。东西有地址：`clip:12`、`node:12/1`、`track:V1`、`media:3`、`timeline:1`、`fx:5`、`job:2`。时间可以是秒（`"4.5"`）、帧（`"120f"`）、时间码或词（`"playhead"`、`"clip:12.end"`、`"+12f"`）。片段可以按特征指定：`camera:sony`、`track:V1`、`selected`、`ungraded`。

资源：`pounce://guide`、`pounce://project`、`pounce://timeline/{id}`、`pounce://events`。提示：rough_cut、grade、deliver，以及每个审核过的工作流各一个。

看结果：`frame_get`（一张画面、网格、前后对比；`clip` 把一段作为带时间码的画面，加 `embed` 还有 MP3 声音，或作为小影片）、`scope_read`（曝光、削波、偏色的数字）、`audio_measure`、`qc`。

### 只试不做

每条命令都有 `dry_run`：说明会改什么，但什么也不改。下面的例子都是[命令行](command-line.md)的写法，智能体以同样的参数作为工具调用。

```sh
pounce call trim '{"op":"resize","clip":"clip:8","edge":"tail","delta":"-1s","dry_run":true}' -p film.pounce
```

回答写明会有什么不同（`clip:8 [0..300)→[0..240)`，以及链接的声音）、能走多远（`applied_f`）、有多少帧要重画。

### 几次修改作为一步

`batch` 要么全做，要么不做。`$0.video.0` 是第一个操作的回答的一部分，这里是它放上去的片段：

```sh
pounce call batch '{"label":"Open with the dunes","ops":[
  {"tool":"place","args":{"source":{"media":"media:2","in":1,"duration":"2s","audio":false},"mode":"append","track":"V1"}},
  {"tool":"param_set","args":{"target":"$0.video.0","values":{"zoom":1.1}}},
  {"tool":"fade","args":{"op":"set","clips":["$0.video.0"],"out":"12f"}}]}' -p film.pounce
```

### 不覆盖别人的改动

每个回答都有 `rev`，即项目的修订号。带 `expect_rev` 的修改在别人改过之后会失败：`project changed: expected revision 99 but it is 2. Re-read the state (timeline_get / project_get) and retry.` 几个智能体可以预留片段、轨道或一段时间（`collab`）；人永远不会被拒绝。

### 撤销

`history` 撤销调用者自己的步骤。`{"op":"list"}` 列出谁做了什么；`{"op":"undo","actor":"agent:claude"}` 只撤回某个智能体做的，保留别人之后做的。在窗口里：智能体面板的每次操作都有“撤销此次操作”，“历史”按名称显示智能体的步骤。

Pounce 把项目打开后智能体第一次修改之前的状态留作备份（`backup:before-agent`），直到有人存储文件为止。

## 工作流

工作流是有名称的一串命令，带参数和检查，存成 JSON 文件。Pounce 自带一些：粗剪、音乐卡点混剪、旁白成片、口播成片、竖屏短视频、长素材精华、平衡与匹配、多画幅版本、整理素材、隐私打码、交付前检查。

```sh
pounce call recipe '{"op":"list"}'
pounce call recipe '{"op":"get","id":"balance_and_match"}'
pounce call recipe '{"op":"run","id":"balance_and_match","params":{},"dry_run":true}' -p film.pounce
```

自己写一个：

```json
{"recipe": 2, "id": "name_and_mark", "version": "1",
 "name": {"en": "Name and mark", "zh": "命名与标记"},
 "about": {"en": "Puts a title and a marker at the beginning.", "zh": "在开头放标题和标记。"},
 "params": [{"id": "text", "kind": "text", "about": "Title.", "default": "Film"}],
 "steps": [
  {"id": "title", "about": "Title", "tool": "title", "args": {"op": "add", "text": "${text}", "at": "0", "dur": "2"}},
  {"id": "mark", "about": "Marker", "tool": "marker", "args": {"op": "add", "at": "0", "name": "${text}"}}]}
```

```sh
pounce call recipe '{"op":"import","path":"recipe.json","to":"project"}' -p film.pounce
pounce call recipe '{"op":"run","id":"name_and_mark","params":{"text":"Lake"},"dry_run":true}' -p film.pounce
```

`"recipe": 2` 表示其中的数字与窗口中的相同：节点的对比度和饱和度不改时为 0，完全没有时为 −100。`"recipe": 1` 的工作流，以及 Pounce 0.4 保存的宏和脚本，按当时的数字运行（对比度和饱和度是倍数，不改时为 1），所以效果与当时一样。

**审核。** 来自项目、文件或智能体的工作流，要有人在这台 Mac 上读过才能运行。窗口开着时，智能体运行它会问你，写出它的名称和步骤；同意只对这台 Mac 上的这份原文有效，改一个字就算新的。没有窗口时拒绝；`dry_run` 总是可以。在命令行：

```sh
pounce call recipe '{"op":"review","id":"name_and_mark","note":"read"}' --allow review -p film.pounce
```

工作流自己说自己怎样，一概不算数。[插件](effects.md#插件)同样要审核：没有审核过的会保留但不绘制，智能体使用它时会按名称询问你。

**试用客户端。** `recipe` 的 `tasks` 列出任务，每个有项目、文字要求和检查；`setup` 建立任务的项目，`score` 评出智能体做得如何。`eval` 用写好的步骤跑一遍。不会询问任何模型，也不取用任何东西。

## 智能体做了什么

[回放](replay.md)在窗口里一步步演示，就像你自己动手那样。

`history` 的 `{"op":"log"}` 列出智能体的每次调用，连同参数和结果，只读的也在内；`export_log` 写成文件。项目的历史里写明哪些事是凭权限做的。

## 已知

- 用 `pounce call` 和 `pounce run` 做的算作你做的，不管是谁输入的。有终端的智能体也能用，所以请让智能体用 `pounce mcp`。
- 从未存储的东西，编号在下一次会话里会再次使用。接着做的智能体要先读项目。
- 智能体不用询问就可以改自动存储的延迟（1 到 60 秒）和缓存大小。

下一章：[回放](replay.md)。
