# Troubleshooting and known limits

[中文](zh-CN/troubleshooting.md) · [Contents](index.md)

## When something does not work

**macOS does not open Pounce.** It is not notarised. See [Installing](index.md#installing).

**A key does nothing.** Read the line at the bottom of the window: it says why. If you use the keys of another program, look at Settings, Shortcuts.

**A command is dim.** The palette (`⌘K`) and the menu say why it cannot be used now.

**A file is refused at import.** The message names the reason; most often there is no decoder for it ([Formats and cameras](formats.md)). `pounce probe FILE` shows what is in it, `pounce call app_info '{"topic":"media_extensions"}'` what can decode it.

**Media are offline.** The file is not where it was. Select the items, Relink, and choose a folder; files are found by their content and name.

**The picture is flat or the colours are wrong.** Look at the pipeline chip in the top bar: is the Input right, is the way Managed, LUT or Bypass? A movie that has only an ICC profile is taken for Rec.709; set its input.

**Playback drops frames.** The count is at the bottom right. Lower the playback resolution (the chip `1/1`), create proxies, or render a part into the cache (Cache range, Render in place). Decode while playing (the cache at the lower right) decodes ProRes and RAW smaller in this project; files are never made so. Noise reduction, optical flow and large blurs cost most.

**The sound comes before or after the picture.** Settings, Playback, Picture after sound.

**A render fails.** The card says where and why; Copy log takes the whole text. Damaged media stop a render unless Damaged pictures is set to conceal, and then every place is listed.

**A disk cannot be ejected.** Pounce says what uses it. Stop playing and cancel renders from it, or use Eject on the Media page. Files of cards and other disks are let go about two seconds after the last picture.

**A project does not open.** A damaged file is repaired, and what was repaired is said, or refused; Project versions and the hidden folder `.Name.pounce.saves` have older states. Work that was never saved is on the start panel under Unsaved work.

**Two people or programs have one project open.** The second can read it and save only under another name, or take it over.

**A subtitle is not translated.** The language of its track has to be set, and macOS 26 needs both languages (System Settings, Language & Region, Translation Languages).

**Transcription does nothing.** Permission (Browser, Transcript, Allow) and the language (System Settings, Keyboard, Dictation, Languages).

**Pounce crashed.** Open it again: the project is as it was at the last change. Diagnostics, in the menu Help, shows what a report would contain and saves it as a file; nothing is sent anywhere, and the file holds no names, paths or media.

**Something looks different from an older version.** The [changelog](../../CHANGELOG.md) says what each release changed.

## What "not done yet" means

The plan has 707 items. An item is done only when it can be reached in the window, is a command for agents with its description in two languages, has an automatic test, can be undone, saved and seen, and keeps the speed it has to keep. On 2 December 2026: 488 done, 84 partly, 135 not. Weighted by how often an item is used, the done ones are 81.4 %.

Something that is not done may be there in part. This manual says what works, and says where a first version is meant.

| Area | Done | Partly | Not |
|---|---|---|---|
| Project | 18 | 5 | 2 |
| Media | 25 | 10 | 7 |
| Formats | 19 | 5 | 19 |
| Viewer and playback | 12 | 12 | 8 |
| Editing | 55 | 6 | 9 |
| Fast cutting | 2 | 1 | 6 |
| Clips | 10 | 10 | 4 |
| Multicam and nesting | 6 | 3 | 2 |
| Transitions | 10 | 1 | 2 |
| Titles | 6 | 4 | 10 |
| Subtitles and transcripts | 16 | 5 | 2 |
| Keyframes | 5 | 3 | 2 |
| Grading | 30 | 11 | 14 |
| Colour management | 18 | 5 | 8 |
| Scopes | 8 | 2 | 0 |
| Effects | 28 | 7 | 17 |
| Compositing | 10 | 0 | 22 |
| Audio | 26 | 6 | 15 |
| Audio effects | 4 | 2 | 0 |
| Analysis and assembling | 1 | 9 | 5 |
| Deliver | 24 | 5 | 14 |
| Exchange with other programs | 6 | 0 | 6 |
| Working together | 3 | 0 | 5 |
| Interface | 7 | 7 | 2 |
| Agents | 27 | 2 | 5 |
| Control surfaces and video hardware | 0 | 0 | 11 |
| Photographs | 0 | 0 | 4 |
| 360 and immersive video | 0 | 0 | 5 |
| Platform | 1 | 2 | 1 |

Not there at all: control panels, video output cards, 360° video, object-based sound, Dolby Vision and HDR10+ mastering, DCP and IMF, render nodes, upload, VST3, AAF, OpenColorIO, particles and 3D in compositions.

## Known limits

Those that a film can meet.

### Picture

- **D-Log M** is an approximation ([Colour](color.md)).
- **Rendering**: the default turns the hue of very saturated colours a little; True hue does not. The film looks are models.
- **ACES**: there are no output transforms of ACES 1 and no ACES Metadata Files.
- **Auto grade** raises an exposure by at most 0.12 stop without proof in the picture and never lowers it. It takes out at most a moderate cast.
- **Colour charts** solved for a display leave strong colours off; solved for light they do not. Very small charts are not found.
- **LUTs** of 17 points are a little off for strong grades; 33 and 65 are not. `.cube` files have no place for windows and keys.
- **External mattes** are of nodes of clips, not of groups and timelines.
- **Sizing** of input, node, output and reference is numbers and presets, without handles in the viewer.
- **Depth** is a guess ([Effects](effects.md)).
- **Outlines** that follow people and things: at most four in one grade. What does not stand out from its background has none. Paint over a mask goes along with the middle and the size of the mask, not with what is under it.
- **Covering faces, plates and screens** misses some; a check says what it did not judge ([Effects](effects.md)).
- **Camera shake** (effect): beside small bright lights it may overshoot, in HDR up to one and a half times.
- **Tint, invert, posterize, edge detect** may have another brightness in HDR than in SDR in some places, such as behind a LUT.
- **Light leak, flash, film strip** paint with a white of 203 nits, whatever the timeline's white is.
- **Flip** mirrors about the anchor: with an anchor beside the middle the picture moves.
- **Directional, radial, zoom and box blurs** are exact in files and slow there with large amounts; previews are a little different on very fine detail.
- **Shrink and grow** of a key is at most 255 pixels.
- **Lanczos** at a quarter of the size shows fine patterns more in the viewer than in files.
- **HDR displays**: reference modes and the brightness of white in them were not looked at on a display.
- **Turned recordings**: what an earlier version measured of a recording that was turned (stabilising, tracking, masks) has to be measured again.

### Editing

- **Ripple keeps sync** trims one edit at a time.
- **Synced angles** are stills, and Paint over the timeline places the picture alone.
- **Keyframes** of a clip stay at their time of the clip under a ramp and under warp markers. Putting separate axes together makes a stretch straight where their ways differ.
- **Cut by voice** was tried with drawn people; look at its cuts.
- **Titles made of a template** are not brought to its next version; compositions are.

### Media

- Damage in Motion JPEG, MPEG-2, ProRes and VP9 may show as wrong pictures without a mark.
- Interlaced 10-bit and 4:2:2 H.264 is decoded on the processor; how fast was not measured.
- Alpha of DNxHD and DNxHR inside the rows, 12 bits of them, AVC-Intra, XAVC, XF-AVC and XDCAM were read from generated files; recordings of these cameras and encoders have not been examined.
- ProRes RAW was measured with generated files.
- A film that is overwritten by another one of the same size and the same ends may not be noticed at once.
- Image sequences may lack up to ten numbers in a row.
- More than about 120 files looked at in one moment can use up the hardware decoders of the Mac for a moment.
- A film of one picture an hour is shown as 24 pictures a second.
- Fonts are not in an archive; they are named.

### Sound and titles

- True peak can pass its limit by up to 0.6 dB in programmes with much energy above 20 kHz.
- 5.1 and 7.1 are written as WAV files of the main output alone, without a loudness target. With a divergence between 0 and 100 % the stereo made of them is up to 3 dB louder than the stereo of the same sound would be. Effects on such an output work pair by pair.
- A clip that has repaired samples and is a compound or multicam clip loses the repair where something inside it is moved.
- In Japanese titles a Latin word with digits may break in its middle.

### Delivery

- H.264 at a constant, very low bit rate goes over it (2.7 instead of 2 Mb/s on noise); the job says so.
- Several encoders at once were tried on a Mac with one only.
- The check for flashes was not compared with a commercial analyser.
- `vfx`, `conform`, `qc` with `flash`, and patching by a range of time have no place of their own in the window; use the command line or an agent. Plates have no CDL beside them.
- AV1 cannot be written: macOS has no encoder for it.

### Interface

- VoiceOver itself was not tried; what it is told (names, roles, values, actions) was checked.
- Handles of the ease of a transition in its graph, and new points of a curve at any place, need a pointer.

### Speed, as measured on a Mac with M4 Pro

- 4K60 with grades, titles, layers and dissolves plays without late pictures. 8K60 does not.
- Jumping in graded long-GOP 4K takes up to 0.14 s, in 8K up to half a second.
- Exports of 4K60: about 1.5 times real time in H.265 10 bit, about real time in H.264.

On other Macs it will be different. It has not been measured there.

### Projects

- Two programs that write into one project at the same time, copies of projects made by other programs, and disks without file numbers (exFAT, servers) can make it unclear which unsaved work belongs to which copy. Pounce then says "perhaps" and leaves the choice to you; nothing is thrown away.
- iCloud Drive as the place of a project has not been tried.

## Reporting a problem

Say what you did, what you expected and what happened, with the version (About Pounce) and, if you like, the file that Diagnostics saves: read it first. Please do not send footage that is not yours to give.

Back to the [contents](index.md).
