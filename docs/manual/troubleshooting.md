# Troubleshooting and known limits

[中文](zh-CN/troubleshooting.md) · [Contents](index.md)

## When something does not work

**macOS does not open Pounce.** It is not notarised. See [Installing](index.md#installing).

**A key does nothing.** Read the line at the bottom of the window: it says why. If you use the keys of another program, look at Settings, Shortcuts.

**A command is dim.** The palette (`⌘K`) and the menu say why it cannot be used now.

**A file is refused at import.** The message names the reason; most often there is no decoder for it ([Formats and cameras](formats.md)). `pounce probe FILE` shows what is in it, `pounce call app_info '{"topic":"media_extensions"}'` what can decode it.

**Media are offline.** The file is not where it was. Select the items, Relink, and choose a folder; files are found by their content and name.

**The picture is flat or the colours are wrong.** Look at the pipeline chip in the top bar: is the Input right, is the way Managed, LUT or Bypass? A movie that has only an ICC profile is taken for Rec.709; set its input.

**Playback drops frames.** The count is at the bottom right. **Test playback** (menu Playback) plays a minute and says how many frames were not shown, and how far picture and sound are apart on this Mac. Lower the playback resolution (the chip `1/1`), create proxies, cache a range, keep a slow clip, effect, node or track in the cache alone, or render a clip in place ([Editing in depth](editing.md#playing-what-is-slow)). Decode while playing (the cache at the lower right) decodes ProRes, CineForm, JPEG 2000 and RAW smaller in this project (CineForm and JPEG 2000 at most at half size); files are never made so. Noise reduction, optical flow and large blurs cost most.

**An effect, transition or generator does nothing.** Its plug-in is not on this Mac, or nobody has reviewed it here: Settings, Plug-ins ([Effects](effects.md#plug-ins)). The section of the effect says which.

**A formula makes nothing.** The section Expressions of the Inspector says why; Measure sound, where it listens to what was not measured yet.

**The sound comes before or after the picture.** Settings, Playback, Picture after sound.

**A render fails.** The card says where and why; Copy log takes the whole text. Damaged media stop a render unless Damaged pictures is set to conceal, and then every place is listed.

**A device or a link does nothing.** It is off until you switch it on: Settings, [Connections](connections.md). The sign in the bottom bar says what is on.

**A warning sign stands in the bottom bar.** Something is wrong with this Mac: a disk is full, a volume is disconnected, memory is short, the sound device does not answer, or the graphics processor draws nothing. Click the sign: it says what and offers what helps. It goes by itself when it is over, and your unsaved changes are kept meanwhile. When the disk of the project itself is gone, go on working and save when it is back, or save a copy elsewhere.

**A disk cannot be ejected.** Pounce says what uses it. Stop playing and cancel renders from it, or use Eject on the Media page. Files of cards and other disks are let go about two seconds after the last picture.

**A project does not open.** A damaged file is repaired, and what was repaired is said, or refused; Project versions and the hidden folder `.Name.pounce.saves` have older states. Work that was never saved is on the start panel under Unsaved work.

**Two people or programs have one project open.** The second can read it and save only under another name, or take it over. For several to work in it, share it ([Working together](index.md#working-together)).

**A subtitle is not translated.** The language of its track has to be set, and macOS 26 needs both languages (System Settings, Language & Region, Translation Languages).

**Transcription does nothing.** Permission (System Settings, Privacy & Security, Speech Recognition) and the language (System Settings, Keyboard, Dictation, Edit beside Languages). After Not now, agents do not ask again until Pounce is opened again; run Transcribe yourself, and it asks.

**A transcript is in the wrong language.** Press Use with the other language in the Transcript panel: it listens again.

**Pounce cannot record, or cannot read a disk or a folder.** System Settings, Privacy & Security: Microphone, Camera, Screen & System Audio Recording, Files & Folders. Pounce opens the right page when it asks; after Not now, begin again what needs it.

**Pounce crashed.** Open it again: the project is as it was at the last change. Diagnostics, in the menu Help, shows what a report would contain and saves it as a file; nothing is sent anywhere, and the file holds no names, paths or media.

**Something looks different from an older version.** The [changelog](../../CHANGELOG.md) says what each release changed.

## What "not done yet" means

The plan has 707 items. An item is done only when it can be reached in the window, is a command for agents with its description in two languages, has an automatic test, can be undone, saved and seen, and keeps the speed it has to keep. On 17 December 2026: 636 done, 26 with a substitute, 42 partly, 3 not. A substitute is there where an item needs a licence, a closed format or hardware of others: Pounce then says what to do instead, or writes a file to hand over. Weighted by how often an item is used, 94.8 % is done. In the table, items with a substitute are among the done ones.

Something that is not done may be there in part. This manual says what works, and says where a first version is meant.

| Area | Done | Partly | Not |
|---|---|---|---|
| Project | 24 | 1 | 0 |
| Media | 42 | 0 | 0 |
| Formats | 36 | 5 | 2 |
| Viewer and playback | 29 | 3 | 0 |
| Editing | 70 | 0 | 0 |
| Fast cutting | 9 | 0 | 0 |
| Clips | 23 | 1 | 0 |
| Multicam and nesting | 11 | 0 | 0 |
| Transitions | 13 | 0 | 0 |
| Titles | 20 | 0 | 0 |
| Subtitles and transcripts | 21 | 2 | 0 |
| Keyframes | 10 | 0 | 0 |
| Grading | 51 | 4 | 0 |
| Colour management | 29 | 2 | 0 |
| Scopes | 10 | 0 | 0 |
| Effects | 50 | 2 | 0 |
| Compositing | 32 | 0 | 0 |
| Audio | 44 | 3 | 0 |
| Audio effects | 6 | 0 | 0 |
| Analysis and assembling | 9 | 6 | 0 |
| Deliver | 41 | 2 | 0 |
| Exchange with other programs | 12 | 0 | 0 |
| Working together | 8 | 0 | 0 |
| Interface | 14 | 2 | 0 |
| Agents | 32 | 2 | 0 |
| Control surfaces and video hardware | 5 | 5 | 1 |
| Photographs | 3 | 1 | 0 |
| 360 and immersive video | 5 | 0 | 0 |
| Platform | 3 | 1 | 0 |

Not there at all: decoding Nikon N-RAW and RED R3D, grading panels with a protocol of their maker, driving a film scanner (its scans are steadied and heard: Media, Film scans), reading a colour probe directly (its readings are typed or come from a file), pictures and music made by a generator.

## Known limits

Those that a film can meet.

### Picture

- **D-Log M** is an approximation ([Colour](color.md)).
- **Rendering**: saturated colours that come near white turn a little; with True hue they do not. A project of version 0.6.0 or before keeps the rendering Pounce, which turns saturated oranges towards red: choose Pounce 2 in the pipeline. The film looks are models.
- **Logs without a published formula** (Blackmagic Film before and after Gen 5, Z-Log2, vivo Log, OM-Log400) go through the maker's LUT, which is known by its file name alone. No recordings of these cameras have been examined.
- **ACES**: there are no output transforms of ACES 1.
- **OpenColorIO**: the hue curve of version 2 is not read, and the way into ADX10 and ADX16 is not made; titles and graphics are brought back from the display by the rendering of Pounce ([Colour](color.md)). A project whose configuration is not on this Mac is rendered otherwise; the pictures and the finished job say so.
- **Traced grades**: two cameras of one timecode without reel names are taken for each other; look at what is marked.
- **Targets**: a trim has no keyframes, windows or curves, and thumbnails are made without it.
- **Auto grade** raises an exposure by at most 0.12 stop without proof in the picture and never lowers it. It takes out at most a moderate cast.
- **Colour charts**: very small charts are not found. In HDR, "as shown" brings colours outside of Rec.709 no nearer.
- **LUTs** can be off by more than can be seen, most of all with log footage, strong grades and few points; the save says by how much. Where it can be seen, 65 points are never farther off than fewer. `.cube` files have no place for windows and keys.
- **External mattes** are of nodes of clips, not of groups and timelines.
- **Sizing** of input, node, output and reference is numbers and presets, without handles in the viewer.
- **Depth** is a guess where a recording has none of its own ([Effects](effects.md)).
- **Plug-ins** are not in packages and archives. In a node of a grade a plug-in is drawn again with every picture. Kernels have no structures, templates, preprocessor, `while` or `switch`.
- **Particles**: at most 30,000. Those whose nodes follow other parameters, and large flocks, are slow. What takes too long is worked out to a time and stands still there; a warning says when.
- **Outlines** that follow people and things: at most four in one grade. What does not stand out from its background has none. Paint over a mask goes along with the middle and the size of the mask, not with what is under it. Outlines and skies that an earlier version found stay as they are; **Make outlines again** finds them as this version does, and undo brings the old ones back. Where they are not on this Mac (the cache was emptied, the film comes from another Mac), Make outlines again finds them as this version does, and they may lie otherwise: look at them.
- **Covering faces, plates and screens** misses some; a check says what it did not judge ([Effects](effects.md)).
- **Sky Replacement** may miss parts of a white sky, or take glass that shows the sky for sky, where they hardly differ from what is beside them. Check with Show Mask.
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
- **Paint over the timeline** places the picture alone.
- **Text and things** are looked for twice a second: what is seen for less time can be missed. Things have English names; common ones are found in Chinese too.
- **Keyframes** of a clip stay at their time of the clip under a ramp and under warp markers. Putting separate axes together makes a stretch straight where their ways differ.
- **Cut by voice** was tried with drawn people; look at its cuts.
- **Titles made of a template** are not brought to its next version; clips, effects and transitions of compositions are.
- **Expressions**: levels are those before effects and buses. Parameters of sound have none.
- **Titles from tables**: a table that is not UTF-8 is read in the encoding that is guessed; Text encoding says another one.
- **Lottie** animations are drawn after the description of the format and were not compared with another player. What is not drawn is named.
- **Render in place** is a picture of the output: light above 109 % of the video range is cut off, and later changes of the output do not reach it.
- **Cache alone**: not for nodes of groups and of the timeline, nodes of a clip that has effects (cache the effect or the clip), adjustment clips, and effects that look behind themselves or at other times.

- **Gapless storyline**: a timeline whose first track got gaps in another program can be changed to the storyline only when they are closed.
- **Align script** was tried with generated transcripts, **Import switcher recording** with generated recordings. The project file of a switcher is not read. Originals are found by their pictures: those in log are less alike to what the switcher recorded.

### Photos

- **Masks**: in crowds, and where people wear the same and cover one another, one can be taken for another. Hills in the haze and leaves before a white sky can be taken for the sky. Of landscapes, a town in the haze can be taken for water, and rock, bare ground and dry grass for each other. Hair and clothes are told apart by colour: where those are alike, the mask is wrong. A beard is hair; short stubble is skin. Near and far is a guess. Parts of a face may be some pixels off.
- **Remove** fills a place with other parts of the same photo. A large thing can leave traces: lines and edges that do not meet, above all at the border of the photo. People in the background who are partly hidden can leave smudges.
- **Enlarge** is for photos of up to 8192 pixels a side.
- **Exporting many RAW photos as TIFF** at once needs a lot of memory, up to about 12 GB. On a Mac with less it can become slow.
- **Profiles**: `.dcp` files of camera makers have not been tried. Of a DNG the first profile is read.
- **Merging**: HDR needs camera RAW. A panorama has at most 16,384 pixels a side and 220 megapixels; photos of different sizes, or some of them upright, are refused. Series of a camera with different exposures or focus have not been tried; generated ones have.
- **AI noise reduction** is for camera RAW alone, and leaves some noise at high sensitivities.
- **Camera RAW** is developed by macOS. Files of the DJI Mini 4 Pro and the Osmo Pocket 4 have not been examined. RAW of telephones is furthest from what the telephone shows, because that lightens single places.
- **Printing** and the soft proof of paper were tried with a printer profile that comes with macOS, not with a printer.
- **From Lightroom**: catalogs and settings were tried with generated files, not with ones that Lightroom wrote.
- **Shoot into an album** takes in what another program writes; Pounce does not control the camera. It was tried with files that were copied into the folder, not with a camera.

### Media

- **Still being written** was tried with files that a program wrote piece by piece, not with a recorder.
- AV1 and VP9 were read from generated files and the published test streams; recordings of drones, phones and screens have not been examined. 4K60 of VP9 does not play in real time where the chip does not decode it. A Mac whose chip has no AV1 was tried by leaving the chip out, not on one.
- CinemaDNG was read from generated files. Sensors of another mosaic, three samples a place and lossy JPEG are developed by macOS picture by picture. Tables of hue and saturation and corrections of the lens in the file are not applied; the sound beside a film is imported by itself; CinemaDNG in MXF is not read.
- Ogg files that were joined are played one part after the other; a part of another form (other channels, another rate) is not, and the Inspector says how much that is. E-AC-3 of 7.1 and Atmos are heard as macOS decodes them; no such recording has been examined.
- Damage in Motion JPEG, MPEG-2, ProRes and VP9 may show as wrong pictures without a mark.
- Some broadcasts in MPEG-2 are not shown exactly: small squares of the picture may look a little different. Pounce says so when the file is imported; where it counts, convert it to ProRes first.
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
- VST3 was tried with the sample plug-ins of its makers, not with plug-ins that are sold.
- MIDI time code has no code for 23.976 and for 29.97 without drop frame: they are sent as 24 and 30.
- Headphones that report their motion, devices of MIDI and sources of LTC have not been tried; stand-ins have.

### Delivery

- H.264 at a constant, very low bit rate goes over it (2.7 instead of 2 Mb/s on noise); the job says so.
- Several encoders at once were tried on a Mac with one only.
- The check for flashes was not compared with a commercial analyser.
- AV1 and VP9 are written on the processor, and take many times as long as H.264 and H.265; two passes are not offered for them.
- Opus is encoded by macOS, at any bit rate with little below about 60 Hz (at 40 Hz two fifths are left, at 20 Hz a tenth). 5.1 and 7.1 are written as WAV.
- HLS is one rendition with its sound inside, without encryption; it is not imported. Subtitles of WebM and HLS are written beside them. HLS from a server and WebM in browsers were not tried.
- AAF files and turnovers of sound have not been opened in another editing or audio program.
- `vfx`, `qc` with `flash`, the report and the EDLs of a conform, and patching by a range of time have no place of their own in the window; use the command line or an agent. Plates have no CDL beside them.
- Copy what is untouched takes only what it can prove to be the same, in whole groups of pictures. Where groups need the ones before them, as H.265 of many cameras has it, only what lies behind the first picture of the recording is copied, up to the first change.

### Connections

- Agents of other machines were tried on one Mac, not with a program of another maker on another machine; OSC of other devices was not tried with a tablet.
- Control surfaces, screens and cameras were tried with stand-ins, not with real devices. The actions of Pounce have not been tried in Shortcuts.
- Pictures on the keys of a device are not shown.
- A recording of the screen is lost when Pounce or the Mac stops before it was ended.

### Interface

- The interface in Japanese, Korean, Spanish, French and German has not been read by anybody whose language it is.
- VoiceOver itself was not tried; what it is told (names, roles, values, actions) was checked.
- Handles of the ease of a transition in its graph, and new points of a curve at any place, need a pointer.

### Speed, as measured on a Mac with M4 Pro

- 4K60 with grades, titles, layers and dissolves plays without late pictures. 8K60 does not.
- Jumping in graded long-GOP 4K takes up to 0.14 s, in 8K up to half a second.
- Renders of 4K60: about 1.5 times real time in H.265 10 bit, about real time in H.264.

On other Macs it will be different. It has not been measured there.

### Projects

- Two programs that write into one project at the same time, copies of projects made by other programs, and disks without file numbers (exFAT, servers) can make it unclear which unsaved work belongs to which copy. Pounce then says "perhaps" and leaves the choice to you; nothing is thrown away.
- iCloud Drive as the place of a project has not been tried.

## Reporting a problem

Say what you did, what you expected and what happened, with the version (About Pounce) and, if you like, the file that Diagnostics saves: read it first. Please do not send footage that is not yours to give.

Back to the [contents](index.md).
