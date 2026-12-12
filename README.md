<p align="center"><b>English</b> · <a href="README.zh-CN.md">简体中文</a></p>

# Pounce

**AI makes the cut. You fine-tune it. Every step can be replayed.**

Pounce is an AI-native editor for macOS: video, colour, audio and photos in one app. Say what you want; the AI works in your project, and you take it from there.

![The assistant at the side of the Edit page, after cutting the pauses out of an interview](docs/images/assistant-en.jpg)

## How you work

1. **Say it.** Tell the assistant at the side of the window what to do, or connect from Claude Code, Claude Desktop, Cursor or Codex.
2. **Fine-tune it.** The AI makes the same edits that you make by hand: cuts, nodes, keyframes and levels stay yours to change, and what it did for one message can be undone as one step.
3. **Replay it.** See where it is pressed and what changes, step by step, and learn the program on the way.

For example:

> Cut the pauses out of this interview and add subtitles
>
> Match the other shots to the colour of the first
>
> Make a vertical version that keeps the person in the middle
>
> Check the finished film: clipped highlights, black frames, loudness

![A replay on the Colour page: an arrow shows where to drag the mask, and a card says how](docs/images/replay-en.jpg)

## Highlights

- **The AI has the whole program.** What the window does is done by commands, and people, scripts and AI call the same ones.
- **The AI sees its own work.** It fetches frames, scopes and loudness, and checks what it did.
- **Replay and follow along.** What an AI did is played again in the window, on a copy; stop at a step and do it yourself.
- **Point and ask.** Hold `⌥⌘` and click anything in the window: a card says what it is and how it is used, and the assistant answers there, or does it for you.
- **You decide.** You are asked before files are replaced or deleted; edits can be rehearsed and undone; a film can say what an AI did to it (content credentials).
- **Your footage stays on your Mac.** An assistant gets the words and single frames that it looks at, not your recordings.
- **Professional underneath.** Rust and Metal, 4K60 10-bit playback, camera logs, ACES, HDR, DCP and IMF. The interface is in English, Chinese, Japanese, Korean, Spanish, French and German.

![Two shots are pointed at and numbered; the card asks to give the first the colours of the second](docs/images/point-en.jpg)

The assistant runs through Claude Code, which you install yourself, and counts on your own Claude plan: [how to set it up](docs/manual/assistant.md). Pounce works without it too.

## Install

Requirements: macOS 15 or later, a Mac with Apple silicon. There is no version for Intel.

1. Download `Pounce-<version>-macos-arm64.zip` from [Releases](https://github.com/codeyq/pounce/releases). Releases are previews: they have not passed all of the project's release checks.
2. Check it, if you like: `shasum -a 256 -c Pounce-<version>-macos-arm64.zip.sha256`
3. Unpack it and move Pounce.app to Applications.
4. Open it. macOS refuses the first time, because the app is signed ad hoc and not notarised: close the warning, then open System Settings, Privacy & Security, and press Open Anyway beside the line about Pounce. Do this only for a copy you trust.
5. Quit an older running version first. Keep a copy of important projects: an older version that meets a newer file shows the defaults of fields it does not know.

To remove it, delete Pounce.app. Settings, the library and caches are in `~/Library/Application Support/Pounce` and the cache folder named in the settings; the manual lists every place.

![Edit page: media pool, viewer, inspector and timeline](docs/images/edit-en.jpg)

**Status: in development, before 1.0.** The plan has 707 functions, sorted by how often editors use them. 633 of them are finished, and 44 are partly there. 26 more need a licence, a closed format or hardware of others; for them there is a substitute, such as a file to hand over. Weighted by use, 94.0 % is done. "Finished" means that every sentence of the definition has a test that fails when it is not true. A function that is only partly there can be usable and is not promised. Releases are previews and have not passed all of the project's release checks. Changes by release: [CHANGELOG.md](CHANGELOG.md).

## What it does

| Area | Contents |
|---|---|
| Media | Copies from cards with checksums (xxHash, MHL) and presets, detection of the camera and its log, smart bins by rules, shared bins, fields of your own, detection of scenes, search by words, pictures and people, synchronisation by sound and timecode, multicam, also of switcher recordings; files that are still being written; recording of the screen and cameras |
| Edit | Insert, overwrite, ripple, roll, slip and slide, J and L cuts, a trim editor, trims by number, speed curves, also to the beat of the music, pictures that zoom or shake on the beat, introductions on a frozen picture, text behind people, cutouts and stickers of people and things, films made of a text, chapter bars, dolly zooms, zooms in screen recordings, flight data of drones, audio spectrums, comparing timelines, a gapless storyline, several people in one project, roles, annotations, transitions, titles with Chinese and Japanese setting and templates, HTML graphics, subtitles, transcripts, timelines made after a script, keyframes with curves for every axis, compound clips, stabilisation, reframing |
| Effects and compositions | About ninety effects, masks drawn by hand, synthetic focus and haze by estimated depth, stylised looks, covering faces, plates and screens; compositions as graphs of some 230 nodes with keys, paint, shapes, warps, passes, deep pictures, optical flow, Cryptomatte and nodes programmed by you; OpenFX plug-ins |
| Colour | Managed colour for camera logs, ACES 2.0, or a LUT of your choice, or neither; DCTL files; a graph of nodes, shared and compound nodes, layers; primaries, log wheels, HDR zones, curves, colour slices and warps, qualifiers, windows, outlines of people and things, tracking, matching, colour charts, stills, memories, sizing, CDL, scopes, colours that are safe for broadcast |
| Audio | Mixer with buses, groups and links, folders and layers of tracks, mono, stereo, 5.1 and 7.1 mains, a control room, automation, equaliser, dynamics, reverb, restoration, pitch correction, harmonies in the key, voice changer, vocal remover, finding the key, matching of recordings, warp markers, ducking, loudness measurement and normalising, sound fields, ADR, speech made from text, subtitles dubbed by a voice, timecode in and out, Audio Units and VST3 plug-ins, cutting of silence, sound effects that come with it, music that is made for the film |
| Photos | Albums and smart albums, stars and labels, a map of where photos were taken (from the camera, GPX tracks or by hand), developing camera RAW and other photos, bursts that are developed as one, masks of the sky, of landscapes, of people and of ranges of light and colour, repairs and removal of things, HDR, panoramas, star trails, long exposures and places without people out of several photos, negatives turned positive, web galleries, noise reduction, films of photos, photos with depth, collages, photos in nine pieces, ID photos, cutouts, covered faces, borders with camera data, crops composed by what is in the photo, export with presets |
| Deliver | A queue; short films cut out of long ones; covers; Live Photos; H.264, HEVC, AV1, VP9, ProRes, VC-3, JPEG 2000; MP4, MOV, MXF, WebM, MKV and HLS; DCP and IMF packages; image sequences (PNG, TIFF, EXR, DPX, Cineon), animated pictures and sound files (WAV, AIFF, M4A, FLAC, MP3); SDR, PQ and HLG; copying of what is untouched, patches of finished files; EDL, FCPXML, OTIO, XML, JianYing drafts, conforming, plates for visual effects; a check of the file after it is written, and for flashes |
| Connections | Control surfaces (MIDI, wheels, controllers, OSC), links and AppleScript, scripts, hooks, remote agents. All of it is off until you switch it on |

| Colour | Audio |
|---|---|
| ![Colour page: shots, viewer, nodes, scopes, wheels and curves](docs/images/color-en.jpg) | ![Audio page: timeline, mixer, loudness](docs/images/audio-en.jpg) |

| Photos | Deliver |
|---|---|
| ![Photo page: album, photo, its settings and the strip of photos](docs/images/photo-en.jpg) | ![Deliver page: queue, viewer and timeline](docs/images/deliver-en.jpg) |

The pictures show the program itself, drawn without a window, with footage generated for tests. The file names, the cameras and the conversation in them are made up. The photos are camera files under CC0 from raw.pixls.us.

## How it is built

```mermaid
flowchart LR
  subgraph callers [Who asks]
    W[Window]
    C[Command line]
    A[AI over MCP]
  end
  R[Command registry<br/>name, parameters, undo, words in two languages]
  W --> R
  C --> R
  A --> R
  R --> E[Engine<br/>project, undo history, queue, cache]
  E --> M[Model<br/>immutable snapshots, exact time]
  E --> D[Decode<br/>containers in safe Rust, pictures by VideoToolbox]
  E --> G[Render<br/>Metal, half-float, colour]
  E --> S[Audio<br/>mixer, clock, effects]
  D --> G
  G --> V[Viewer or file]
  S --> V
```

A picture travels from the file to the screen without leaving the GPU:

```mermaid
flowchart LR
  F[Media file] --> X[Demuxer<br/>memory safe] --> H[Hardware decoder] --> T[GPU texture<br/>no copy]
  T --> I[Input transform<br/>log to linear light] --> N[Grade nodes and effects] --> O[Composite<br/>half float] --> Y[Output transform<br/>SDR, PQ, HLG] --> P[Display or encoder]
```

The crates depend on each other in one direction:

```mermaid
flowchart LR
  base --> model & color & gpu
  model --> demux & interchange
  demux & image & formats[avc, dnx, j2k, mxf, dcp and others] --> media
  model & color & gpu --> media
  media --> audio & vision
  vision --> render
  audio & render & interchange --> engine
  audio --> speech
  audio & vision --> story
  engine & speech & story --> commands
  gpu --> ui
  commands & ui --> views
  commands & mcp & views --> pounce
```

`unsafe` is used only at the edges of the system (Metal, VideoToolbox, CoreAudio, AppKit, text layout, plug-ins) and to call the libraries for AV1 and VP9. Pounce's own code that reads files from elsewhere forbids it.

## Cameras and formats

The project's first goals are the Nikon Z f, the Sony A7R V, the DJI Osmo Pocket 4, the DJI Mini 4 Pro and Apple ProRes. Their logs are identified from the files' metadata and each clip can use managed colour, the maker's own LUT, a look or nothing. Identification and log curves come from public documents and from generated files; footage from some of these cameras has not been tested yet. No maker's LUTs or SDKs are in this repository. Put your `.cube` files in `~/Library/Application Support/Pounce/LUTs/<maker>/`; the program checks by content whether they are the official ones. Nikon N-RAW and RED R3D are not supported.

The contract for formats is [docs/FORMATS.md](docs/FORMATS.md): 16 to 16,384 pixels a side, frame rates from 12 to 240 (timelines to 120). Measured on one MacBook with an Apple M4 Pro: 4K60 timelines play without late frames, and a 4K60 HEVC 10-bit export with four colour nodes runs at 1.5 times real time. 8K60 files are read but do not play in real time. Other Macs were not measured. Known limits are in the manual, [troubleshooting](docs/manual/troubleshooting.md).

## Manual

[docs/manual](docs/manual/index.md) (English) and [docs/manual/zh-CN](docs/manual/zh-CN/index.md) (简体中文): requirements and installation, a film in ten minutes, the six pages, media, editing, effects, compositions, colour, sound, photos, delivery, connections, agents, command line, [every key](docs/manual/keys.md), formats and cameras, troubleshooting and known limits. Parts of it that could not be tried (movie encodes, recording, devices, plug-in windows) rest on the program's specification.

## For AI agents

Pounce has a native [MCP](https://modelcontextprotocol.io) server with 25 listed tools, and 138 in all.

```sh
claude mcp add pounce -- /Applications/Pounce.app/Contents/MacOS/pounce mcp
```

A running program is joined when it is open; otherwise the agent gets a session without a window. Edits can be rehearsed (`dry_run`), are undoable as one step, can be batched atomically, and are guarded against overwriting someone else's changes (`expect_rev`). The agent can fetch frames, scopes and measurements and check its own work. What can harm a person's files is refused or asked for in the program.

## Command line

```sh
pounce                                   # open the application
pounce call timeline_get '{}' -p a.pounce
pounce run -p a.pounce < steps.jsonl     # one {"tool": ..., "args": ...} per line
pounce render -p a.pounce --preset youtube_4k --out a.mp4
pounce tools                             # all commands
pounce probe clip.mov                    # what is in a file
```

## Build

You need macOS 15 or later, Apple Silicon, the Xcode command line tools and the stable Rust toolchain. The shaders are compiled when the program runs.

```sh
cargo build --release -p pounce
tools/bundle.sh dist out                 # out/Pounce.app, signed ad hoc
cargo test -p pn-model                   # one crate
```

A bundle that you built yourself opens as it is. Some tests need generated footage and the hardware encoder; read [docs/DEVELOPING.md](docs/DEVELOPING.md) before you run them.

## More

- [docs/manual](docs/manual/index.md): the manual
- [docs/PROJECT_FORMAT.md](docs/PROJECT_FORMAT.md): the file format of projects
- [docs/FORMATS.md](docs/FORMATS.md): which media and deliveries are promised
- [docs/manual/agents.md](docs/manual/agents.md): the MCP server, for people who write clients
- [docs/DEVELOPING.md](docs/DEVELOPING.md): building and testing

## License

Source-available under the MIT License with the Commons Clause: use it, also commercially, change it and pass it on; do not sell the software itself. The text that counts is in [LICENSE](LICENSE). The crates that the program is linked of are listed with their licences in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md); it is also inside the app. One part, the DNxHD and DNxHR decoder in [crates/dnx](crates/dnx/NOTICE.md), is under the LGPL 2.1 or later. Because selling is restricted this is not an OSI-approved open-source license.

Nikon, Sony, DJI, Apple, ProRes, RED and the other names used here are trademarks of their owners and are used only to say what Pounce works with. Pounce is not affiliated with them.
