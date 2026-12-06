# 命令行

[English](../command-line.md) · [目录](index.md)

应用包里的程序也是命令。要按名称调用：

```sh
alias pounce=/Applications/Pounce.app/Contents/MacOS/pounce
```

`pounce help` 列出下面所有内容。除了 `pounce` 和 `pounce 文件…` 之外都不打开窗口。

| 命令 | 作用 |
|---|---|
| `pounce [文件]` | 打开应用，可带项目或素材 |
| `pounce call TOOL '{json}' -p film.pounce` | 运行一条命令 |
| `pounce run -p film.pounce < steps` | 在一个会话里运行多条命令，每行一个 JSON 对象 |
| `pounce render -p film.pounce …` | 不开窗口渲染 |
| `pounce shot OUT.png -p film.pounce …` | 不开窗口的界面图片 |
| `pounce probe FILE` | 媒体文件里有什么 |
| `pounce tools [NAME]` | 全部命令，或某一条及其参数 |
| `pounce mcp` | 给智能体用的服务器（见[智能体](agents.md)） |

在这里做的算作你做的：用 `overwrite` 覆盖文件，什么都不问。带 `-p` 时先打开项目，有改动的话之后存储。

## 查找命令

```sh
pounce tools                                    # 135 个名称及各自能做什么
pounce tools trim                               # 说明与参数
pounce call schema_get '{"kind":"effects"}'     # 特效；另有 effect、transitions、spaces、presets、params
```

`schema_get` 还知道 `errors`、`blend_modes`，以及片段、节点、标题和轨道的参数（`"kind":"params","id":"node"`）。

## 做一部片子

`steps.jsonl`：

```json
{"tool":"media_import","args":{"paths":["lake.mp4","dunes.mov","voice.wav"]}}
{"tool":"timeline","args":{"op":"from_media","media":["media:1","media:2"],"name":"Cut 1"}}
{"tool":"title","args":{"op":"add","text":"Two places","at":"0.5","dur":"2"}}
```

```sh
pounce run -p film.pounce --new < steps.jsonl
pounce call timeline_get '{}' -p film.pounce
```

`--new` 新建项目；没有它，不存在的名称是错误，写错字不会凭空生成文件。每一行成功都会报告用时；有一行失败时退出码不为 0，其余的已存储，存不进去的保留在哪里会写明。

改一个值、加标记、看一眼：

```sh
pounce call param_set '{"target":"node:8/1","values":{"exposure":0.3}}' -p film.pounce
pounce call marker '{"op":"add","at":"1","name":"Look here"}' -p film.pounce
pounce call frame_save '{"op":"frame","at":"2","path":"frame.png"}' -p film.pounce
pounce call scope_read '{"at":["2"],"format":"compact"}' -p film.pounce
```

最后一条的回答像这样：`luma p5 0.22 median 0.378 p95 0.731 | clipped 0/0.453 % | cast cb +0.029 cr -0.018`。

窗口里也开着的项目，命令行可以读；改动只能存成别的名称，或先用 `project` 的 `take_over` 接管。

## 渲染

```sh
pounce render -p film.pounce --preset png16 --out frames/f.png --from 2 --to 2.2
pounce render -p film.pounce --out still.png --settings '{"kind":"still"}' --from 2
pounce render -p film.pounce --preset youtube_4k --out film.mp4
pounce render -p film.pounce --queue --json
```

`--preset` 用 `pounce call render_preset '{"op":"list"}'` 里的名称；`--settings` 和 `--values` 改单项设置。`--queue` 渲染项目里等待的任务。`--timeline` 选时间线，`--overwrite` 覆盖文件。带 `--json` 时每次状态变化是一行：`{"event":"progress","job":"job:15","frame":3,"frames":5,"percent":60.0,"fps":2.2,"eta_s":0.9,…}`。

不写 `--from` 和 `--to` 就渲染整条时间线（或入点到出点）：4K 片子的图像序列有很多 GB。

退出码：0 全部完成；1 什么都没开始；2 渲染失败或被取消。Control-C 或 TERM 信号会干净地取消；序列里已完成的图片保留。项目文件不会被写。

## 界面图片

```sh
pounce shot color.png -p film.pounce --page color --lang en --size 1728x1117
pounce shot pages -p film.pounce --lang zh --size 1440x900
pounce shot edit.png -p film.pounce --page edit --theme light
```

第二种写法给文件夹，每个页面一张。`--scale` 设每点的像素数，`--script FILE` 先执行一些步骤，每行一个：`click 路径`、`drag 路径 dx dy`、`key cmd+right`、`type 文字`、`wait 2`。不会存进项目。

## 文件里有什么

`pounce probe clip.mov` 以 JSON 输出封装、流、尺寸、帧率、位深、色彩标记、时间码和相机写入的元数据。它不打开项目。

## 独立的文件夹

```sh
export POUNCE_HOME=/tmp/pounce-trial
```

设置、LUT、最近的项目、未存储的工作和缓存都放在那里，脚本就不会动你自己的资料库。

下一章：[快捷键](keys.md)。
