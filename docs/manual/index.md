# Pounce manual

[中文](zh-CN/index.md)

Pounce is a video editor, colour grader, audio mixer and photo editor for macOS. It is written in Rust and draws with Metal. Every function is a command: the window, the command line and programs that connect over MCP call the same commands, and what one of them changes the others see, with the same undo history.

This manual describes the version of 7 December 2026 (0.6.0, under development). 610 of the 707 functions of the plan are done, and 13 have a substitute; weighted by how often they are used that is 92.5 %. What is missing and what is known not to work is in [Troubleshooting and known limits](troubleshooting.md). Keep copies of work that matters.

## What it runs on

- macOS 15 or later.
- A Mac with Apple silicon (M1 or later). The program is built for arm64 only; there is no version for Intel.
- The main window needs at least 1180 × 720 points.
- 163 MB for the program. Caches may take up to 100 GB of the disk, which is a setting.

Pounce connects to nothing by itself, except what you switch on under Settings, Connections (Settings, Privacy says what that is). The [assistant](assistant.md) runs another program, Claude Code, which connects to Claude, once you have agreed. Speech recognition, the detection of people and text and all other analysis run on the Mac. Plug-ins of other makers (Audio Units, VST3, OpenFX) are programs of their own and may use the network.

## Installing

1. Download `Pounce-<version>-macos-arm64.zip` from the [Releases](https://github.com/codeyq/pounce/releases) page, unpack it and move Pounce.app into the folder Applications.
2. Open it. macOS refuses the first time, because the program is signed ad hoc and not notarised by Apple: macOS cannot tell who made it. Decide whether you trust the place you have it from, or build it yourself (below).
3. To open it all the same: try to open Pounce once, close the warning, then open System Settings, Privacy & Security, scroll down to Security and press Open Anyway beside the line about Pounce. Confirm with your password or Touch ID, then press Open in the last warning. macOS remembers this for that copy. Opening with a right click has not been enough since macOS 15.

Who prefers Terminal can take away the mark that the download has, which has the same effect. Do this only with a copy you trust:

```sh
xattr -dr com.apple.quarantine /Applications/Pounce.app
```

A copy that you have built yourself has no such mark and opens at once. Building needs the Xcode command line tools and the stable Rust toolchain, not the Metal compiler:

```sh
tools/bundle.sh dist out        # makes out/Pounce.app
```

### New versions

Pounce looks for new versions only if you switch it on: Settings, Connections, Look for new versions. It then reads the public list of releases, once a week at most. Nothing about you, this Mac or your version is sent. When there is a newer version, a message says so, New versions (menu Help) shows what is new in it, and Release page opens its page in the browser. Pounce downloads and installs nothing by itself. Where Pounce cannot write down when it looked (a full disk), it does not look, and New versions says so.

### Back to an older version

Quit Pounce and put the older Pounce.app in its place; the Releases page has them all.

- **Projects** of a newer version open in an older one. It says what it does not know, shows the picture without it, and writes it back as it was. A project whose format has a higher main number is refused, and the message says so.
- **Settings and presets** are shared by all versions. An older version ignores what it does not know, and may drop it when it writes. Before a new version writes into the library for the first time, it keeps what was there in `~/Library/Application Support/Pounce/Before` and its number: to have it back, quit Pounce and put the files from there into the folder above. If they cannot be kept (a full disk), a message says so at that start, New versions says why, and nothing is kept for that version later.

Do not open the same project in two versions of Pounce at once. A newer version may write fields that an older one does not know; the older one keeps them and shows their defaults.

## Chapters

1. This page: requirements, installation, where files lie, resetting, uninstalling
2. [Quick start](quick-start.md): a film in ten minutes
3. [The pages](pages.md): Media, Edit, Colour, Audio, Deliver, Photo
4. [Media](media.md): importing, cards, recording the screen, finding, proxies
5. [Editing in depth](editing.md): placing, trimming, titles, subtitles, keyframes and expressions, the cache
6. [Effects](effects.md) and plug-ins
7. [Compositions](compositions.md): graphs of nodes, particles, templates
8. [Colour](color.md): logs, LUTs, nodes, OpenColorIO, HDR
9. [Audio](audio.md): the mixer, sound fields, plug-ins, recording, timecode
10. [Photos](photos.md): albums, developing, masks, merging
11. [Deliver](deliver.md): rendering, packages, checking, other programs, archives
12. [Connections](connections.md): control surfaces, OSC, links, scripts, hooks, remote agents
13. [Assistant](assistant.md): saying what you want done
14. [Agents](agents.md): the MCP server
15. [Replay](replay.md): watch what an agent did, and try it yourself
16. [Command line](command-line.md)
17. [Keyboard](keys.md): all keys
18. [Formats and cameras](formats.md)
19. [Troubleshooting and known limits](troubleshooting.md)

The program has a reference of its own: Help (in the menu Help or through `⌘K`) has a page for every command, effect, transition and generator, Manual searches them in the Inspector, First steps is a short list of things to try (the demo project opens with it), and `pounce call help '{"op":"write","path":"reference.html","language":"en"}'` writes all of it as one HTML file.

## The first start

The first time there is one step with four choices that take effect at once: language, interface size (90 to 150 %), theme and the surround of the viewer. `Start` goes on. There is no account.

First steps follows: ten steps, one after the other, each with the command that does it and a moving picture of what it does: six of a film, three of photos (an album, developing on the Photo page, a Lightroom catalogue), and the last, which writes files. `Leave` or `Esc` ends it at any step, and so does a project that you make or open meanwhile. It comes this one time; First steps in the menu Help has it again, and in a project the same steps are a list that is marked as you go.

Then the start panel: New project (`⌘N`), Open project (`⌘O`), a demo project, and the recent projects. Files may be dropped on it: a project opens, media make a new project.

Several projects can be open at the same time. Open beside (menu File) keeps the open project in memory; the list beside the name of the project, or Next open project, changes to another one with its undo history, at once. What is copied in the Pool (media, timelines, bins) or on a timeline (clips) can be pasted in another project.

Open read-only looks at a project: nothing in it can be changed, its file is not written, and the bar says so. Revert to saved goes back to what the file holds; Redo brings the changes back, unless somebody else has written the file meanwhile. Lock with the keychain encrypts the file of a project, its older states, the copies of its timelines, its unsaved work and the log of what agents called, those of before too; the key lies in your keychain. Keep the code that is shown: it opens the project on another Mac. An archive of it is encrypted too. What was rendered or packed for others is not.

Permissions are asked for in the window when they are first needed: the microphone for recording, the screen and cameras for recording them, speech recognition for transcripts. macOS then asks once more. If you refused one before, the question opens the page of System Settings where it is switched on. macOS itself may ask before Pounce reads the Desktop, Documents, Downloads or a removable disk, and for notifications of finished work.

**Theme** (Settings, Appearance): Dark, Light, or System, which follows macOS. The pages Colour and Photo, the viewer, scopes, graphs and clips are dark in every theme, so that pictures are judged beside grey.

All settings stand in the Inspector: `⌘,`. The language can be changed there or in the menu Pounce at any time; the window changes at once, and the language is a setting of this Mac, not of the project.

**Languages of the interface:** English, Chinese (simplified), Japanese, Korean, Spanish, French and German. System follows the first language of System Settings, Language & Region that Pounce has, else English. In Spanish, French and German numbers have a decimal comma, and dates are written as the language writes them; timecode is the same in every language, and files, the command line and agents keep English and the decimal point. macOS reads the language of its own panels and alerts when Pounce starts; it asks for permissions in the language of the system. This manual is in English and Chinese.

## Touch and pen

On a display that feels fingers, one finger is the pointer and two are the trackpad:

| Fingers | What |
|---|---|
| Tap, tap twice | Click, double click |
| Hold, then let go | The menu of what is there |
| Drag | What is there: a clip, a handle, a slider. A list scrolls; hold first to drag something out of it |
| Two: move, pinch, tap twice | Scroll, zoom, fit and back |
| Three to the left or right | Back, forward |

A finger need not hit a small control exactly. A pen, also on a tablet, draws at once; its pressure is the width of a stroke in paint nodes and in the brushes of masks.

## Working together

Share with other computers (menu File, Work together) lets several computers open the same project file at the same time; it lies on storage that all of them see. A mark beside the name of the project lists who has it open, what is locked, and whether others have saved. Keep from others locks the selected bins, timelines, media or clips: nobody else can change them until they are free again or that computer is gone for a minute. What somebody changed before they were locked is not lost: it is asked about like any other change. Bring in changes of others, and every save, merges what others have saved. Where both changed the same value Pounce asks which one holds, and writes nothing before that; what does not hold is kept as a state of the project, and the panel History brings it back. Undo takes back your own steps and leaves those of others. With Autosave on, what others save comes in by itself, and what you do goes to them a moment later.

**In a cloud folder** (iCloud Drive, Dropbox and the like) the service carries the project file, and may do so late. Files in the cloud (menu File, Work together) says which recordings are here, which lie in the cloud and how large they are, and which only you have. Where two computers wrote the project at the same time the service leaves a copy beside it: Files in the cloud brings the copy in, object by object, and asks where both changed the same value.

Merge with file brings two copies of a project together that went their own ways: choose the other file, then the state that both come from (a copy or a version of before). What only one of them changed is taken; what both changed is listed, and you decide whose holds. The order of tracks, effects and other lists counts as one such value.

## Where files lie

| What | Where |
|---|---|
| Your project | The `.pounce` file where you saved it. It is text (JSON) and names the media by their paths; media are never copied into it |
| Older states of a project | A hidden folder beside the project, `.Name.pounce.saves` |
| Work that has not been saved, recent projects, LUTs, presets, templates, plug-ins, macros, control surfaces, settings | `~/Library/Application Support/Pounce` (LUTs in `LUTs`, templates in `Templates`, plug-ins in `Plug-ins`, settings in `settings.json`) |
| What can be made again: thumbnails, waveforms, analyses, render cache, optimised media | `~/Library/Caches/Pounce`, or the folder chosen in Settings |
| Logs | `~/Library/Logs/Pounce` |

Pounce saves a project that has a file two seconds after the last change. Every change is also kept in a journal, so that after a crash the project opens as it was at the last change. A restore point is kept every 10 minutes: the newest 50, one of each hour for 24 hours, one of each day for 7 days, one of each week for 12 weeks; all four numbers are settings. Project versions, in the menu File, lists them.

When the environment variable `POUNCE_HOME` names a folder, Pounce keeps everything of the second, third and fourth line of the table except the older states beside projects there instead. This is how to try something without touching your own library.

## Resetting

- Layout of a page: `⌥⌘0`.
- Keys: Settings, Shortcuts, choose the set Pounce.
- All settings: Reset settings, in the command palette. Settings about agents, connections, the cache folder and autosaving are yours and stay.
- A value: select it and press `R`.
- Everything: quit Pounce and move `~/Library/Application Support/Pounce` somewhere else. Projects stay where they are; LUTs, presets, templates, plug-ins, recent projects and unsaved work are in that folder.
- The cache: Clear cache in the command palette.

## Uninstalling

1. Quit Pounce and move Pounce.app to the Trash.
2. Remove `~/Library/Application Support/Pounce`, `~/Library/Caches/Pounce` and `~/Library/Logs/Pounce` if you do not want to keep them. Look into the first one before: it has your LUTs, presets, templates, plug-ins and work that was never saved.
3. If you connected an assistant, disconnect it first in the agent panel, or take the entry `pounce` out of its settings.
4. Projects and the hidden folders `.Name.pounce.saves` beside them stay where you put them.

## Licence and names

Pounce is source-available: the MIT License with the Commons Clause. You may use it for any work, also paid work, change it and pass it on; you may not sell the software itself. The text that counts is the [LICENSE](../../LICENSE). About Pounce (menu Pounce) has Licences: it opens that licence and those of the parts Pounce is made of in your text editor.

Names of cameras, formats, programs and companies are used only to say what is compatible. They are trademarks of their owners. Pounce is not affiliated with them. Pounce contains no LUTs, logos or footage of camera makers.
