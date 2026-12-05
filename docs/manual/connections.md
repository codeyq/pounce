# Connections

[中文](zh-CN/connections.md) · [Contents](index.md)

Devices and other programs reach Pounce only after you have switched them on: Settings, Connections (menu Pounce, Connections). All four switches are off at first. No project, file of settings or agent can switch one on.

While one is on, a sign in the bottom bar says how many are. Press it to see what goes through each, and to switch it off.

| Switch | What it opens |
|---|---|
| Control surfaces | MIDI devices, desks, wheels, controllers |
| OSC | Programs of this Mac that send Open Sound Control |
| Links and AppleScript | Links that begin with `pounce://`, AppleScript, Shortcuts |
| Screen and camera recording | [Media](media.md#recording-the-screen-and-cameras) |

## Control surfaces

1. Switch Control surfaces on. The section Control surfaces of the settings lists the devices.
2. For a desk, choose what it speaks: Mackie Control or HUI. Its faders, knobs and transport then move those of Pounce, and its displays and lamps follow.
3. For every other control: press a parameter, choose **Learn a control** (menu Edit), and move the control. One movement is one step of undo.

- A control can belong to a thing (the volume of A1), or to what is chosen at that moment, and to one page of the window. This is set by command, as are controls that run a command:

```sh
pounce call device '{"op":"midi_map","control":"midi:*/cc/1/16","param":"selected.opacity"}'
pounce call device '{"op":"hid_map","control":"hid:ShuttleXpress/button/3","command":"cut.split"}'
```

- What a command on a control, or a step of a macro, does with files is done with the files that you meant when you made it. Where an item of the project is another file by then, nothing is done, and it says so.
- Faders and keys of a desk, and the addresses below, work without being set. Only you can put something else there.
- Jog wheels, shuttles, macro pads, game controllers and 3D mice are asked about once, by their name, before Pounce opens them. Keyboards, mice and headsets are never opened.
- Faders that write automation do so while it plays, as those of the mixer do.
- **MIDI time code** goes through this switch too: [Audio](audio.md#timecode).

## OSC

Pounce listens on port 9000 of this Mac, to programs of this Mac.

| Address | |
|---|---|
| `/pounce/play`, `/pounce/stop`, `/pounce/goto`, `/pounce/timecode` | Playing, and where |
| `/pounce/strip/1/volume`, `pan`, `mute`, `solo` | The strips of the mixer; a level is 0 to 1 |
| `/pounce/master/volume` | The main output |

Any other address can be put on a parameter or a command: Learn a control, or `device` with `osc_map`. The value goes back to whoever sent it. An address that nothing listens to is answered with `/pounce/error`.

## Links, AppleScript, Shortcuts

Other programs can ask for eleven things: `play`, `stop`, `go_to`, `state`, `open_project`, `save_project`, `import_media`, `add_marker`, `render`, `run_macro` and `run_recipe`.

```sh
open "pounce://intent/go_to?time=01:00:05:00"
osascript -e 'tell application "Pounce" to do intent "add_marker" with arguments "{\"name\":\"Look here\"}"'
```

A link that changes something is shown to you each time, with what it will do. One is asked about at a time; those that come meanwhile are not done. In AppleScript, `run command` runs any command, with the rights of an agent. The actions of Pounce in Shortcuts open such links.

Next: [Agents](agents.md).
