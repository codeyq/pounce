# 连接

[English](../connections.md) · [目录](index.md)

设备和其他程序要在你开启之后才能访问 Pounce：“设置”的“连接”（Pounce 菜单的“连接”）。四个开关默认都关闭，项目、设置文件和智能体都不能开启它们。

有开关打开时，底栏会显示打开了几个。点它查看每一个正在传输什么，也可以在那里关闭。

| 开关 | 开放的内容 |
|---|---|
| 控制设备 | MIDI 设备、调音台、转轮、控制器 |
| OSC | 这台 Mac 上发送 Open Sound Control 的程序 |
| 链接与 AppleScript | 以 `pounce://` 开头的链接、AppleScript、快捷指令 |
| 录屏与摄像头录制 | 见[媒体](media.md#录制屏幕和摄像头) |

## 控制设备

1. 打开“控制设备”。设置的“控制设备”部分列出各设备。
2. 如果是控制台，选择它的协议：Mackie Control 或 HUI。它的推子、旋钮和走带键随即控制 Pounce，显示屏和指示灯跟随变化。
3. 其他控制：点一个参数，选**学习控制**（“编辑”菜单），再转动或按下那个控制。一次动作是一步撤销。

- 控制可以属于某个对象（A1 的音量），也可以作用于当时选中的内容，或只在窗口的某一页有效。这些用命令设定；让控制运行命令也用命令设定：

```sh
pounce call device '{"op":"midi_map","control":"midi:*/cc/1/16","param":"selected.opacity"}'
pounce call device '{"op":"hid_map","control":"hid:ShuttleXpress/button/3","command":"cut.split"}'
```

- 控制上的命令或宏的步骤要处理文件时，只处理你设定时所指的文件。如果项目中的那一项已经是另一个文件，就什么也不做，并说明原因。
- 控制台的推子和按键以及下面的地址不用设定就能用，只有你能把它们改作他用。
- 转轮、穿梭器、宏键盘、游戏手柄和三维鼠标，在打开之前会按设备名称询问一次。键盘、鼠标和耳机从不打开。
- 写自动化的推子在播放时写入，与混音器的推子相同。
- **MIDI 时间码**也经过这个开关：见[音频](audio.md#时间码)。

## OSC

Pounce 在这台 Mac 的 9000 端口接收这台 Mac 上的程序发来的内容。

| 地址 | |
|---|---|
| `/pounce/play`、`/pounce/stop`、`/pounce/goto`、`/pounce/timecode` | 播放与位置 |
| `/pounce/strip/1/volume`、`pan`、`mute`、`solo` | 混音器的通道条；电平为 0 到 1 |
| `/pounce/master/volume` | 主输出 |

其他地址可以对应到参数或命令：用“学习控制”，或 `device` 的 `osc_map`。数值会发回给发送者。没有对应的地址以 `/pounce/error` 回答。

## 链接、AppleScript、快捷指令

其他程序可以要求十一件事：`play`、`stop`、`go_to`、`state`、`open_project`、`save_project`、`import_media`、`add_marker`、`render`、`run_macro`、`run_recipe`。

```sh
open "pounce://intent/go_to?time=01:00:05:00"
osascript -e 'tell application "Pounce" to do intent "add_marker" with arguments "{\"name\":\"Look here\"}"'
```

会改动内容的链接每次都先给你看它要做什么。一次只问一个；其间来的链接不会执行。在 AppleScript 里，`run command` 以智能体的权限运行任何命令。快捷指令里的 Pounce 动作打开的就是这样的链接。

下一章：[智能体](agents.md)。
