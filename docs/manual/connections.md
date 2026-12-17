# Connections

[中文](zh-CN/connections.md) · [Contents](index.md)

Devices and other programs reach Pounce only after you have switched them on: Settings, Connections (menu Pounce, Connections). All switches are off at first. No project, file of settings or agent can switch one on.

While one is on, a sign in the bottom bar says how many are. Press it to see what goes through each, and to switch it off.

| Switch | What it opens |
|---|---|
| Control surfaces | MIDI devices, desks, wheels, controllers |
| OSC | Programs of this Mac that send Open Sound Control, and devices of the network that you name |
| Scripts | [Below](#scripts): scripts in Python and JavaScript that you run |
| Links and AppleScript | Links that begin with `pounce://`, AppleScript, Shortcuts |
| Hooks | [Below](#hooks): programs and web addresses around renders and projects |
| Screen and camera recording | [Media](media.md#recording-the-screen-and-cameras) |
| Remote agents | [Below](#remote-agents): agents of other machines that you have paired |
| Rendering for other Macs | Jobs in a shared folder: [Deliver](deliver.md#other-macs) |
| Remote monitoring and SRT | [Below](#remote-monitoring-and-srt): the viewer for people in the same network, and for programs |

Look for new versions stands there too. It opens Pounce to nobody: once a week at most the public list of releases is read ([New versions](index.md#new-versions)).

Apple Maps on the photo map also stands there. It opens Pounce to nobody: the [Map](photos.md#map) of an album asks Apple for the part of the world that is seen, so Apple learns roughly where those photos were taken. While it is off, the Map draws lines of latitude and longitude.

## Control surfaces

1. Switch Control surfaces on. The section Control surfaces of the settings lists the devices.
2. For a desk, choose what it speaks: Mackie Control or HUI. Its faders, knobs and transport then move those of Pounce, and its displays and lamps follow.
3. For every other control: press a parameter, choose **Learn a control** (menu Edit), and move the control or press the key. One movement is one step of undo. A key needs no switch. Esc ends the learning and learns nothing.

- A control that has learnt a value works as the slider of that value in the Inspector, or in the column of the Photo page. It changes the value of what you work on when you begin to move it (a clip and its sound, a photo, a node, a title, an effect, a window, a transition), and of everything that is chosen with it, by as much as the slider does. The section may be folded.
- Where what you work on has no such value, nothing changes, and the line at the bottom says why. On the Photo page the values of film do nothing.
- Until the control rests or you let go of it, it stays with what it began on, also when another clip is chosen or played meanwhile.
- A fader or knob that says where it stands takes hold of the value when it passes it, so that nothing jumps on the next clip. Until then the line at the bottom says where the value is.
- Of a value with several numbers (position, zoom) the number that you pressed is learnt, of a colour wheel its brightness, or the number below it that you pressed. A switch or a list goes one entry further with each click of a knob. A button or a key switches, takes the next entry of a list, or goes from one end of a number to the other. Texts, colours, fonts, files, curves and the settings of the project cannot be learnt.
- A track, a bus, the main output and their effects and sends keep the controls that they have, in every project, by their names.
- By command a control can also belong to one thing alone (`node:12/3.exposure`). What a control changes while you do not see it is said at the bottom, with **Show** when it is another clip. A control can hold on one page of the window (Media, Quick, Edit, Comp, Colour, Audio, Deliver or Photo: `media`, `cut`, `edit`, `compose`, `color`, `audio`, `deliver`, `photo`). This is set by command, as are controls that run a command:

```sh
pounce call device '{"op":"midi_map","control":"midi:*/cc/1/16","param":"selected.opacity"}'
pounce call device '{"op":"hid_map","control":"hid:ShuttleXpress/button/3","command":"cut.split"}'
```

- What a command on a control, or a step of a macro, does with files is done with the files that you meant when you made it. Where an item of the project is another file by then, nothing is done, and it says so.
- Faders and keys of a desk, and the addresses below, work without being set. Only you can put something else there.
- Jog wheels, shuttles, macro pads, game controllers and 3D mice are asked about once, by their name, before Pounce opens them. Keyboards, mice and headsets are never opened.
- A jog wheel (`jog`), a shuttle (`shuttle`) and the transport keys of a device move what you look at: a clip of the Media page in the viewer, else the timeline. Over an album, a click of the jog wheel goes to the next photo.
- Keys of the keyboard, and of macro pads that type keys, are controls too: Learn a control and press the key, and a page or a command is set as for any control (`hid:keys/f13`). On the page of its profile the key does what the profile says, also where it is a shortcut, and menus and tooltips there do not show it beside that command; on other pages it is the key it always is. While you type into a field, the field gets the keys that it takes, and a key of a profile that it does not take does nothing. Pounce opens no device for this, and Control surfaces need not be on. Keys that never reach the window cannot be used: those of macOS and of the menu bar (such as `⌘Q`, `⌘H`, `⌥⌘H`, `⌘M`, `⌃⌘Q`, `⌘Tab`, `⌘Space`, `⌥⌘Space`, `⌥⌘D`, `⌘F5`, `⇧⌘3`, `⌃⇧⌘3`, `⌃F1` to `⌃F8`), Esc, and F21 to F24. macOS uses `F11` for Show Desktop unless that is turned off in System Settings › Keyboard › Keyboard Shortcuts › Mission Control, and `F14` and `F15` for the brightness of the display unless that is turned off there under Display. Agents can use only keys that are no shortcut. A profile that is imported belongs to nobody: where one of its keys is a shortcut, the shortcut stays, and where a profile of yours has the key on the same page, yours stays; the import says which keys these are. The keyboard overview (`⌘/`) and the section Control surfaces of the settings show these keys.
- Faders that write automation do so while it plays, as those of the mixer do.
- **MIDI time code** goes through this switch too: [Audio](audio.md#timecode).

## OSC

Pounce listens on port 9000 of this Mac, to programs of this Mac. A tablet or another device is heard when you type its address under Devices of the network that may send OSC: `192.168.1.20`, or `192.168.1.20:9000` to send values there as well. OSC has no password: anyone on the same network can pretend to be one of these devices. They can play, move faders and do what you have put on an address.

| Address | |
|---|---|
| `/pounce/play`, `/pounce/stop`, `/pounce/goto`, `/pounce/timecode` | Playing, and where |
| `/pounce/strip/1/volume`, `pan`, `mute`, `solo` | The strips of the mixer; a level is 0 to 1 |
| `/pounce/master/volume` | The main output |

Any other address can be put on a parameter or a command: Learn a control, or `device` with `osc_map`. With Control surfaces on too, a control of a desk is learnt first; From OSC instead, in the notice, learns an address. The value goes back to whoever sent it. An address that nothing listens to is answered with `/pounce/error`.

## Links, AppleScript, Shortcuts

Other programs can ask for twelve things: `play`, `stop`, `go_to`, `state`, `open_project`, `save_project`, `import_media`, `add_marker`, `render`, `run_macro`, `run_recipe` and `run_script`.

```sh
open "pounce://intent/go_to?time=01:00:05:00"
osascript -e 'tell application "Pounce" to do intent "add_marker" with arguments "{\"name\":\"Look here\"}"'
```

A link that changes something is shown to you each time, with what it will do. One is asked about at a time; those that come meanwhile are not done. In AppleScript, `run command` runs any command, with the rights of an agent. The actions of Pounce in Shortcuts open such links.

## Scripts

Scripts call the same commands as the window and agents do. What they change is in the history.

1. Switch Scripts on. The section Scripts of the settings has the console.
2. Choose the language, type a script or press one of the examples, and press Run. What it prints is shown below, with what the programs print that it starts.
3. Keep it as keeps it under a name.

```python
for m in pounce.marker.list()["markers"]:
    print(m["at"]["tc"], m["name"])
```

- JavaScript has the commands and nothing else: no files of its own, no network. Python needs a `python3` on this Mac and can do anything that you can.
- Stop, the switch, and ten minutes end a script and the programs that it has started; so does closing Pounce. Whatever runs is shown with a Stop of its own, also when a link has begun it. What does not listen is shown until it has ended, and Stop once more ends it for good.
- A script that an agent wants to run is shown to you first, all of it. Letters that cannot be seen, or turn the text around, are written out.

## Hooks

Before and after a render, and when a project is opened or saved, Pounce shows a notification, plays a sound, runs a program or calls a web address.

1. Switch Hooks on.
2. In the section Hooks of the settings, under New hook, choose the name, when, and what it does. Add hook.
3. Type its name into Hooks in the Inspector of a job on the Deliver page; several with commas between them. A hook for every render needs no naming. `notify` and `sound` are always there.

- For a job run the hooks that you have named yourself, and those for every render. Those that an agent, a project or a preset from somebody else names are left out.
- A hook that an agent has made does nothing until you have read what it does and for which renders, and pressed It is good. When it or its program changes, you are asked again.
- The program gets the job as JSON on its input, and `POUNCE_EVENT` and `POUNCE_FILE` in its environment. A web address gets the JSON by POST; it begins with `https://`.
- A hook that fails or takes longer than its time (10 seconds; by command up to 600) never holds up a render. Stop beside its name ends one that runs or waits for its next attempt.

## Remote agents

An agent on another machine works in Pounce on this Mac, over an encrypted connection.

1. Switch Remote agents on. The section Remote agents of the settings shows the address and the fingerprint of the certificate.
2. Give the address to a program on the other machine that speaks MCP over HTTP and signs in by OAuth. It shows a code.
3. Type the code into the section. It says who asks, and where the key is sent when that is another place: type the code only if you know it. Choose whether the agent may edit, and whether it may also render, write files and delete: for this device alone.

- Without the last one it sees what belongs to the project, and no other files or settings of this Mac.
- Remove takes a device off, also while Remote agents is off. A device that does not come for 90 days is not paired any more.
- The certificate is this Mac's own (`certificate.pem` in the folder `Remote` of Pounce's folder in Application Support); the other program has to trust it.
- Tried on one Mac; not yet with another machine.

Next: [Assistant](assistant.md).

## Remote monitoring and SRT

Somebody in the same network watches the viewer with its sound: on another Mac, a phone or a tablet, in a browser. Programs such as OBS, vMix, VLC or ffmpeg take the programme as an SRT source: the timeline with its sound, whatever the window shows. Nothing but the picture and the sound goes out; nothing comes in, no files and no commands.

1. Switch Remote monitoring and SRT on. Its section in the settings has Show in a browser and Send as SRT.
2. Show in a browser: the section shows an address (`https://…`) and a code. The other device opens the address, and its browser warns once that the certificate is of this Mac alone (the section shows the first part of it, to compare). Then it types the code and presses Watch. The sound plays after that press.
3. Send as SRT: the section shows an address with its passphrase (`srt://…?passphrase=…`), to be pasted into the other program as a source.
4. End stops it at once; so does the switch in the bottom bar. New code gives the page another code and SRT another passphrase: whoever came with the one before sees nothing more.

Every start is your own, in the window; agents see that it is on and cannot start or end it, nor read the code or the passphrase, in the window either. Each start has a new code and a new certificate. A wrong code is answered after a second, and the next one from that device waits longer each time; after 30 wrong codes nobody comes in until you press New code. Only devices on the network of this Mac's Ethernet or Wi-Fi are listened to, not those of other networks that a router or a VPN joins to it (with Devices of the local network may look off: this Mac alone).

While somebody watches, the section and the bottom bar say who. The picture is H.264 or VP9 of up to 1920 by 1080 (720 lines with the box ticked), at the rate of the timeline; the browser shows it about a tenth of a second later. When the network or the Mac cannot keep up, pictures of the stream are left out, never those of the viewer. SRT uses the hardware encoder; while a movie is rendered it stands still and keeps its clock and sound. A render waits while you play, and SRT goes on then. NDI is not there: it needs its maker's kit.

### In a headset

The browser of a headset opens the same address (WebXR: the browsers of Apple Vision Pro, Meta Quest and others). After Watch it has the button View in headset. A timeline of everything around, or VR180, is all around you and stays where it is as you turn your head; any other picture is a screen in front of you. For both eyes, show them in the viewer side by side or above each other (Look around off). The picture has at most 1920 by 1080 pixels for both eyes: it is for looking at the cut, not at the sharpness. Not tried with a headset yet.

## Video outputs

A card for SDI or HDMI shows the viewer on a reference display: 10 bits, at the size and the rate of the output, interlaced where the output is, with its sound and the timecode, and with what the display is told of SDR, PQ or HLG. A display that is connected to the Mac itself needs none of this: Picture on … in the menu of the second window.

1. A card needs a plug-in that speaks its maker's language. Put it (`.dylib`) into the folder Video Outputs: Settings, Video outputs, Show folder. None comes with Pounce; `crates/media/include/pounce_video_out.h` in the source says how one is written.
2. Allow it. It is a program of another maker and runs in a process of its own; a file that changes is asked about again. An agent cannot allow one.
3. Choose the format (Automatic takes the one that fits the timeline), and press Show the picture on …. The menu of the second window has it too.

The picture is the one of the viewer, scaled into the output on black; outputs of PQ and HLG get BT.2020, all others BT.709. Full range uses all codes instead of video levels. A LUT for the output alone is in the Inspector of the project: Video output LUT. The sound goes on at the Mac as well. Tried with a simulated card; not with a real one yet.
