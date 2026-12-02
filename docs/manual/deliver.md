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
| Web | YouTube 4K and 1080p, Bilibili 4K and 1080p, Vimeo 4K, X 1080p, Weibo 1080p, H.265 10 bit high quality, H.264 4K and 1080p |
| Social | Vertical 1080 × 1920 and 2160 × 3840, portrait 4:5, square, YouTube Shorts, TikTok, Douyin, Instagram Reels and feed, Xiaohongshu 3:4, WeChat Channels |
| HDR | HDR10 4K (PQ), HLG 4K, YouTube 4K HDR, Bilibili 4K HDR |
| Master | ProRes 422 HQ, 4444, 4444 XQ, 422, 422 LT, H.265 4:2:2 10 bit, with alpha as ProRes 4444 or H.265, every clip as ProRes 422 HQ as it was shot |
| Review | 720p with timecode, dailies 1080p with names and timecode, ProRes Proxy |
| Audio | WAV 24 bit and 32 bit float, AIFF, M4A (AAC), Apple Lossless, FLAC, stems |
| Images | PNG, TIFF, DPX and EXR sequences, with alpha as PNG or EXR, GIF, animated WebP, animated PNG |

A preset is a start: every setting can be changed. Save as render preset keeps your own for all projects; they can be exported, imported, renamed and brought back after they were removed. Names of services are used to say what the preset is for; check the service's own rules.

## What can be written

| | |
|---|---|
| Movie | MP4 or MOV; H.264, H.265 8 bit and 10 bit 4:2:0, H.265 10 bit 4:2:2; ProRes Proxy, LT, 422, HQ, 4444, 4444 XQ (MOV) |
| Alpha | ProRes 4444, H.265 8 bit in MOV, PNG, TIFF, EXR, animations |
| Pictures | PNG 8 and 16 bit, JPEG, HEIC, TIFF 8 and 16 bit, EXR (half or 32 bit float; none, RLE, ZIPS, ZIP, PIZ, DWAA, DWAB), DPX 10, 12 and 16 bit, Cineon 10 bit (in the colour space Cineon Film Log) |
| Animation | GIF, animated PNG, animated WebP, HEICS |
| Sound in a movie | AAC, Apple Lossless, PCM 16, 24 and 32 bit float; mono, stereo; several streams (tracks, buses, roles, languages) |
| Sound alone | WAV, AIFF, M4A, FLAC, MP3 (44.1, 48, 32, 22.05, 24, 16 kHz; constant bit rate); 5.1 and 7.1 as WAV, with the main output |
| Sizes | 16 to 16,384 pixels a side, even numbers; the encoder of the Mac may take less |
| Rates | 5 to 120 frames a second, the usual fractions included |

Not written: AV1, VP9, WebM, MKV, DNxHD, MXF, DCP and IMF. Frames are never sent to a service; there is no upload.

**Rate.** Set a bit rate, or 0 and a quality. Rate control is variable or constant. Known: H.264 with a constant rate does not reach the rate in very flat pictures, because MP4 allows no filling, and at a very low rate may go over it; the job says so. Two passes need an average bit rate and no alpha; where the encoder of a Mac refuses them, the job says why. Several encoders at once and two passes are off unless you ask for them; several encoders were tried on a Mac with one only.

**Copy what is untouched.** With this setting (Advanced) pictures that nothing has changed are copied from recordings of the same codec, size, rate and colours as they are, and only the rest is encoded: single pictures of ProRes and all-intra files, whole groups of pictures of H.264 and H.265. It works with MOV and MP4 of H.264, H.265 and ProRes whose groups of pictures stand alone; sound is always encoded. The job says how many were copied and why others were not.

**Patch the file that is there.** A range of the timeline replaces the same pictures inside a finished ProRes or all-intra movie; every other picture and the sound stay as they are. Fragmented, interlaced and long-GOP files and varying rates are refused with the reason. Its timecode says which pictures go, or you do:

```sh
pounce call render '{"op":"patch","path":"master.mov","from":"00:01:10:00","to":"00:01:12:00","overwrite":true}' -p film.pounce
```

**Files.** One file, or one for every clip, with handles, in the size and rate of its source if you like. Burn in subtitles, timecode, texts at six places and a watermark. Subtitles can be tracks in the file or files beside it (SRT, VTT, TTML, ASS). Chapters come from the markers. Burn in annotations draws what was drawn on markers; Only roles renders the clips of some [roles](editing.md#tracks-in-order); Matte of a node writes the key of a node instead of the picture.

## HDR and tags

Choose Rec.2100 PQ or HLG as Output and 10 bits. Peak luminance, mastering display and MaxCLL / MaxFALL are settings of the job; 0 means measured while rendering. The tags for primaries, transfer and matrix follow the output and can be set by hand, full or video range too. Dolby Vision and HDR10+ metadata are not written.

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

Save timeline as and Import timeline: OpenTimelineIO (also bundles), FCPXML, Final Cut Pro 7 XML, CMX 3600 EDL; markers, shot lists and ALE; subtitles. Most effects and grades have no place in these files; what could not be taken over is listed. AAF is not read or written.

These are commands without a place in the window of their own.

**Conform.** `conform` matches the events of a timeline with recordings by reel, timecode, name, rate and size. Events that several recordings fit are listed and decided by what you prefer; a lock keeps a clip's recording; events can take their recordings anew from a bin or a folder; and the cut can be compared, frame by frame, with a movie of it.

**Visual effects.** `vfx` names shots, makes plates with handles and a slate as timelines (the answer has the render call that writes them), and places versions that come back on the right shots, frame for frame; every version stays as a take. The count sheet is a list of `report`.

```sh
pounce call vfx '{"op":"name"}' -p film.pounce
pounce call vfx '{"op":"pull","handles":8,"folder":"plates"}' -p film.pounce
pounce call vfx '{"op":"return","paths":["from-vendor"]}' -p film.pounce
```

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

Next: [Agents](agents.md).
