# Formats and cameras

[中文](zh-CN/formats.md) · [Contents](index.md)

Nothing in Pounce is tied to one size or rate. The tables say what is read and written and tested; the detailed list is [FORMATS.md](../FORMATS.md).

Names of cameras and formats are trademarks of their owners and say only what is compatible. Pounce is not affiliated with their makers.

## The state of the cameras

Five sources come first. For four of them **no original recordings have been examined yet**: Nikon Zf, Sony A7R V, DJI Osmo Pocket 4 and DJI Mini 4 Pro. What Pounce knows about their files comes from published documents, from open implementations, and from recordings of related models (among them Sony ILCE-7M3, DJI Neo 2, Mavic 3 Pro). It is tested with generated files that have the same codec, size, rate and metadata. Apple ProRes is tested with files that Apple's software has written; recordings of iPhones have not been examined one by one.

So check the first clip of your camera: Input colour space in the Inspector says what was recognised, by what evidence, and how sure. If it is wrong, set it there, and a camera rule makes it right for all clips.

| Camera | Modes | Recognised |
|---|---|---|
| Nikon Zf | 4K to 60, FHD to 120; H.265 10 and 8 bit, H.264 | N-Log (concluded, certainty 0.6), HLG, SDR |
| Sony A7R V | 8K to 25, 4K to 60, FHD to 120; H.265 and H.264, 4:2:0 and 4:2:2, all-intra | S-Log3, S-Log2, HLG, S-Cinetone |
| DJI Osmo Pocket 4 | 4K to 60, 120 and 240 as slow motion, FHD, vertical; H.265 10 bit | D-Log, HDR, normal |
| DJI Mini 4 Pro | 4K to 60 and 100, FHD to 200, vertical 2.7K; H.265, H.264 | D-Log M (approximation), HLG, normal |
| iPhone and other ProRes cameras | 1080p to 4K 120; ProRes and H.265 | Apple Log, Apple Log 2, HLG, Dolby Vision 8.4 (its base layer), variable rates |

DJI's low-resolution copies (LRF) and the copies of other cameras beside the files are found and used as proxies when they hold the same frames. Recordings in pieces (GoPro chapters, DJI pieces of 4 GB, AVCHD, P2) are one item. Where a maker has a name for a kind of recording (XAVC S, XAVC Intra, XDCAM HD422, XF-AVC, AVC-Intra and others), the Inspector shows it.

Recordings that the camera made upright, upside down or mirrored are shown as they were meant, at the size they have then. Rotation of an item turns it further ([Media](media.md)).

## Reading

| | |
|---|---|
| H.264 | 8 bit 4:2:0, 10 bit 4:2:0 and 4:2:2; interlaced too, AVC-Intra 50, 100 and 200, XAVC Intra and Long, XF-AVC among them. Interlaced 10 bit and 4:2:2 are decoded by Pounce on the processor: create proxies if they do not play smoothly |
| H.265 | 8 and 10 bit 4:2:0, 10 bit 4:2:2 and 4:4:4, alpha; 12 bit in software |
| ProRes | all kinds, with alpha |
| ProRes RAW, RAW HQ | developed by Pounce, with exposure, temperature, tint, highlights; measured with generated files, not yet with recordings. Where a RAW processor of macOS for it is installed (a media extension of the camera's maker), **RAW developed by** in the Inspector chooses it instead; not tried with an installed one |
| AV1, VP9 | 8, 10 and 12 bit, 4:0:0 to 4:4:4; by the chip where it decodes them, otherwise on the processor |
| CinemaDNG | sequences with a rate or a timecode, 8 to 16 bits, uncompressed or lossless, with reel; developed by Pounce with the settings of ProRes RAW; other sensors and lossy ones by macOS; measured with generated files, not yet with recordings |
| MPEG-4 Simple Profile, Motion JPEG | 8 bit |
| MPEG-2 | 4:2:0 and 4:2:2: XDCAM and XDCAM HD422, HDV, program and transport streams |
| DV | DV, DVCPRO, DVCPRO 50; DVCPRO HD where macOS has a decoder |
| Uncompressed | MOV: v210, 2vuy, yuvs. AVI: v210, UYVY, YUY2, I420, YV12, RGB (1 to 32 bit) |
| DNxHD, DNxHR | 4:2:2, 4:4:4 and RGB, 8 to 12 bit, by Pounce, with alpha (alpha inside the rows was tried with generated files only) |
| Lossless | FFV1 (MKV, MOV, AVI; 8 to 16 bit), QuickTime Animation (1 to 32 bit, grey, with transparency) and DNxUncompressed in MXF (Y'CbCr of 8 to 16 bit; RGB of 8 to 16 bit, half floats and floats; with alpha; tried with generated files only; a packing that is not read is named when the file is opened) by Pounce; TGA; every sample as it is. |
| Photo-JPEG | by macOS |
| CineForm | 4:2:2 at 10 bit, interlaced too, RGB and RGBA at 12 bit, in MOV and AVI, by Pounce; at half size when playback is at `1/2`; tried with generated files and GoPro's sample clips, not with recordings of a camera |
| JPEG 2000, HTJ2K | in MXF (DCP and IMF picture files among them) and as files of codestreams (`.j2c`, `.j2k`, `.jph`, `.jhc`, `.jp2`): RGB, YCbCr 4:4:4, 4:2:2 and 4:2:0, X'Y'Z' of digital cinema (its colour space is DCDM X'Y'Z', SMPTE ST 428-1, converted like any other input), 8 to 16 bit, lossless and lossy, by Pounce; at half size when playback is at `1/2` |
| Photographs | JPEG, PNG, TIFF, HEIC, EXR, DPX (8 to 16 bit), Cineon, camera RAW (NEF, ARW, DNG and what else macOS develops), PSD and PSB, SVG, PDF |
| Sequences | numbered pictures as stills or as one clip; up to ten missing numbers are named |
| Animations | GIF, APNG, WebP; Lottie (`.json`, `.lottie`) with transparency, its texts and colours can be changed in the Inspector; what is not drawn is in [Editing in depth](editing.md#lottie-animations) |
| Sound | AAC, USAC (xHE-AAC), PCM 16 to 32 bit float, µ-law, A-law, ALAC, MP3, FLAC, Opus, Vorbis, AC-3, E-AC-3; in movies, Ogg, CAF and as files of their own; 8 to 192 kHz, mono to 7.1 |
| Containers | MOV, MP4, M4V, MXF (OP1a, OP-Atom), MKV, WebM, Ogg, MTS, M2TS, AVI, WAV, BWF, RF64, AIFF, CAF |
| Interlaced | 50i and 59.94i, with a choice of deinterlacing; pulldown is found |
| Things in space (compositions) | FBX 7.0 and later, OBJ with MTL, PLY, glTF and GLB, USD (usda, usdc, usdz), Alembic (Ogawa); see [Compositions](compositions.md) |

AV1 and VP9 cost the processor much where the chip does not decode them: 4K60 of VP9 does not play in real time then; make proxies. `pounce call app_info '{"topic":"media_extensions"}'` says for every codec what decodes it on your Mac.

## Writing

See [Deliver](deliver.md), What can be written.

## Sizes and rates

- Timelines from 16 to 16,384 pixels a side, HD to 8K, vertical, square, anamorphic (pixel aspect of clips and timelines).
- Timelines to 120 frames a second; sources to 240 are tested. 23.976, 29.97 and the other fractions are exact. Variable rates are followed by time, never by counting.
- One timeline may have sources of every rate; each clip chooses Nearest frame, Frame blend or Optical flow.

What plays in real time depends on the Mac. On a Mac with M4 Pro 4K60 with grades plays smoothly; 8K60 does not, and jumping in long-GOP 8K takes a quarter to half a second. Use proxies (Create proxies) or a lower playback resolution (the chip `1/1` in the top bar).

## Not supported

| What | Why |
|---|---|
| Blackmagic RAW | Needs the maker's decoder. Neither Pounce nor macOS has one |
| Nikon N-RAW (NEV) and R3D NE | The same. Use H.265, ProRes or N-Log recordings of the camera |
| RED R3D | The same |
| ARRIRAW, Canon Cinema RAW Light, X-OCN, VariCam RAW, Phantom Cine | Needs the maker's decoder, which Pounce does not have. Use ProRes or the log recordings of the camera |
| DNxHR 4:2:0, Motion JPEG B, RLE in AVI | Not done; named when they are opened |
| CineForm RAW and 3D | Not done |
| DVCPRO HD | No decoder in Pounce; Apple's Pro Video Formats or a media extension may add one |
| MPEG-4 with B-frames, quarter-pel motion or MPEG quantisation (DivX, Xvid) | No decoder; refused when it is opened, with the reason |
| VP8 | Not done |
| DTS sound | No decoder; make WAV or FLAC of it |
| Affinity documents | Export them there as PSD (with their layers), PDF, SVG or TIFF |
| Projects of Premiere Pro, DaVinci Resolve, Final Cut Pro, Media Composer and other editors | Import timeline says what to export there (FCPXML, AAF, OpenTimelineIO, XML or EDL). See [Deliver](deliver.md), Other programs |
| Encrypted drafts of JianYing and CapCut | Export the captions there as SRT, and the movie |
| Deep OpenEXR as a clip | Not done; [compositions](compositions.md) read it |
| QuickTime Animation of 2, 4 or 8 bit in the standard Macintosh colours, which the file names without carrying them | Not done; named when it is opened |
| HLS (.m3u8) as a source, CinemaDNG in MXF | Not done |
| Encrypted or protected media | Not done |

A media extension of macOS that decodes one of these codecs may work, when it is installed and switched on; that has not been tried with the RAW formats. Which media extension reads, decodes and develops a file is shown in the Inspector under File (**Read by**, **Decoded by**, **RAW processor**).

Make a copy in ProRes with the maker's own program when Pounce cannot read a recording.

Next: [Troubleshooting and known limits](troubleshooting.md).
