# Deliver

[中文](zh-CN/deliver.md) · [Contents](index.md)

## A job

The card New job is what would be rendered now. Press it to see all settings in the Inspector: File, Video, Colour, Audio and Advanced. Add to queue makes a job of it and keeps its range; later marks and edits of the range change nothing of the job, unless you set its range again.

Render all (`⇧⌘↩`) renders what waits, in order. Pause, Resume, Cancel, Duplicate and the order are in the menu of a job. `D` holds a job: Render all skips it. A job can go on rendering while you work.

Before a job is rendered its checks say what is wrong: media that are missing, too little space on the disk, loudness, subtitles. Look at pictures and listen looks deeper and takes longer.

**Names.** The file name takes words in braces: `{timeline}`, `{project}`, `{size}`, `{counter}`, `{date}` and others; a `/` makes a folder. When the name is taken: ask, number, replace or skip.

## Presets

| Group | Presets |
|---|---|
| Web | YouTube 4K and 1080p, Bilibili 4K and 1080p, Vimeo 4K, X 1080p, Weibo 1080p, H.265 10 bit high quality, H.264 4K and 1080p, AV1 10 bit, WebM (VP9, Opus), HLS 1080p |
| Social | Vertical 1080 × 1920 and 2160 × 3840, portrait 4:5, square, YouTube Shorts, TikTok, Douyin, Instagram Reels and feed, Xiaohongshu 3:4, WeChat Channels |
| HDR | HDR10 4K (PQ), HLG 4K, YouTube 4K HDR, Bilibili 4K HDR |
| Master | ProRes 422 HQ, 4444, 4444 XQ, 422, 422 LT, H.265 4:2:2 10 bit, with alpha as ProRes 4444 or H.265, every clip as ProRes 422 HQ as it was shot; DCP 2K flat, 2K scope and 4K flat; IMF master as JPEG 2000 and as ProRes 422 HQ |
| Review | 720p with timecode, dailies 1080p with names and timecode, ProRes Proxy |
| Audio | WAV 24 bit and 32 bit float, AIFF, M4A (AAC), Apple Lossless, FLAC, stems |
| Images | PNG, TIFF, DPX and EXR sequences, with alpha as PNG or EXR, GIF, animated WebP, animated PNG |

A preset is a start: every setting can be changed. Save as render preset keeps your own for all projects; they can be exported, imported, renamed and brought back after they were removed. Names of services are used to say what the preset is for; check the service's own rules.

## What can be written

| | |
|---|---|
| Movie | H.264, H.265 8 bit and 10 bit 4:2:0, H.265 10 bit 4:2:2: MP4, MOV, MKV |
| | ProRes Proxy, LT, 422, HQ, 4444, 4444 XQ: MOV |
| | AV1, 8 and 10 bit 4:2:0: MP4, WebM, MKV. VP9, 8 and 10 bit 4:2:0: MP4, WebM, MKV. Up to 8192 × 4352, on the processor |
| | HLS (.m3u8): H.264, H.265 and AV1 of 4:2:0 with AAC, in segments of about six seconds, with playlists; the segments are in a folder beside the file |
| | VC-3 LB, SQ, HQ (8 bit) and HQX (10 bit), 4:2:2, and VC-3 444 (10 bit, Y'CbCr 4:4:4, for outputs of BT.709 or BT.2020): MXF with PCM 16 or 24 bit, on the processor. OP1a is one file; OP-Atom (MXF operational pattern, Advanced) is the pictures in the file you name and every stream of sound beside it (`name_A1.mxf`). With `as11.shim=…` and the other `as11.` keys in Metadata the file carries AS-11 core metadata. Read back by Pounce; not yet opened in other programs |
| | JPEG 2000 and HTJ2K, 4:2:2, 8, 10, 12 or 16 bit (JPEG 2000 depth, Advanced; 10 unless you choose): MXF with PCM 16 or 24 bit, OP1a or OP-Atom, with timecode; lossless when the bit rate is 0, otherwise within the bit rate |
| Packages | DCP for cinemas, IMF masters, packages for stores: [below](#packages-for-cinemas-and-stores) |
| Alpha | ProRes 4444, H.265 8 bit in MOV, PNG, TIFF, EXR, animations |
| Pictures | PNG 8 and 16 bit, JPEG, HEIC, TIFF 8 and 16 bit, EXR (half or 32 bit float; none, RLE, ZIPS, ZIP, PIZ, DWAA, DWAB), DPX 10, 12 and 16 bit, Cineon 10 bit (in the colour space Cineon Film Log), JPEG 2000 or HTJ2K 8, 10, 12 or 16 bit (`.j2c`, lossless; 12 unless you choose) |
| Animation | GIF, animated PNG, animated WebP, HEICS |
| Sound in a movie | AAC, Apple Lossless, PCM 16, 24 and 32 bit float (MOV, MKV), Opus (48 kHz; WebM, MKV and MP4; WebM takes Opus alone); mono, stereo; several streams (tracks, buses, roles, languages) |
| Sound alone | WAV, AIFF, M4A, FLAC, MP3 (44.1, 48, 32, 22.05, 24, 16 kHz; constant bit rate); 5.1 and 7.1 as WAV, with the main output |
| Sizes | 16 to 16,384 pixels a side, even numbers; the encoder of the Mac may take less |
| Rates | 5 to 120 frames a second, the usual fractions included |

Not written: VC-3 as RGB, of 12 bits or interlaced; encrypted DCPs (and their KDMs). Frames are never sent to a service; there is no upload.

**Rate.** Set a bit rate, or 0 and a quality. Rate control is variable or constant. Known: H.264 with a constant rate does not reach the rate in very flat pictures, because MP4 allows no filling, and at a very low rate may go over it; the job says so. Two passes are of H.264 and H.265, and need an average bit rate and no alpha; where the encoder of a Mac refuses them, the job says why. AV1 and VP9 take many times as long as H.264 and H.265. Several encoders at once and two passes are off unless you ask for them; several encoders were tried on a Mac with one only.

**Copy what is untouched.** With this setting (Advanced) pictures that nothing has changed are copied from recordings of the same codec, size, rate and colours as they are, and only the rest is encoded: single pictures of ProRes and all-intra files, whole groups of pictures of H.264 and H.265. It works with MOV and MP4 of H.264, H.265 and ProRes; groups that need the one before them are copied behind it. A recording that was cut and goes on behind the cut is one; what is burned in is encoded with its group alone. Sound is always encoded. The job says how many were copied and why others were not.

**Patch the file that is there.** A range of the timeline replaces the same pictures inside a finished ProRes or all-intra movie; every other picture and the sound stay as they are. Fragmented, interlaced and long-GOP files and varying rates are refused with the reason. Its timecode says which pictures go, or you do:

```sh
pounce call render '{"op":"patch","path":"master.mov","from":"00:01:10:00","to":"00:01:12:00","overwrite":true}' -p film.pounce
```

**Files.** One file, or one for every clip, with handles, in the size and rate of its source if you like. Burn in subtitles, timecode, texts at six places and a watermark. Subtitles can be tracks in the file (MP4, MOV, MKV) or files beside it (SRT, VTT, TTML, ASS). Chapters come from the markers. Burn in annotations draws what was drawn on markers; Only roles renders the clips of some [roles](editing.md#tracks-in-order); Matte of a node writes the key of a node instead of the picture.

## Packages for cinemas and stores

With **Package** (File, in the settings of a job) the job writes a folder in place of a file. Presets: Master. A folder that is there already can be looked at:

```sh
pounce call render '{"op":"validate","path":"Film.dcp"}' -p film.pounce
```

### DCP

A folder `.dcp` for cinemas, SMPTE or Interop (DCP standard), with pictures of JPEG 2000 in X'Y'Z'. Nothing is encrypted.

- **Picture** (DCP picture): 2K or 4K, flat 1.85, scope 2.39 or full 1.90. The timeline is fitted into it, with black around. 24, 25, 30, 48, 50 or 60 frames a second, in 4K up to 30.
- **Sound**: 24 bit at 48 kHz, with the channels of the main output (Channels: As the timeline): 5.1, 7.1, or stereo in L and R of a 5.1.
- **Subtitles** (Embed subtitles) are text with its size, place, colours, border or shadow, fades and font. A font that does not allow it, or lacks letters, is replaced by one of the Mac; Subtitle font names a font file. What a DCP cannot say of their look is left out and told.
- **A timeline of 23.976** is delivered at 24 with At another rate: Every frame once makes picture and sound 0.1 % faster, Same length shows one of a thousand frames twice.
- **Supplement to**: choose the folder of another DCP, and the new one uses its pictures and holds only its own sound and subtitles. Both have to be of the same rate, standard and picture.
- Reel length and content kind are settings too.

### IMF master

A folder `.imf`, the master that other versions are made from. Not encrypted.

- **Picture**: JPEG 2000 (RGB 4:4:4 of 12 bits, without loss unless you set a bit rate) or ProRes 422 LT, 422, 422 HQ, 4444 or 4444 XQ, in the size of the job and at 23.976, 24, 25, 29.97, 30, 50, 59.94, 60 or 120 frames a second. The output is BT.709, BT.2020, BT.2100 (PQ or HLG) or P3 D65 PQ.
- **Sound**: 24 bit at 48 or 96 kHz, with the channels of the main output: stereo, 5.1 or 7.1.
- **Subtitles**: the first track, as IMSC 1.1 text with its look (Embed subtitles).
- **Supplement to**: choose the folder of another master, and the new one plays its pictures with sound and subtitles of its own, for another language.
- At 29.97 and 59.94 the last frame may be shown up to four times more, because such a master has a multiple of five frames. The job says so.

### Packages for stores

They are made of an IMF master of ProRes, whose folder you choose under Master; its pictures and sound are taken as they are.

- **Film package** writes a folder `.itmsp` with a `metadata.xml` (film5.3), for a film whose description the store has already. It takes 1080p and 4K of BT.709 in ProRes 422 HQ, 4444 or 4444 XQ. Posters, trailers and closed captions are not made.
- **Media manifest package** writes a folder with a manifest of Media Manifest Core (MMC).
- Both hold the film as a MOV (stereo, and 5.1 where the master has more), the subtitles as iTT, and the size and MD5 of every file. Provider and Film number are what the store gave you.

DCPs and masters were checked with open validators and readers, not in a cinema and not in every application that takes masters. Packages for stores have not been tried with a store.

## HDR and tags

Choose Rec.2100 PQ or HLG as Output and 10 bits. Peak luminance, mastering display and MaxCLL / MaxFALL are settings of the job; 0 means measured while rendering. The tags for primaries, transfer and matrix follow the output and can be set by hand, full or video range too. Dynamic HDR metadata writes that of the recordings that are seen (SMPTE ST 2094-40, HDR Vivid), or a file of it, into a movie of H.265; where several pictures are seen it is that of the one which takes most of the frame. Dolby Vision metadata is not written. Versions for SDR and HDR from one timeline: [Colour](color.md#sdr-and-hdr-from-one-timeline); Target, under Colour, says which one is rendered.

## Metadata

Title, other metadata as pairs, a cover picture and a timecode track are settings of the job. A package leaves out places, serial numbers, owners and paths of your Mac unless you ask for them (below).

## Checking a file

Verify the file, in the menu of a finished job, decodes the file again and compares it with the job: pictures, frames, size, rate, codec, tags, timecode, sound sample by sample, loudness, checksums. It says what it looked at and what it did not. The same on the command line:

```sh
pounce call qc '{"op":"verify","path":"film.mov"}' -p film.pounce
pounce call qc '{"op":"scan"}' -p film.pounce
```

`scan` looks through a timeline or a file for black, flash and frozen pictures, gaps, missing media, very short clips, clipping, silence, phase, illegal levels and captions.

`flash` looks for flashes and regular patterns that may harm viewers with photosensitive epilepsy, as Recommendation ITU-R BT.1702-3 describes them, and says how much darker a passage has to be; for a timeline it tries the call that does it. The list of what was found can be written as a file. Nothing found is no proof that a picture harms nobody.

```sh
pounce call qc '{"op":"flash","path":"film.mov"}'
pounce call report '{"op":"write","list":"flashes","path":"flashes.pdf"}' -p film.pounce
```

Compressed codecs round pictures; a check says that the file is what the encoder was given, not that nothing was lost. Watch a film before it is sent.

## Versions in other shapes

Make a vertical version and Make a square version make a timeline that follows the first one, with the subject in the frame; Update versions brings later changes over and keeps what you changed by hand.

## Other programs

Save timeline as and Import timeline (menu File): OpenTimelineIO (also bundles), FCPXML, Final Cut Pro 7 XML, CMX 3600 EDL, AAF; markers, shot lists and ALE; subtitles. Most effects and grades have no place in these files; what could not be taken over is listed.

### AAF

An AAF brings and takes tracks, the places of the media with reel and timecode, levels, pans, dissolves, wipes, fades, speeds, freezes, reverse, markers, and sound of several channels, also where a clip has others of them, another order, or leaves some out. Sound that the file holds itself is written as WAV into a folder beside it when it is opened in the window, or into the folder `extract` by command.

Titles, generators, effects and grades are left out, speed curves become their mean, and a transition that reaches beyond its recording is made shorter or left out. Other programs see a dissolve or a plain wipe for transitions of other kinds, and the text of markers; Pounce reads its own back as they were. Effects of other programs are named. AIFF inside an AAF is not taken out, and files over 1 GB are not read. An AAF names media by their paths on this Mac; `"paths":"names"` leaves the folders out. No other editing program has opened a file of ours yet: check it before you rely on it.

### Sound for an audio workstation

Turn over sound (menu File, Save, or menu of the timeline, Check and deliver) writes an AAF of the sound with two seconds of handles, the notes of the session as text, and a movie to work against as a job of the render queue. Tracks keep their names, every clip stands at its place with its level and its fades.

```sh
pounce call interchange '{"op":"export","format":"daw","path":"Reel 1.aaf","handles":"2s","reference":"queue","notes":"..."}' -p film.pounce
```

| | |
|---|---|
| `embed` | the sound inside the AAF (as it is when nothing is said), or with `false` as Broadcast Wave files in a folder beside it |
| `handles` | sound before and behind every clip, as far as there is any |
| `reference` | `queue`: a movie with timecode as a job of the render queue; `movie`: the same at once; `sound`: the mix as WAV |
| `depth` | 24 bits, or with `32f` and `embed` `false` 32 bit float |
| `from`, `to` | a part of the timeline |

Sound at another speed, of compound clips and with other channels than its recording is written as it is played, in stereo, with handles. Faders that move, pans and effects of tracks, buses and the main output, and effects of clips are not in it; what is left out is listed. Fades are straight. No workstation has opened a turnover yet.

### Conform

`conform` matches the events of a timeline with recordings by reel, timecode, name, rate and size. In the window it is in the menu of a timeline, Conform, and in the menu Timeline; what is found is listed in the Inspector of the timeline.

- **Conform conflicts** lists events that several recordings fit. Each row has what fits; a lit one is seen. Take the chosen recordings puts them there in one step.
- **Lock conform** keeps the recording of the selected clips.
- **Reconform from folder** and **Reconform from bin** take the recordings anew, from a folder of the disk or from the bin that is open; by timecode the same moments are shown.
- **Compare with movie** holds the cut against a movie of it, frame by frame, and lists other pictures, shots that were moved by up to two seconds, and gaps. It does not read burned-in timecode.

The report of a conform (of all events, or without `which` of those that are offline), and EDLs of what is missing or against a finished master, are commands:

```sh
pounce call conform '{"op":"report","which":"all","path":"conform.pdf"}' -p film.pounce
pounce call conform '{"op":"edl","kind":"preconformed","path":"master.edl"}' -p film.pounce
```

### Visual effects

`vfx` names shots, makes plates with handles and a slate as timelines (the answer has the render call that writes them), and places versions that come back on the right shots, frame for frame; every version stays as a take. The count sheet is a list of `report`.

```sh
pounce call vfx '{"op":"name"}' -p film.pounce
pounce call vfx '{"op":"pull","handles":8,"folder":"plates"}' -p film.pounce
pounce call vfx '{"op":"return","paths":["from-vendor"]}' -p film.pounce
```

Shot folder for VFX (menu File, Save, or menu of the timeline, Check and deliver) asks for the name of a folder and writes there what a compositor elsewhere needs: every named shot as OpenEXR frames from 1001 in ACES2065-1, OpenColorIO's ACES configuration beside them (`config.ocio`), the shot in words (`<shot>.json`) and a `renders` folder for each shot. The project keeps the folder: while it is open, the newest complete version written into `renders` becomes the take of its shot, frame for frame, also one that was written while the project was closed. The same as `interchange op=export format=vfx`.

## Archive, packages, backups

- **Archive project** (menu File): a folder with the project and its media that opens as it is. With handles only the used parts of movies are kept.
- A **package** (`.pouncepkg`) is the same as one file, with or without media or with proxies, for passing on. It leaves out what says something about you and your Mac.
- Both hold checksums; `verify` says what is damaged and `restore` brings everything back that is intact.

```sh
pounce call project_package '{"op":"archive","path":"archive","media":"originals","handles":"1s"}' -p film.pounce
pounce call project_package '{"op":"verify","path":"archive"}'
pounce call project_package '{"op":"write","path":"film.pouncepkg","media":"none"}' -p film.pounce
```

- **Backups** are kept by themselves: restore points, the states that saves replaced, and copies of single timelines ([the first page](index.md) says how many). They lie on the same disk as the project: copy what matters to another one.

Next: [Connections](connections.md).
