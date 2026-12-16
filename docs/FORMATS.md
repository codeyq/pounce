# Supported formats: the contract

Nothing in the engine is tied to 4K60: sizes are arbitrary (16 to 16384 per side, even), rates are rationals, time is exact. This matrix is what must be **tested and fast**, not a limit. Priority cameras first (Nikon Zf, Sony A7R V, DJI Pocket 4, DJI Mini 4 Pro, Apple ProRes).

## Timeline and delivery

| Family | Sizes |
|---|---|
| HD | 1280×720, 1920×1080 |
| 2K/2.7K | 2048×1080, 2048×1152, 2560×1440, 2688×1512, 2720×1530 |
| 4K | 3840×2160, 4096×2160 (DCI), 3840×1600 and 4096×1716 (2.39:1), 3840×2880 (4:3 open gate) |
| 5K to 8K | 5120×2880, 5120×2700, 5312×2988, 5760×3240, 6144×3456, 7680×4320, 8192×4320 |
| Vertical and social | 1080×1920, 2160×3840, 1512×2688, 1080×1350 (4:5), 1080×1080 and 2160×2160 (1:1), 1920×1920 |
| Anamorphic | 1.33×, 1.5×, 1.6×, 1.8×, 2× desqueeze (pixel aspect per clip) |

| Rates | Notes |
|---|---|
| 23.976, 24, 25, 29.97 (DF/NDF), 30 | cinema, PAL, NTSC |
| 47.952, 48, 50, 59.94 (DF/NDF), 60 | high frame rate |
| 100, 119.88, 120, 200, 239.76, 240 | slow motion sources; timelines up to 120 |
| Variable frame rate | phones, screen recordings, DJI; presented by time, never by count |
| 50i, 59.94i | interlaced HD: field-aware decode; motion-adaptive, linear, blended or no deinterlacing, field rate on timelines of it; field order by the file or set; 3:2 and 2:3:3:2 pulldown found and taken out |
| 12, 15, 18 | legacy and stop motion |

| Movie | Pictures | Sound | Besides |
|---|---|---|---|
| MOV | H.264; H.265 8 bit and 10 bit 4:2:0, 10 bit 4:2:2; ProRes Proxy, LT, 422, HQ, 4444, 4444 XQ | AAC, Apple Lossless, PCM 16, 24, 32 bit float | alpha with ProRes 4444 and H.265 8 bit; subtitles, closed captions (CEA-608, CEA-708), chapters, timecode |
| MP4 | H.264, H.265, AV1 and VP9 8 and 10 bit 4:2:0 | AAC, Apple Lossless, Opus | subtitles, closed captions with H.264 and H.265, chapters |
| MKV | H.264, H.265, AV1, VP9 | AAC, Apple Lossless, Opus, PCM | subtitles, chapters, metadata |
| WebM | AV1, VP9 | Opus | subtitles beside it |
| HLS | H.264, H.265 4:2:0, AV1 | AAC | fragmented MP4 in segments of about six seconds, media playlist and multivariant playlist; closed captions with H.264 and H.265, subtitles beside it |
| MXF | VC-3 LB, SQ, HQ, HQX (4:2:2, 8 and 10 bit, constant bit rate; at 1920×1080 the HD ids of the same tables), VC-3 444 (Y'CbCr 4:4:4, 10 bit, BT.709 or BT.2020) | PCM 16, 24 bit | OP1a, or OP-Atom with a file for every stream of sound; timecode; AS-11 core metadata from the job's metadata |
| MXF | JPEG 2000 and HTJ2K, 8, 10, 12 or 16 bit 4:2:2 (frame-wrapped, ST 422); lossless without a bit rate, within it with one | PCM 16, 24 bit | OP1a or OP-Atom; timecode |
| DCP (folder) | X'Y'Z' JPEG 2000 of the 2K and 4K cinema profiles in MXF (SMPTE ST 429-4; Interop with the labels of MXF Interop), 2K and 4K flat, scope and full | 5.1 or 7.1 PCM 24 bit, 48 kHz, with the labels of channels of ST 429-2 (a stereo mix in L and R of 5.1) | SMPTE (ST 429-2 and its parts, composition metadata of ST 429-16) or Interop; reels; subtitles of ST 428-7 in MXF with their look and font (Interop: DCSubtitle beside its font); supplemental packages that use the pictures of another; unencrypted |
| IMF master (folder) | JPEG 2000 as RGB 4:4:4 of 12 bits, lossless or within a bit rate (SMPTE ST 2067-21); ProRes 422 LT, 422, 422 HQ, 4444, 4444 XQ (RDD 45) | PCM 24 bit, 48 or 96 kHz, stereo, 5.1 or 7.1 with the labels of channels of ST 2067-8 | BT.709, BT.2020, BT.2100 PQ and HLG, P3 D65 PQ; IMSC 1.1 subtitles; output profile list; supplemental packages; not encrypted |
| Film package (folder `.itmsp`) | the ProRes frames of an IMF master (422 HQ, 4444, 4444 XQ; BT.709) as a MOV | PCM 24 bit: stereo, and 5.1 where the master has it | metadata.xml (film5.3) with size and MD5 of every file; subtitles as iTT |
| Media manifest package (folder `.mmc`) | the ProRes frames of an IMF master as a MOV | the same | a manifest of Media Manifest Core (MMC-1, schema 1.5) |

JPEG 2000 is encoded by Pounce on the processor; pictures are also written as `.j2c`, in either coding (8, 10, 12 or 16 bit, lossless). The encoder has the profiles of 2K and 4K digital cinema, IMF and broadcast (with HTJ2K where they allow it); DCPs are written with the cinema profiles, IMF masters with those of IMF.

VC-3 is encoded on the processor, after SMPTE ST 2019-1; the files carry SMPTE labels and no maker's name. AV1 (SVT-AV1) and VP9 (libvpx) are encoded on the processor, up to 8192 × 4352, with quality or an average or constant bit rate, in one pass. Opus is written at 48 kHz, mono and stereo, by macOS, whose encoder takes away what lies below about 60 Hz. The tags of colour, mastering display and light level are in the stream and in the container.

Live out: SRT (listener, AES-128 with a passphrase) carrying an MPEG transport stream of H.264 and AAC at the rate of the timeline, up to 1920 × 1080; a page for browsers on HTTPS with VP9 and 16-bit PCM. In: cameras and capture sticks (UVC) through the system at their sizes and at 23.976 to 60 frames a second. NDI, SDI cards and decks are not there.

Mixed rates on one timeline are normal: every source maps by time, with nearest, frame-blend or optical-flow conversion per clip.

Fades and dissolves have the value of their curve at the middle of each frame: the first and the last frame of a fade are never nothing (the last one of a linear fade to black over 24 frames has 2 % of the picture), and only a dissolve of an odd number of frames has one that is half of each clip.

### Time code

A moment has one time code: what the timeline shows there, what the time code track of a movie says and what a file of captions says are the same.

| | Begins with | Goes on |
|---|---|---|
| Movie | what the timeline shows at its first frame; at another rate the same hours, minutes and seconds, and the place inside the second in proportion | in its own frames; drop frame where the timeline and the movie have it |
| SCC | the time code of the movie that it goes with, also of a part; without one what the timeline shows | in frames of 29.97: drop frame where the movie has it or counts whole frames a second (24, 25, 30, 50, 60), else without. `drop_frame` of the export says it otherwise |
| EBU STL | the same (the start of programme of its header) | in 25 frames a second, or in 30 as the timeline counts them |
| SRT, WebVTT, ASS, TTML, IMSC, EBU-TT, EBU-TT-D, iTT | 0 | |

A file that is read is laid where the timeline shows its time codes: from the start of programme of an EBU STL or EBU-TT on; where a file says none, and all of its captions lie behind the time code that the timeline begins with, from there on. Two cameras whose time codes show the same time recorded at the same time, whether one of them leaves out numbers (drop frame) or not.

After SMPTE ST 12-1 (drop frame), 47 CFR 15.119 (line 21), EBU Tech 3264 (STL) and Tech 3350 (EBU-TT).

## Sources

| Codec | Depth / chroma | Structure |
|---|---|---|
| H.264 | 8-bit 4:2:0; 10-bit 4:2:0 / 4:2:2 | long GOP, open GOP, all-intra; interlaced (fields or frames of both): 8-bit 4:2:0 by the system, 10-bit and 4:2:2 (AVC-Intra 50/100/200, XAVC Intra and Long, AVC-LongG, XF-AVC) by Pounce on the processor (Rec. ITU-T H.264); damaged pictures and those that need them are marked; how fast was not measured |
| HEVC | 8/10-bit 4:2:0, 10-bit 4:2:2, 4:4:4 10-bit, alpha; 12-bit 4:2:0, 4:2:2 and 4:4:4 decoded in software, the others by the hardware | long GOP, all-intra, Dolby Vision 8.4 base layer |
| ProRes | Proxy, LT, 422, HQ, 4444, 4444 XQ (alpha) | intra |
| ProRes RAW, RAW HQ | the mosaic of the sensor, developed by the renderer into a log space or linear light (`raw_space`), on its own primaries or others (`raw_gamut`), with `raw_exposure`, `raw_iso`, `raw_temperature`, `raw_tint`, `raw_highlights`, `raw_demosaic`; measured with mosaics of known light, not yet with recordings. `raw_processor` `system`: the RAW processor of macOS for it (a media extension of the camera's maker) develops it instead; not tried with an installed one | intra |
| AV1, VP9 | 8/10-bit 4:2:0, by the chip of the Mac where it takes them; everything else (12-bit, 4:0:0, 4:2:2, 4:4:4, sizes that the chip refuses, a Mac without it) on the processor: dav1d 1.5.4 and filmcraft-vp9 0.9, every sample of the conformance streams (`pn-media`, `soft/tests.rs`); depth and chroma stay as they are | any; damage is marked from the refused picture to the next key frame |
| MPEG-4 Simple Profile, MJPEG | 8-bit | any; MJPEG of whole pictures and of two fields in a sample, also without its tables (Motion JPEG B is not read) |
| MPEG-2 (XDCAM, HDV, program and transport streams) | 8-bit 4:2:0 and 4:2:2, by the system | any, interlaced; some broadcasts in field pictures are not shown exactly (below) |
| DV, DVCPRO, DVCPRO 50; DVCPRO HD | 8-bit 4:1:1, 4:2:0, 4:2:2, by the system; DVCPRO HD only where a decoder is installed (Apple's Pro Video Formats), else told: size, rate and fields are known | intra |
| Uncompressed | MOV v210, 2vuy, yuvs; AVI v210, UYVY, YUY2, I420, YV12, grey (Y800), RGB of 1, 2, 4 and 8 bits with a palette, 16 (5 5 5, or as masks say), 24 and 32, RGBA (its alpha is not used): the codes as they are; RLE in AVI is named and refused | |
| FFV1 | versions 0, 1 and 3, 8 to 16 bit, Y'CbCr 4:2:0, 4:2:2, 4:4:4, 4:1:1, 4:1:0 and grey, RGB; range coder with the default or its own table, Golomb Rice; slices and their parity; in MKV, MOV and AVI; by Pounce on the processor (RFC 9043), every sample as it is; the transparency plane is not shown; of 4:1:1 and 4:1:0 each colour sample is shown over the places that it covers | any |
| DNxUncompressed | in MXF, by Pounce (SMPTE RDD 50:2019), the codes as they are: Y'CbCr 4:2:2 and 4:4:4 of 8, 10, 12 and 16 bits (y208, y210, y212, y216, y408, y410, y412, y416, and the 16-bit words y2p6, y4p6, y2p4, y4p4); RGB of 8, 10, 12 and 16 bits (rg08, rg10, rg12, rg16, rgp6, rgp4), of S2.14 (rgS1), of half floats and of floats (' rgh', ' rgf'); alpha of 8 and 16 bits as a component of its own (' a08', ' a16'). Refused when the file is opened, with the packing named: Y'CbCr of half floats, floats and S2.14, colours in planes of their own, alpha of runs (rl08, rl16). Read from generated files only | intra |
| Photo-JPEG, TGA | by macOS; TGA of 24 and 32 bits (uncompressed and RLE) every sample as it is | intra |
| QuickTime Animation | 1, 2, 4 and 8 bits in the colours of the sample description, the grey tables of the system, the eight colours of basic QuickDraw; grey of 1, 2, 4 and 8 bits; 16 (5 bits made 8 by the nearest value), 24 and 32 bits with transparency (not multiplied, unless the movie's graphics mode says so); by Pounce on the processor, every sample as it is (Apple's and ffmpeg's files). The standard colour tables of 2, 4 and 8 bits, which a file names without carrying them, are refused when it is opened | any; a sample of less than 8 bytes repeats the picture before; damage is marked to the next key frame |
| DNxHD, DNxHR | 8/10/12-bit 4:2:2, 10/12-bit 4:4:4 and RGB, by Pounce (an installed decoder goes first); alpha, always by Pounce: in the rows, with the transform or without loss (SMPTE ST 2019-1:2016, amendment 1:2023; read from generated files only), and as a second picture behind each one (QuickTime); DNxHR 4:2:0 is refused | intra, interlaced HD |
| CineForm | 10-bit 4:2:2 (interlaced too), 12-bit RGB 4:4:4 and RGBA 4:4:4:4, in MOV and AVI, by Pounce, at full size or at half size (playback at `1/2`); groups of two pictures; tried with generated files and GoPro's sample clips, not with recordings of a camera; RAW (Bayer) and 3D are not read | intra, groups of two |
| JPEG 2000, HTJ2K | by Pounce (`pn-j2k`, `pn-htj2k`, written from ITU-T T.800 and T.814): every progression, precincts, tiles, layers, styles of code-blocks, ROI, both wavelets and component transforms; RGB, YCbCr 4:4:4/4:2:2/4:2:0, X'Y'Z' of cinema (the colour space `dcdm`, SMPTE ST 428-1), 8 to 16 bit, signed or not; in MXF (ST 422, frame-wrapped) and as `.j2c`, `.j2k`, `.jph`, `.jhc`, `.jp2`; at half size where playback asks. The conformance streams of T.803 (profiles 0 and 1) agree with OpenJPEG within one code value, exactly where reversible | intra |
| Stills and sequences | JPEG, PNG 8/16, TIFF 8/16/float, HEIC, EXR, DPX 8/10/12/16 (filled and packed, both byte orders, lines in all eight ways; film log, log, linear and video as the header says), Cineon 10, camera JPEG; runs with holes | any size up to 16384; numbered pictures are stills, one clip when asked for (`as_sequence`, a pattern, the choice of the import panel); EXR and DPX of one size are one clip by themselves |
| Animated pictures | GIF, PNG (APNG), WebP as clips: every picture at its own time, one pass; their number of plays is in the metadata | as stills; jumping in long ones is not measured |
| CinemaDNG sequences | a mosaic of 8 to 16 bits, uncompressed or of lossless JPEG, strips or tiles, developed by the renderer with the settings of ProRes RAW; rate, timecode, reel. Sensors of another mosaic, three samples a place and lossy JPEG are developed by the system as photographs are | a DNG that says a rate or a timecode; gaps are named |
| Blackmagic RAW, ARRIRAW, Cinema RAW Light, X-OCN, VariCam RAW, Phantom Cine | no decoder is in Pounce: what it is and what to use instead is said when it is opened. Each has a place for one: a decoder that implements `pn_media::adapters::Adapter` hands out the mosaic of the sensor, which is developed with the settings of ProRes RAW | tried with a decoder made for the tests |
| Camera RAW | NEF, ARW, DNG and what else the system develops; into a log space or linear light, on its own primaries or others (`raw_gamut`), with controls | stills and time-lapses |
| Lottie | `.json`, `.lottie` (the first animation of the file, pictures inside of it): shapes, strokes, dashes, gradients, trims, rounded corners, repeaters, masks, mattes, compositions in compositions, texts; transparent; every moment is drawn, at the size it is seen; texts and colours can be others for each clip | expressions, effects, layer styles, animated letters, texts on a path, merged paths, zig-zag, offset, twist, turns in space and cameras are not drawn, and the Inspector says so; a file has at most 64 MB |
| Layers, vector graphics | PSD/PSB and TIFF with the layers of such a file flattened or by layer, split onto tracks; SVG, PDF by page | drawn at the size that is wanted; pages of a TIFF without such layers are not split |
| Recorded motion | gyroscopes of Sony (`rtmd`), DJI (`djmd`), GoPro (`gpmd`), CAMM, Insta360, `.gcsv` beside the file: stabilising and rolling shutter (`stabilize mode=gyro`), compared with the picture first | files without readings, and recordings that the camera steadied itself, are refused and say why |
| 360 pictures | equirectangular, whole or half, said by the file (`st3d`/`sv3d`, the older box) or by a person | cube maps and fisheye pairs are not read |
| Both eyes | MV-HEVC: both eyes, baseline, field of view, disparity | written by HEVC exports of a timeline of both eyes |
| Recorded depth | `dish`, `deph` beside the pictures (H.264, HEVC): aperture and focus point of clips, effects that go by depth | the points of focus that the telephone chose are not read |
| Things in space (nodes of compositions) | OBJ with MTL, PLY, glTF 2 and GLB, FBX 7.0 to 7.7 (binary and text), USD (usda, usdc 0.4 to 0.12, usdz), Alembic (Ogawa) | meshes, materials with pictures beside or inside of them, the hierarchy and its first animation, skins (glTF, FBX), places over time (USD, Alembic), points, cameras, lights. Not read and said: shapes that are blended, curves, skeletons of USD, instancers, variants, parts in other files, Draco, meshopt, HDF5. Cameras are written as usda and gltf |
| Audio | AAC, USAC (xHE-AAC), PCM 16/24/32/float, µ-law and A-law, ALAC, MP3, FLAC, Opus, Vorbis (by `pn-vorbis`), AC-3, E-AC-3 (through the system); 8 to 192 kHz; mono to 7.1 in the order of film; what the encoder put in front is taken away, to the sample | in any container or alone (Ogg, bare AC-3 and E-AC-3 too) |
| Containers | MOV, MP4/M4V (incl. fragmented), MXF OP1a and OP-Atom, MKV/WebM, Ogg, MTS/M2TS, AVI, WAV/BWF/RF64/BW64 (with beds and objects: ITU-R BS.2076), AIFF, CAF | |
| Recordings in pieces | GoPro chapters, DJI pieces of 4 GB, AVCHD, P2 with its sound files | one item, exact across the joins |

Known limit: MPEG-4 with the tools of the Advanced Simple Profile (B-frames, quarter-pel motion, MPEG quantisation) is refused when it is opened,
whatever profile its label says; the system has no decoder for it.

Without a tag pictures of 720 lines or 1280 columns and more are BT.709, smaller ones BT.601, JPEG is BT.601 in full range. OpenEXR is read
with scan lines and tiles, none, RLE, ZIPS, ZIP, PIZ, PXR24, B44, B44A, DWAA and DWAB, whole numbers, half and float, several parts and
layers (`part`, `media_get fields=layers`), data windows of any place, luminance and chroma; deep pictures are refused with words. It is written with
none, RLE, ZIPS, ZIP, PIZ, DWAA or DWAB, half or float, as scan lines of one part, with timecode and rate.

Known limit: MPEG-2 in field pictures that uses dual prime prediction (some broadcasts) is not decoded exactly by the system: small squares of the picture
may look a little different. Pounce says so when such a file is imported and in the Inspector. Where it counts, convert the file to ProRes with another
program first.

Known limit: damage in MJPEG and MPEG-2 may show as wrong pictures without a mark. Their decoders say nothing about data that makes no sense, so
nobody can know; the same holds for a few wrong bits in ProRes and for much in VP9. H.264, HEVC and AV1 are marked from the first picture on that
the decoder refuses; what AV1 hides before that (a few wrong bits) is not marked either.

| Picture | |
|---|---|
| Dynamic range | SDR (Rec.709, sRGB, P3), HLG, PQ/HDR10, every log in `pn_color::SPACES` |
| Levels | video, full, per-clip override |
| Geometry | rotation flags 0/90/180/270, mirrored, clean aperture, pixel aspect |
| Length | 1 frame to 24 h; files beyond 4 GB; growing/truncated files |

## Priority camera modes (must be real-time, graded, on the reference Mac)

| Camera | Modes |
|---|---|
| Nikon Zf | 4K 23.976/25/29.97/50/59.94/60, FHD to 120, HEVC 10-bit 4:2:0 and 8-bit, H.264 8-bit; N-Log, HLG, SDR |
| Sony A7R V | 8K 23.976/25 HEVC 10-bit 4:2:0, 4K to 59.94 HEVC/H.264 4:2:0 and 4:2:2 10-bit, S-I all-intra to 600 Mb/s, FHD to 119.88; S-Log3, S-Log2, HLG, S-Cinetone |
| DJI Pocket 4 | 4K to 120/240 slow motion as recorded, FHD, vertical; HEVC 10-bit; D-Log, HDR, normal |
| DJI Mini 4 Pro | 4K 24 to 60, 4K100, FHD to 200, 2.7K vertical; HEVC 10-bit D-Log M / HLG, H.264/HEVC 8-bit |
| iPhone and ProRes cameras | 1080p to 4K120 ProRes and HEVC, Apple Log / Log 2, HLG/Dolby Vision, VFR; spatial video with both eyes, depth and disparity for focus and aperture; Cinematic tracks are named and stay in copies (no delivery has them), ambisonic sound (PCM with its layout, Apple Positional Audio) is chosen by its stream and heard in stereo |

## Where the files are

A playhead that rests keeps the next pictures, the decoders and the first sound ready, so that the second picture of playing is on time.

| Files on | Kept open | Start of playing |
|---|---|---|
| the internal disk | up to 30 s after the last picture; not while the Mac is hot, saves power or Pounce is in the background | on time |
| cards, other disks, servers | about 2 s after the last picture, so that they can be ejected | may be late by opening the file and decoding from its key frame, also after a short rest |

`media_release` (also with `eject`), a volume that is ejected in the Finder and one that is gone close their files at once, also what is kept for the playhead. What is played, rendered or copied (from it or to it) keeps its files: `media_release` says so, also in the interface (Media page, 推出 / Eject), and the Finder says that the disk is in use. A card that is pulled out all the same shows incomplete pictures, and is there again when it is put back in.
