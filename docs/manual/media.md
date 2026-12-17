# Media

[中文](zh-CN/media.md) · [Contents](index.md)

## Importing

- `⌘I` (Import media), or drop files and folders on the window. Files stay where they are; folders become bins. What is refused is named with its reason.
- Numbered pictures are stills. Import as sequence makes one clip of them, and Stills as one clip of those that are in the Pool already. OpenEXR and DPX in numbers, CinemaDNG that says its rate or timecode, and photographs taken at equal intervals, are one clip by themselves.
- Recordings that a camera wrote in several files are one item ([Formats and cameras](formats.md)).
- **Still being written** (Inspector, Files): a transport stream, an MXF file or a fragmented MP4 that a recorder or a copy is still writing. Its length and pictures follow what is written, every second, without being told as another file; a picture at the end of a transport stream that may not be whole yet waits for the next one. Switch it off when the file is complete, and all of it is read.
- **Watch folder** (File, Import): what is written into this folder from now on is imported, each file once, when it has not changed for two seconds and is there to its end. Files that do not say how long they are are waited for longer (transport streams and AAC five seconds, others half a minute), and what is written into them later comes to the same item. `pounce call media_import` with `watch` lists what waits and why. The same command ends it.

## Copying cards

- **Copy and import** (Media page) copies a card with all its companion files, reads every copy back, compares checksums and writes a list of them (`.mhl`). Nothing is overwritten. When the result does not say that everything was read back, do not erase the card.
- **Ingest presets** (File): where to copy, the subfolder, new names, the bin, keywords, scene, colour space or LUT, and proxies. Names take words in braces such as `{date}`, `{camera}`, `{card}`, `{counter:3}`. What lies beside a recording is renamed with it. Choose the preset beside Copy to on the Media page. When a camera card is connected, Pounce says so, and Copy card with preset copies it.
- **Verify copies** (File) holds the files of a folder against its list: which ones changed, are gone, or are in no list.
- Copies on several disks at once, and rules such as another colour space for one camera, are set by command and kept in the preset. Whole paths are wanted:

```sh
pounce call media_manage '{"op":"ingest_save","name":"Two disks","values":{"to":"/Volumes/A","also":["/Volumes/B"],"rename":"{date}_{counter:3}","bin":"Rushes/{date}"}}'
pounce call media_manage '{"op":"ingest","preset":"Two disks","paths":["/Volumes/CARD"]}' -p film.pounce
```

**Import from photo library…** (File) opens the picker of macOS. Pounce sees only what you pick; it is copied and checked like the files of a card, into a folder called Photo library. Of a Live Photo the still comes. Only you can open it: agents cannot.

## Recording the screen and cameras

Record screen and camera (menu Pounce) records screens, windows, cameras, a microphone and the sound of the Mac at the same time, up to four pictures, each into a file of its own. It is off until you switch it on in Settings, Connections, Screen and camera recording.

1. In the section Screen and camera recording of the settings, tick what is recorded.
2. Press Record, or use the command. The first time Pounce asks for what macOS has to allow; for the screen and the sound of the Mac, switch Pounce on in System Settings and open it again. The bottom bar says that a recording is running.
3. Stop puts the files into the bin Recordings, or with Onto the timeline at the playhead on the timeline as well. They lie in the folder `Recordings` beside the project. Discard keeps nothing.

Pictures are H.265 of 25 to 60 frames a second. Only you can begin a recording: agents and control surfaces cannot.

Capture sticks (UVC, with HDMI or SDI in) are cameras here. Each lists its sizes and rates; a recording of cameras and sticks alone has their rate, also 23.976 and 24, and the size that you choose (`capture op=record format=1920x1080`). The time code of the first frame is the time of day (at 29.97 and 59.94 as drop frame, which keeps to the clock), or one that you give (`timecode=01:00:00:00`, drop frame `01:00:00;00`). The sound of a stick is a microphone of its own: tick it as well.

### Capture cards and tape

The inputs of a capture card come through a plug-in (`.dylib`) in the folder Capture Cards: Settings, Capture cards, Show folder. None comes with Pounce; `crates/media/include/pounce_card.h` in the source says how one is written. Allow it: it is a program of another maker and runs in a process of its own; a file that changes is asked about again, and an agent cannot allow one. Its inputs are then listed and used like cameras, also for grading a live input. Tried with a simulated card; not with a real one yet.

Where a deck or a camera is behind an input, tick that input alone: **Rewind**, **Play**, **Stop**, **Forward** and **Go to** drive it, and **Record** has it record on its own tape or card. **Batch capture…** takes a list of places of the tape (a table with Name, In, Out and Reel, an ALE or an EDL). Each place is wound to, played and recorded frame for frame into a file of its own, with its time code and reel. Pre-roll, handles and codec are above the button. If the list names several reels, Pounce asks for each tape: put it in and press **Tape is in**.

### Film scans

Pounce drives no film scanner. Scan with the scanner's own program into numbered DPX, TIFF or PNG pictures that show the holes along the edge of the film (overscan), and import them as one clip (as a sequence, at the rate of the film).

- **Stabilise film by its perforations** (menu Clip) holds the film still by its holes: what the scanner shook goes, what the camera did stays. It corrects shifts alone and holds still unless **Hold still** is switched off in the Inspector.
- The optical sound track beside the holes becomes sound: ask the assistant, or use `capture` with `op=scan` from a script or the command line. A track of variable area is found by itself; for another, say where it lies (`track`). The sound is placed under the pictures and linked to them, 21 frames later than it lies on the film with holes along both edges (35 mm), 26 with one row (16 mm); `advance` gives another number.

Checked with scans that a program drew (holes, a picture, a track with a tone); not yet with scans of real film. Tracks of variable density and digital tracks are not read.

## What is known of a recording

![The Pool as a table, and what the camera wrote](images/metadata.jpg)

- The Inspector, tab Metadata, shows what the camera wrote: camera, lens, recording format, shutter, white balance, ISO and so on, as far as the file has it.
- A recording that the camera made upright or upside down is shown as it was meant. Rotation turns it further. Stabilising, tracking, masks and faces look at the picture as it is shown; what an earlier version measured of a turned recording has to be measured again.
- **Fields of one's own** (Inspector of the project): text, number, date, choice or checkbox. They are filled in for one or several items in the Inspector, and are found (`field:mood=calm`), burned in and used in names (`{mood}`) like the others.
- **Timecode from LTC** (Media, Analyse): where a channel of the sound carries LTC (a timecode box on the microphone input of a camera, or a channel of a recorder), it becomes the start timecode of the item, at every rate from 23.976 to 60 and drop frame. Places where the code could not be read or jumps are named. Code of another rate than the pictures is not taken; the message says why.
- **Save metadata** (File, Save) writes a list (CSV), **Import metadata** (File, Import) reads one: its rows are matched by file, name, timecode or reel, and what would change is shown before anything is written. Rows that fit nothing are named.

## Bins

![A smart bin with its rules](images/smart-bin.jpg)

- Bins hold items, timelines and other bins. A smart bin is a search that keeps itself up to date; its rules are rows in the Inspector, with and, or and not.
- **Automatic smart bins** makes bins by camera, day, colour space, rate, keyword, who speaks, what is seen, unused and offline, as far as there is something for them.
- **Open bin in window** (menu of a bin) shows a bin beside the Pool, with a view, a sorting and a filter of its own.
- **Shared bins** are seen by every project of this Mac, for example music and logos. They remember the files with what is known of them, and LUTs and presets; the files stay where they are. They are used by command:

```sh
pounce call shared_bin '{"op":"create","bin":"Music"}'
pounce call shared_bin '{"op":"add","bin":"Music","ids":["media:1"]}' -p film.pounce
pounce call shared_bin '{"op":"use","bin":"Music"}' -p other.pounce
```

## Finding

The search of the Pool takes words, and fields such as `cam:zf`, `space:nlog`, `used:0`, `rating`, `date`, `take:3`, `person:Anna`. With items chosen, `1` to `5` give stars and `6` to `9` a label. What Pounce finds in the pictures is written there when you ask for it; everything is measured on this Mac.

| What | How |
|---|---|
| Sharpness, exposure, shake, closed eyes | Judge quality and Find best frames, in the menu of media items |
| Shot size, people, main colours | `media_analyze` with `shot_type` and `write`; the Inspector shows them |
| Slates | `media_analyze` with `slate` and `write`: scene, shot, take, roll and production, where a slate can be read at the head or the tail |
| Faces | `media_analyze` with `faces`: followed and grouped by person over all footage, as far as faces can be told apart: look at the groups; with names they are found by `person:`. Names that are there stay, an empty one takes a name away |
| Text and things in the picture | Find text and things, in the menu of media items. Type a word of a sign into the search: the recording is found, the source viewer stands where the word is seen, and a box lies on it. `seen:exit` looks in pictures alone |
| The best of several takes | Compare takes, in the menu of media items that are transcribed: every line that is said more than once, the best reading first, with the reasons |
| Speech, music, crowd, effects, silence | `media_analyze` with `sound` and `write`; found by `sound:speech` |
| Anything in words, or by an example | `media_search` |

```sh
pounce call media_search '{"query":"people, close-up","measure":true}' -p film.pounce
pounce call media_search '{"like":"media:7@3.2"}' -p film.pounce
pounce call media_analyze '{"op":"slate","ids":["media:1"],"write":true}' -p film.pounce
pounce call media_analyze '{"op":"faces","ids":["media:1","media:2"],"names":{"1":"Anna"}}' -p film.pounce
```

`media_search` takes English and Chinese words for things, light, people, framing and camera moves, and says which words it does not know. Grouping by person is a suggestion: look at the pictures before you give names. What is detected has gaps; nothing here replaces looking.

## Scenes

Detect scenes finds the cuts and dissolves of a movie and shows them in a list, with a sensitivity; every one can be left out. Subclips of scenes makes an item of each scene, Timeline of scenes a timeline that is cut there. Split at scenes does the same to a clip on the timeline.

## Photos and layered pictures

Photos have a page of their own: [Photos](photos.md).

A TIFF or PSD with layers becomes a stack of clips with **Split layers** (menu Clip); what a layer cannot keep is named, and how far the stack is from the flattened picture; where the stack looks different, the layers that show there are named. Documents in CMYK or Lab, and documents whose flattened picture differs from the stack mostly where no layer is, are not split. A PSD saved without its flattened picture is drawn from its layers. A grey document is shown by the tone curve of its profile.

## 360 video, both eyes, depth

- A **360 video** that says so is one at once; of others a person says it (`media_set`, `projection`). In a timeline of everything around (settings of the timeline) **Look around** shows a flat view that a drag turns; clips, titles and pictures are put into it, turned, or made a flat view in the Inspector under 360 video. Renders with the shape 2:1 say that they are 360 video (MP4, MOV, WebM, MKV). Files of both eyes side by side or above each other (VR180), of a part of everything around, or turned by a pose are drawn so; other projections (cube maps, meshes) are named at import and shown flat. A compound clip of a 360 timeline is one of everything around as well.
- **Spatial video** (MV-HEVC) is edited with both eyes in a timeline that has them; Left eye and Right eye show one of them, the Inspector adjusts the convergence, and an HEVC render writes both.
- **Two cameras of a rig**: choose the recording of the left eye, then that of the right eye, and Pair as both eyes (menu of media items, Analyse). The right one follows the left one at the same timecode, or `offset` frames later (`immersive`, `op=pair`). Both are read as the left recording is: its colour space, range, exposure, development and decoding hold for the right eye too. A pair that is copied into another project takes its right eye along. Align eyes (menu Clip) measures at the playhead how the right eye lies against the left one (higher or lower, turned, larger or smaller) and sets Right Eye Up, Roll and Size in the Inspector under Eyes, so that it lies on the left one; it also says how deep the picture is. Floating windows (Inspector, Eyes) make the left border of the left eye and the right border of the right eye black, as wide as you set at the top and at the bottom.
- **Both eyes at once**: the viewer shows them side by side, above each other, or as an anaglyph for red and cyan glasses (menu View). A render of one picture a frame writes the eye that a flat picture shows, or both side by side, above each other, or as an anaglyph (render setting Both eyes); side by side, each eye gets half of the frame.
- **VR180**: a timeline of the half in front is as wide as high (settings of the timeline: VR180). Recordings of fisheye lenses are drawn into it when their projection is set to fisheye (`media_set`, `projection`, `fisheye_fov`: the degrees that the circle sees, 180 if not said); a picture twice as wide as high holds both eyes, the left one at the left (Swap Eyes in the Inspector for cameras that record it the other way round). Renders of it say that they are half of everything around (MP4, MOV). The viewer with both eyes side by side and Look around shows what each eye of a headset would see. A headset with a browser shows it as well: [Connections](connections.md#in-a-headset).
- **Patches**: `immersive` with `op=patch` takes what the chosen clips show at a place (the ground below, 60 degrees wide, unless you say another place) as a flat timeline of its own and puts it back where it was. What you put over it in that timeline (paint, a picture, a title, effects) covers that place, for example a tripod.
- Recordings **with depth** have an aperture and a focus point in the Inspector under Depth of field. Both can have keyframes.

## Proxies and copies

- Create proxies, Attach proxies, Remove proxies; Use proxies (`⌥⌘P`) switches them on and off. Copies that the camera made are used when they hold the same frames.
- Transcode makes ProRes copies with every sound track of the recording, for example of recordings of variable rate.
- **Optimised media** are copies of full size in ProRes that are used while playing only, with proxies switched off too. They lie in the cache, and are not used any more when the recording changes; recordings with transparency have none. Without `ids` they are made of what is hard to play on this Mac:

```sh
pounce call media_proxy '{"op":"optimize","ids":["media:1"]}' -p film.pounce
pounce call media_proxy '{"op":"clear"}' -p film.pounce
```

- What else makes slow passages play, the cache and rendering in place, is in [Editing in depth](editing.md#playing-what-is-slow).
- `media_manage` copies or moves the media of a project into one place, with handles if you like, and links them there. With handles, QuickTime, MP4, MXF whose pictures each stand alone (such as DNxHR, ProRes and JPEG 2000), AVI and Matroska whose pictures each stand alone (such as Motion JPEG, DV and FFV1; their sound only when it is PCM) and runs of numbered pictures are cut to what is used, without decoding; `op=plan` says of every other file why it is copied whole. Extracted sound (`extract_audio`) is a Broadcast Wave that keeps the timecode of the recording with its rate. `media_usage` finds what is not used and what is there twice.

Next: [Editing in depth](editing.md).
