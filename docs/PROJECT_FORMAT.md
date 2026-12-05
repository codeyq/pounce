# The project file

A `.pounce` file is UTF-8 JSON. It is meant to be read: by people, by `git diff`, by other programs. This page names every field; `cargo test -p pn-model --test format` fails when one is missing here.

## Rules

- **Deterministic.** The same project gives the same bytes: fields in a fixed order, pretty-printed, no dates, nothing random (but the names that a project and its openings get: `uuid`, `origins`). A change of one clip is a change of a few lines.
- **Sparse.** A field with its default value is not written. Reading fills defaults in.
- **Time** is an integer count of *flicks*: 1 second = 705 600 000. Exact for 23.976 to 120 frames per second and for every common sample rate. Seconds = value / 705600000; frames = value × rate / 705600000.
- **Rates** are text: `"25"`, `"30000/1001"`.
- **Ids** are whole numbers, unique in the project, below `next_id`, never used again. `0` = none. Comments, replies, snapshots and hand-offs have `uid`s (text), because they travel between projects.
- **Colours** of labels and markers are words (`orange`, `teal`, …); `"#rrggbb"` elsewhere.
- **Versions.** `version` is the main number: a higher one is refused. `minor` is the second number: a higher one opens, what is not known has no effect, is named in the notes of the opened project and is **written back as it was**. Older files open and are brought up to date on the way in (below); saving writes the current form. The second number rises once for a published version, not for every field: everything that came after the first version (1.1) is 1.2 until that is published.
- **Damage** is repaired on opening or the file is refused (below); it can be looked at without opening: `project_check(op=report, path)`.
- **Saving** is atomic (written beside, flushed, renamed); what a save replaces is kept in a hidden folder beside the file (below).

## Where files are

Media are named by absolute path in `path`, and relative to the project file in `rel` (written when saving, not content). LUTs, pictures (of stills, watermarks, deep ones), tables, the configuration of OpenColorIO and proxies inside the project's folder are listed in `places` (absolute → relative). Opening a file looks at the absolute path first, then at the relative one, then at what the rules of this Mac say (`media_location(op=map)`). A path that does not begin with `/` counts from the folder of the project file: packages and archives use only such names.

## Packages and archives

A package (`.pouncepkg`) is a zip archive whose entries are stored uncompressed; an archive is the same as a folder. Both hold the project file, `LUTs/`, `Stills/`, `Media/`, `Proxies/`, `Caches/` (analyses, found by the content of the recording) as asked for, and `manifest.json`: `{"format": "pounce-package", "version": 1, "name", "project", "files": [{"path", "kind", "size", "xxh64", "media", "part"}], "left_out": [{"what", "why"}], "fonts": [{"name", "weights", "clips"}], "sum"}`. `part` = seconds of the original that the file is. `sum` (archives) = xxHash64 of the list itself as it is written, with sixteen zeros in its place; lists from before they had one have none, and `verify` says so. A project that Pounce saves in its archive becomes the archive's: its size and `xxh64` in the list, and `sum`, are written anew; a list that is not as it was written stays so. A project that anything else changed is `project: changed` and not intact, an entry without `xxh64` is damaged, and `restore` lets through nothing that `verify` would not, but the files that `anyway` names. An archive is a backup and keeps everything (`keep_private` is on). Packages and hand-offs leave these out of the project unless `keep_private` is given: the state of the interface, render locations, LUT folders, working folders, absolute paths, the named states of the project (each holds all of this; `left_out` names them), and metadata of recordings whose key contains gps, location, latitude, longitude, altitude, serial, owner, artist, author, copyright, email, user, host, city or country. Names of fonts, files, clips and people in comments are content and stay.

### What other files say about this Mac

| File | Names of media | Asked for |
|---|---|---|
| package, hand-off, template | relative; metadata as above left out | `keep_private` |
| archive | relative; everything else as it is, the result says so in `private` | `keep_private=false` leaves it out |
| report (csv, html, pdf), lists of clips and shots, ALE | file names only | `paths=full` (lists, ALE) |
| review page and comment files | none; names of the people who wrote | |
| EDL | names of clips, reels and files | `paths=full` |
| FCPXML, Final Cut 7 XML, OTIO | paths, so that the other application finds the media; the result says so in `private` when the home folder is among them | `paths=names` leaves them out |
| a project file that is sent as it is | paths, relative ones beside them | send a package instead |

## Project

| Field | |
|---|---|
| `format` | `"pounce"` |
| `version`, `minor` | 1, 7 |
| `uuid` | identity; a copy has another one |
| `name`, `notes` | |
| `next_id` | first id that is not used |
| `origins` | which opening gave the ids: texts, one for each run of them, `"first origin"` (the ids from `first` on were given by `origin`, 16 hexadecimal digits, a random name that an opening of a project takes; after an undo ids go on behind all that it has given), `"first origin there"` (they are those that `origin` gave from `there` on: they came from another file), `"first"` (nobody knows); the last text is the first id of which nothing is said. Two states of a project, and two copies of it, know by it which ids mean the same thing. Not written as long as nothing was made with it; what cannot be read of it is as if it were not there. A version that does not know it keeps it as it is and gives ids after its end |
| `default_rate`, `default_w`, `default_h` | of new timelines |
| `default_sample_rate` | audio rate of new timelines, Hz; left out: 48000 |
| `default_pixels` | pixels of new timelines that are not square: `columns` (stored), `num`, `den` (width of a pixel over its height); `default_w` is the width as it is seen; left out: square |
| `default_scaling` | how new timelines scale pictures of another shape (as `scaling` of a timeline); left out: 0 |
| `default_chosen` | they were chosen (or come from a preset or template): the first footage does not change them |
| `color` | `working`, `output` (colour spaces), `peak_nits`, `paper_white`, `drt` (`pounce`, `filmic`, `aces`, `aces2`, `hue`, `ocio` (a view of `ocio`), `none`; a version that does not know one of them renders with `pounce`), `contrast` (of the rendering against that of its look, 0.5 to 2; not written when it is 1), `gamut_limit` (`p3`, `rec709`: colours of an output that holds more stay in it), `white` (`d60`, `dci`: the white of the picture), `gamut_compress` (the light of cameras is compressed into AP1), `sdr_to_hdr` (`expand`), `hdr_to_sdr` (`bt2408`) (none of these five is written when it is not set), `ocio` (the path of an OpenColorIO configuration), `ocio_display`, `ocio_view`, `ocio_looks` (the view of it that renders the project, and looks in place of its own; none is written when it is not set), `defaults` (a colour pipeline), `viewer_lut`, `feed_lut`, `scopes_lut` (LUTs that only the viewers, the picture on other displays or the scopes see; not written when there is none), `broadcast_safe` (`nominal`, `preferred`: R, G, B and so Y' of every finished picture lie within 0 to 100 % or -5 to 105 % of EBU R 103; not written when it is none; a version that does not know it renders without the limit), `broadcast_show` (the viewers stripe what was brought inside) |
| `camera_rules` | `[{match, pipeline}]`: `match` is a colour space, or parts that all hold, with ` & ` between them: a colour space, `model:`, `make:`, `lens:`, `iso:`, `reel:`, `codec:`, `file:` with a text, or `tag=text` for any tag of the file; the first rule that holds is taken |
| `media` | id → media item |
| `sequences` | id → timeline |
| `comps` | id → composition |
| `bins` | `[bin]` |
| `active_sequence` | the timeline that is open |
| `stills` | `[still]` |
| `groups` | grade groups: `id`, `name`, `pre`, `post`, `fx` (effects of its clips, after their own, with keyframes in the time of the timeline), `white` (photos that were made one set: kelvin and tint that their camera RAW was given then); `version`, `versions` (`[{name, pre, post}]`: the one in use is as it was when another was chosen last, `pre` and `post` of the group are what it is now) |
| `queue`, `draft` | render jobs, each with its own range in `mark_in` and `mark_out` since minor version 4 (jobs of earlier files get the one that their marks give when they are opened); the next one before it is queued, which follows the marks |
| `media_fields` | fields of media of one's own: `name`, `kind` (`text`, `number`, `date`, `choice`, `checkbox`), `choices`; what is written is in the `fields` of the media, as text |
| `lut_dirs` | folders with LUTs |
| `luts` | `[{path, content}]`: what the LUT files in use held when they were chosen (a checksum), so that one that holds something else now is told; renamed with the LUTs, forgotten with the last use |
| `targets` | `[{name, output, peak_nits, paper_white, gamut_limit, drt}]`: deliverables that timelines are trimmed for (what is not written is as the project has it; `gamut_limit` `none`: no limit) |
| `spaces` | `[{id, def}]`: colour spaces of one's own that the project names, each under its name with the mark of what it is made of (`name@mark`, 12 hexadecimal digits) and its definition (as `color_manage op=register` takes it); what nothing names is not kept |
| `vars` | words of one's own: `{"client": "ACME"}` |
| `raw` | how camera RAW is developed that has nothing of its own (`raw` of Decode); new items begin with it |
| `burn` | what renders write over pictures when they take the project's burn-ins (`burn_project`): `burn_top_left`, `burn_top`, `burn_top_right`, `burn_bottom_left`, `burn_bottom`, `burn_bottom_right`, `burn_size`, `watermark`, `watermark_position`, `watermark_size`, `watermark_opacity`, all as texts |
| `folders` | `media`, `proxies`, `stills`, `renders`, `cache` (the pictures that are kept of its timelines), `shots` (shot folders that were made for compositors elsewhere, `interchange op=export format=vfx`: the renders of every shot in them, `<folder>/<shot>/renders` beside `<shot>.json`, are watched while the project is open, and what comes there becomes the take of its shot); relative ones count from the project file |
| `snapshots` | see below |
| `scores` | notes and controllers that parameters follow (`@midi:4`): `id`, `name`, `notes` `[[start, length, channel, note, velocity], …]`, `controls` `[[when, channel, number, value], …]` |
| `writing` | `fonts`: families that may be used (none = all); `words`: words that are right though no dictionary has them |
| `handoffs` | `[{uid, name, at}]`: the hand-offs this project went through; the project it came from has a snapshot of the same `uid` |
| `story` | `recipes`: id → workflow, opaque; `variants`: timeline → `master` (the timeline it follows), `size`, `secs`, `language`, `reframe`, `tracks` (tracks, buses, sends and groups of the master → its own), `made` (clips as they were made, by the master's clip), `laid` (the timeline without clips as it was given last: what differs from it was changed by hand), `seen` (what the master was like) |
| `ui` | state of the interface, opaque |

## Media item

`id`, `name`, `path`, `rel`, `bin`, `label`, `flags` (colours, each once), `rating` (−1 rejected, 0 to 5), `good`, `notes`, `keywords`, `fields` (scene, shot, take, camera, reel and fields of one's own), `mark_in`, `mark_out`, `sound_in`, `sound_out` (marks of its sound where they are not those of the picture), `limit` (`[in, out]` of a subclip), `color_space_override`, `range_override` (full range or not), `exposure` (stops), `pipeline`, `channel_mode`, `channel_order`, `proxy_path`, `order` (place in the manual order), `transcripts`, `measured` (of an audio stream: `levels`, base64 of one byte for every fiftieth of a second, 0 silence, else −90 dB + (n − 1) · 90/254 dB; `beats` `[[when, place in the bar], …]`), `decode`, `original` (the clip it was rendered from in place), `original_in` (where that clip begins in it, after the handle), `photo` (of a photo that is in no album: how it was developed when it left the last one), `synced`, `grades` (versions of a grade that its clips share, each with a `name`; keyframes in the time of the source), `default_grade` (the name of the one that new clips of it begin with), `mattes` (media that are mattes of it, frame by frame: `media`, `channel` (`luma`, `alpha`, `red`, `green`, `blue`; none: alpha where there is one, else luma), `offset` (frames of the matte before the first frame, in place of what both timecodes say)), `growing` (the file is still being written: its length and its pictures follow it), `grew` (it came out of a watched folder before it was whole and was taken up again when it was: `was`, how long it was then, and `wait`, how long the folder waited).

Synced sound, recorded by another device at the same time: `media`, `at` (time of this item at which time 0 of the other lies), `speed`, `replace`, `method`, `confidence`.

Decode, how the file is read: `numbered` (`auto`, `single`, `run`), `rate` (of a run of pictures), `alpha` (`auto`, `ignore`, `straight`, `premultiplied`), `par` (1/10 000), `long_side` (vector graphics), `part` (layer or page), `turn` (degrees clockwise on top of how the file is turned: 90, 180, 270; `info` is already turned), `conform` (the rate its frames are played at, one after the other: slow or fast motion), `deinterlace` (`adaptive`, `linear`, `blend`, `off`), `field_order` (`auto`, `progressive`, `top`, `bottom`), `pulldown` (1 to 5: 2:3, 6 to 10: 2:3:3:2, by the frame of five that begins; 0 none), `start_tc` (the first timecode in frames in place of the file's, which `info.meta` keeps as `file.timecode`), `raw`: `space`, `gamut` (`auto`: that of the space; `davinci_wide`, `rec2020`, `p3_d65`, `sgamut3cine`, `ap1`, `ap0`: the curve of the space on these primaries), `exposure` (1/100 stop), `iso` (0 = as shot), `kelvin`, `tint`, `clip_highlights`, `noise`, `sharpness` (per cent), `lens`, `reduce`, `demosaic` (`auto`, `fast`, `fine`: movies of a sensor); `around` (what its picture shows of everything around, in place of what the file says: `flat`, `equirect`, `half_equirect`; `auto`); `field` (what its sound is, in place of what the file says, of streams of 4, 9 or 16 channels: a sound field of order 1, 2 or 3 as `ambix` (ACN, SN3D), `fuma` (Furse-Malham B-format) or `n3d` (ACN, N3D); `auto`).

Transcript, at most one per audio stream and language: `stream`, `language` (BCP 47), `source` (`apple`, `import`, `script`), `fingerprint` (of the file it was made from), `speakers` (`n` counted from 1, `name`, `label`), `words` in order: `[start, end, text, confidence, speaker, edited]` in media time, without the defaults at the end.

`info`, what was found in the file: `container`, `duration`, `file_size`, `mtime_ns`, `fingerprint`, `video`, `audio`, `start_tc` (frames), `drop_frame`, `tc_rate`, `reel`, `tracks` (`track`, `role`, `codec`: what each is there for, of files that have more than pictures, sound and time), `meta`, `color_space`, `color_reason`, `color_confidence`, `range_hint`, `members` (image sequences: 16 hexadecimal digits for each place, what its file held and how large it was, then that with its time; zeros where none lay, 00000001 in the first half for none that could be read).

Video stream: `track`, `codec`, `profile`, `fourcc`, `width`, `height`, `coded_w`, `coded_h`, `par`, `rotation`, `mirrored`, `rate`, `vfr`, `frames`, `duration`, `bit_depth`, `chroma`, `alpha`, `interlaced`, `top_field_first`, `intra_only`, `raw`, `spatial` (both eyes are in it), `stereo` (how they were recorded: `baseline` in micrometres, `field_of_view` in thousandths of a degree, `disparity` in ten thousandths of the width, `hero`: 1 left, 2 right; 0: not said), `projection` (`equirect`, `half_equirect`), `bitrate`, `tags` (`primaries`, `transfer`, `matrix` as in H.273, `full_range`, `log_transfer`, `max_cll`, `max_fall`, `master_max`, `master_min`).

Audio stream: `track`, `codec`, `sample_rate`, `channels`, `bit_depth`, `duration`, `start`, `language`, `layout`.

Colour pipeline: `mode` (`inherit`, `managed`, `lut`, `bypass`), `lut`, `lut_input`, `lut_output`, `lut_mix`, `look`, `look_mix`. A LUT is a path or `builtin:…`.

Bin: `id`, `parent`, `name`, `label`, `query` (a smart bin), `trash`, `off`, `order`.

## Timeline

`id`, `name`, `rate`, `width`, `height`, `sample_rate`, `start_tc`, `drop_frame`, `bin`, `multicam`, `angle_sound` (`locked`, `follow`, `mix`, `tracks`, `adaptive`), `sound_angle`, `auto` (nobody chose rate and size: the first footage that is placed decides them), `off`, `album` (its clips are photographs, each of its own size), `sphere` (its picture is everything around, equirectangular), `stereo` (both eyes are seen), `decompose` (placed on another timeline it is taken apart into its clips), `position_lock` (the clips of all of its tracks stay where they are), `markers_stay` (ripples leave its markers where they are), `gapless` (its first video track is a primary storyline without gaps; the clips of the other tracks are connected to its clips and move with them), `guides` (lines to lay things on: `upright`, `at` as a part of the frame, `color`, `locked`), `video` (bottom track first), `audio`, `subs`, `markers`, `comments`, `mark_in`, `mark_out`, `sound_in`, `sound_out` (marks of the sound where they are not those of the picture), `grade`, `sizing` (the parameters of the table `output_sizing`), `fx` (effects of the whole picture, before the timeline grade, with keyframes in the time of the timeline), `master`, `master_fx`, `master_muted`, `automation_follows` (the automation of tracks goes with the clips under it when they are moved), `buses`, `vcas` (fader groups), `linked` (tracks whose controls move together), `folders` (folders of tracks), `script` (what the prompter shows: lines, each may begin with its time), `notes`, `scaling` (how pictures of another shape are scaled where their clips have no `fit`: 0 fit, 1 fill, 2 stretch, 3 none), `pixels` (not square: `columns` that a frame is stored with, `num` and `den`, the width of a pixel over its height; `width` is as it is seen, and a version that does not know this shows the same frame and delivers it in square pixels), `main_format` (what the main output is: `mono`, `stereo`, `surround51`, `surround71`), `output` and `peak_nits` (colour output and display peak, where they are not the project's), `target` (the deliverable that it is seen and written for, by its name; a version that does not know it shows the timeline as it is without) and `trims` (what it has for deliverables: `target`, `params` of the table `node` behind its grade, `sizing` in place of its own), `loudness` (LUFS) and `true_peak` (dBTP; what its meters aim at, where that is not the project's).

Track: `id`, `kind` (`video`, `audio`, `subtitle`), `name`, `label`, `locked`, `position_lock` (its clips stay where they are: none is put on it, moved, trimmed or taken away), `muted`, `solo`, `sync_lock`, `target`, `auto_select` (paste, marks and navigation look at it), `source` (the track of a source that lands here: 1 = its first, 0 = none said), `height`, `audio`, `afx`, `fx` (of a video track: effects of what it shows by itself, with keyframes in the time of the timeline), `feed`, `folder` (the folder of the timeline that it is in, 0 = none), `style`, `language` (of a subtitle track, BCP 47), `clips` (sorted, never overlapping).

Feed (where a track or bus goes): `out` (bus, 0 = the main output), `sends_only`, `sends` (`id`, `bus`, `params`), `vca` (fader group), `layer_of` (the track that this one is a layer of: another recording of the same, which is not heard; 0 = none), `format` (of a track how the channels of its clips are read, of a bus what it is: `mono`, `stereo`, `surround51`, `surround71`, of a bus also `ambisonic`: a sound field), `channels` (which channels of an output of more than two it goes to: `panned`, `front`, `center`, `lfe`, `surround`, `rear`), `auto` (automation mode).

Bus: `id`, `name`, `label`, `muted`, `solo`, `audio`, `afx`, `feed`; in the order of the mixer. Fader group: `id`, `name`, `label`, `muted`, `solo`, `params`, `vca` (the fader group that it lies in). Link: `id`, `name`, `off`, `members` (tracks and buses), `params` (the controls that move together), `still` (how often a member was moved by itself; not written when it is 0). Folder: `id`, `name`, `label`, `closed` (its tracks are shown as thin lanes).

Clip: `id`, `link`, `kind` (`media`, `title`, `generator`, `adjustment`, `compound`, `multicam`, `comp`), `media`, `sequence`, `comp` (the composition that is its picture), `runs` (of a title: characters that look different, below), `stream` (of the sound of a multicam clip: which of the tracks that its angle recorded; 4294967295: every one, as the channels of one sound), `input` (how its recording is read, over what its medium says: `space`, `full`, `alpha`, `raw` as in Decode, `over`: texts and colours in the place of those of an animation, by what they are called, as `"text:Title": "Hello"`, `"color:Logo/Fill": "#ff8000"`; of a clip of sound it is kept and means nothing), `burn` (of this clip, before the project's; as there), `angle`, `connected` (in a gapless timeline: `to`, the clip of the primary storyline that it moves with, and `at`, how much later than its content the content of this clip begins), `name`, `enabled`, `label`, `flags`, `role` (what it is for: `dialogue`, `music`, `sfx`, `ambience`, `broll`, `titles` or a name of one's own; none: that of its track, by the track's name), `note`, `start`, `dur`, `src_in`, `speed`, `reverse`, `freeze`, `preserve_pitch`, `retime` (`nearest`, `blend`, `optical_flow`, `ml`), `flow` (of `optical_flow` and `ml`: `range` (`small`, `medium`, `large`: how far something may move from frame to frame) and `quality` (`faster`, `better`, `best`: the size of the pictures that motion is estimated in)), `remap` (`[{t, src, interp, ease}]`; `ease`: the two inner points of a `bezier` stretch, `[x1, y1, x2, y2]`, each 0 to 1; not written where it is `[0.42, 0, 0.58, 1]`), `keys_go` (what keyframes do when the clip is trimmed or gets another speed: `content`, the usual, `edges`, `stretch`), `keys_from` (while such a clip has another length than its keyframes were set for: `base`, that length; `len`, the one that they go by now; `shared`, they lie on parts of the clip; `go`; `keys`, for every keyframe where it is, where it was set, both behind the head, and whether it goes with the tail), `key_origin`, `video`, `fx`, `grade`, `versions`, `shared` (the name of the version of its source that it is graded with; its `grade` is that one, with ids of its own and keyframes at the same frames of the source), `group`, `trims` (what it has for deliverables, one for a target: `target`, `params` of the table `node`, a corrector behind its grade; nothing of it has keyframes), `angle_grade` (`over`, `replace`), `grade_off`, `conform_lock` (its recording is settled: conforming leaves it), `takes`, `take`, `gen_params`, `generator`, `stabilization`, `audio`, `afx`, `channel_mode`, `channel_order` (the channel of its source at every place, from 1, 0 is none; none listed: as the source has them), `fade_in`, `fade_out` (what the clip shows of its fades), `fade_in_part`, `fade_out_part` (the rest of a fade that a cut fell into: `before`, `after`), `life` (`before`, `after`: how much of what it is a part of lies in front of it and behind it, where that counts from its beginning or to its end: animations of titles, counters, fitted templates), `head`, `tail` (either may be longer than the clip where the clips beside it show the same on), `markers`, `words` (of a caption: `[{t, dur, text}]`, local time of the clip), `data` (what a title is filled with: `path` of a table, `""` = the footage under it, a name alone in a package from another Mac; `key`, the column that names its rows; `row`, the name of its row, or its number from 1; `fields`: what is written in which parameter, as `{"text": "{Name}, {Role}"}`), `others` (below). A clip of kind `generator` on an audio track is the tone of its generator (`tone`, `smpte_bars`, `ebu_bars`, `bt2111_bars`), or `ltc`: time code (SMPTE ST 12-1 LTC) that says the timecode of its timeline where it plays (above 30 frames a second a word is a pair of frames). Titles and subtitle tracks that say nothing of `second_weight`, `second_size`, `second_opacity`, `shadow_strength` and (subtitles) `size` look as they did before these existed; presets and new tracks say them.

Take, another source for the place of a clip: `kind`, `media`, `sequence`, `stream`, `input`, `angle`, `name`, `src_in`, `dur`, `key_origin`, `speed`, `reverse`, `freeze`, `remap`, `stabilization`, `rating`, `note`.

Run of characters (`runs` of a title): `from`, `to` (Unicode scalar values counted from 0; what reaches beyond the text has no effect), and only what is different: `font`, `weight`, `italic`, `size` (a factor), `color`, `stroke_color`, `highlight` (`[r, g, b, a]`, 0 to 1), `tracking` (1/1000 em), `baseline` (em, up), `features` (OpenType: `smcp, tnum`), `underline`, `strike`, `emphasis` (dots), `combine` (side by side in vertical text), `ruby` (the reading over the characters), `image` (the path of a picture that stands for the characters: as high as they are). Where runs overlap the later one wins, field by field.

`others` of clips, tracks, timelines, transitions and markers: what other applications keep about them in interchange files, by place (`item`; of a clip also `media`, of a timeline also `stack`) and by their name. It has no effect here and is written into the next file as it is (OTIO).

Transition: `type`, `dur`, `align`, `params`, `off`, `comp` (type `comp`: the composition that it is, of the picture before, its input 0, and the one after, its input 1; its published parameters are `params`), `others`. Marker: `id`, `t`, `dur`, `name`, `note`, `color`, `off`, `keywords`, `shapes` (what is drawn on its picture, as of a comment: `kind`, `points`, `color`, `width`), `chapter` (`title`, empty is the name of the marker; `thumb`, the picture that stands for it, from the marker on; markers of timelines only), `cue` (a line to be spoken again over the range of the marker, its name the number of the cue and its note the line: `character`, who speaks it; `of`, the cue that it was copied from with its timeline, whose takes are its own; markers of timelines only). A clip has markers too; their `t` counts as the keyframes of the clip do.

Comment: `uid`, `t`, `dur`, `author`, `at` (seconds since 1970), `text`, `resolved`, `resolved_by`, `shapes`, `replies` (`uid`, `author`, `at`, `text`). Shape: `kind` (`stroke`, `line`, `arrow`, `rectangle`, `ellipse`), `points` (0..1 of the picture), `color`, `width` (pixels of a 1080-line picture).

Stabilisation: `first`, `last`, `measured` (`translation`, `similarity`, `perspective`, `gyro`: the turns that the camera recorded), `readout`, `focal` (mm, of a picture 36 mm wide) and `sync` (ms by which the readings are late), both in place of the file's, `model`, `smooth`, `lock`, `max_zoom`, `adaptive`, `rolling_shutter`.

## Parameters

`video`, `audio`, `gen_params`, `master`, `style` and every `params` are objects of parameter id → value; only what differs from the default is there. A value is a number, a list, text, or `{"v": value, "keys": [[t, value, interp, …]], "off": true}`. The tables of parameters (ids, ranges, units, choices) are in `schema_get(kind=params|effect|transition|generator)`; ids and the order of choices never change. The `params` of a picture transition can also have `ease` (0 the kind's own course, 1 linear, 2 smooth, 3 s_curve, 4 ease_in, 5 ease_out, 6 custom), `ease_from` and `ease_to` (Bézier handles of custom, 0..1) and `missing` (what stands in for media that does not exist: 0 the edge frame, 1 the frames beside it backwards, 2 the frames beside it again); a transition without them is what it was before they existed. `matte_wipe` has `media`, the item whose brightness drives it, as text `"media:7"`: an id of this project like those of clips, renumbered when projects are merged and clips pasted, and an item it names is used.

`from`, `to`, `value`, `a`, `b` and `c` of controls, and what is published of them, may have `"to#": "987654.32"` beside `to`: the number as it was given, where the value holds less of it. It counts as long as it is that value.

A key is `[t, value, interp, …]`; `interp` is `linear`, `hold`, `bezier`, `spline` (two inner values per component) `path` (handles of a place in the picture, the speed along it), `bounce`, `elastic` or `spring` (their first number is the side: 0 where it arrives, 1 where it leaves, 2 both); older versions read the last five as linear. Beside the keys `loop` says what the parameter does outside of them: `{"before": …, "after": …}` with `loop`, `ping_pong` or `relative`; a side that is not named stays where it is. `axes` beside the keys: every axis of a vector has keyframes of its own, in the order of its numbers, each a list of keys whose value is one number, or the number at which the axis stands; `k` is then what versions that do not know `axes` read, the values at all of these times. A parameter whose value is made by an expression has a `link` beside the value: `{"v": value, "link": "@clip:12.opacity * 2"}`; references name clips, titles, generators, effects, nodes and nodes of compositions by their ids; what is heard is named `@clip`, `@clip:12`, `@track:7`, `@timeline`, what is played `@midi:4` (one of `scores`). Behind `|` stand modifiers, each of what stands before it: `value | shake(10, 8, seed: 3) | audio(@track:7, 20)`. What cannot be read is kept and has no effect.

A `type` of an effect, a transition or a generator (or of a node with an effect) that begins with `plug:` is a plug-in by its id and the first number of its version (`plug:org.example.bloom@1`; docs/PLUGIN_FORMAT.md). One that is not on this Mac, or was not reviewed there, is kept with all its values, and the picture is shown without it.

A `type` of a sound effect that begins with `au:` or `vst3:` is a plug-in of another maker, an Audio Unit or VST3, by its own id. Its `params` are those of the plug-in by their numbers (`p12`), `mix`, `state` (what it remembers beside them, base64) and, of an instrument, `notes` (what it plays) and `score` (where they came from). One that is not on this Mac is kept with all its values, and the sound passes as it is.

Effect: `id`, `type`, `enabled`, `params`, `comp` (type `comp`: the composition it is; types `surface` and `sky`: the one they show), `masks` (outlines in which it works: 0..1 of the picture of its clip, wherever that lies on the screen; of the frame for an adjustment clip, a track, a timeline), `mask_params` (the table `window`: where they all lie, and how they move), `light` (of a glow, a halation or light rays of a clip: `light`, the 99.5th percentile of the light of the clip where the effect stands, 1 is diffuse white, and `of`, a number that names what it was measured of). The text `edits` of `sample_repair` (an effect of sound) is the recording that the samples are of, a semicolon and the samples (Base64), counted in that recording: `media:7:0:fe` (item, stream, fingerprint of the file), `timeline:5` (of a compound clip), `timeline:5:1:0` (of a multicam clip: angle, stream) or `tone`; without a recording they count in the time of the clip. `spots` of type `retouch` is a JSON list: `id`, `how` (`remove`, `heal`, `clone`, `red_eye`), `points` (a place, or the middle of a stroke, 0..1 of the photo), `radius` (heights of the photo), `soft`, `from` (where it is taken from, from here), `patches` (of what is removed: `area`, `w` and `h` cells, `ways` in cells, `cells`: runs of `way`x`count`, 0 is none), `amount`, `off`, `dust`, `name`.

Outline: `id`, `name`, `off`, `open`, `op` (`add`, `subtract`, `intersect`, `exclude`), `invert`, `opacity`, `states`: `[{t, interp, points, expand}]`, all with the same number of points; `expand`: how much wider (below 0 narrower) than its points it is, pixels of a 1080-line picture, -4000 to 4000. A point: `p` (place, 0..1 of the frame), `i`, `o` (handles, absolute), `f` (soft band inside and outside, pixels of a 1080-line picture).

Run of letters: `from`, `to` (characters), `font`, `weight`, `italic`, `size` (a factor), `color`.

## Composition

`id`, `name`, `bin`, `light` (`auto`, `scene`, `display`), `role` (what it is made to be used as: `picture`, which is not written, `effect`: with a `duration` it is fitted into its clip, `transition`), `nodes`, `output` (the node whose picture it is), `published` (`id`, `name`, `name_zh` of those that come with Pounce, `node`, `param`, `page` (where it stands in the settings of who uses it), `range` (of its slider)), `marks` (notes, underlays and bookmarks of the graph: `id`, `kind`: `note`, `underlay`, `bookmark`, `text`, `rect` x y width height, `color`), and of a template `duration`, `intro`, `outro` (what stays as it is when it is stretched), `start` (the time of its own at which it begins); `template` (which template of the library it was made of: `id`, `name`, `version`); `made` (the nodes it was made of, the last one its output: what Reset makes it again; absent: not known).

Node: `id`, `type` (a kind that this version does not know is kept and hands its first input on), `label`, `enabled`, `pos`, `inputs` (node ids by port, 0 = nothing), `params`, `media`, `stream`, `sequence`, `src_in` (of loaders), `curves`, `lut`, `lut_mix`, `shapes` (outlines; of a `paint` node strokes: the first number of the `feather` of a point is how much its pressure lacks of the whole, 0 to 1; of a `warp.grid` node one outline with its points, row by row), `runs`, `inner` (the graph of a group), `drop_zone` (a loader that a template asks to be filled), `instance` (the node it is an instance of: all of them are set alike), `versions` (what else it can be set to: `name`, `params`, `curves`, `lut`, `lut_mix`, `shapes`, `runs`) and `version` (which of them counts, from 0; it is the node as it is), `keep` (its picture is kept on disk).

Published parameter: `id`, `name`, `node`, `param`.

## Grade

`name`, `nodes`, `output`, `pipeline`, `layers` (graphs over the first one, from below: compound nodes of the first graph. They work one after the other: what goes into the graph of a layer is what comes out below it (`inputs` `[]`) or the source (`inputs` `[0]`), and what comes out lies over what is below where its key is, by its `blend` and `opacity`). Node: `id`, `type` (`corrector`, `parallel`, `layer`, `splitter`, `combiner`, `fx`, `transform`, `compound`: a graph in one node, with `output`, the node of its graph whose picture comes out of it, 0 what goes in), `inside` (the compound node whose graph it is of; there 0 is what goes into that; absent: the first graph; a version that does not know it shows another picture and says that it does not know these fields), `label`, `color` (a label colour), `enabled`, `pos`, `inputs` (node ids, 0 = the source), `key_in`, `params`, `curves` (`y`, `r`, `g`, `b`, `hue_hue`, `hue_sat`, `hue_lum`, `lum_sat`, `sat_sat`, `sat_lum`: lists of `[x, y]`), `shapes` (the curves of its keys: the parameter `curve_shape` counts them, and while it has keys `curves` are what is there without them), `warp` (`[{plane, from, to, range, pin}]`, `plane` `hue_sat` or `chroma_luma`), `windows`, `lut`, `lut_mix`, `fx`, `strokes` (of a key by volume: `[{sub, colors}]`, colours as the qualifier sees them, 0 to 1; `sub`: taken out); of a shared one `shared` (nodes of clips that say the same are one node, with the same settings), `shared_at` (where its keyframes count from, in the time of its own) and `locked`. A version that does not know them shows every node as it is and changes one alone; what it saves is taken back to one by the next change of any of them.

Window: `id`, `type` (`circle`, `linear`, `polygon`, `bezier`, `gradient`, `matte`), `name`, `disabled`, `invert`, `op` (`add`, `subtract`, `intersect`), `params`, `points`, `shapes` (the points of its keys, counted by the parameter `shape`), `outline` (`of`, `at`, `frame`, `first`, `last`, `size`, `quad`: of a surface its four corners), `paint` (strokes over its mask: `[{erase, radius, soft, frame, first, last, media, points}]`, places and radius of the picture of the media, 0 to 1 of its size and of its height; frames of the source; `media`, in the window of a group: the item in whose picture it is). A `matte` without `outline` is what its strokes cover. `on_picture` (of a photo): the window lies on the picture and goes with it; its numbers are shares of the picture, and this is the shape (width over height) of the one that it was drawn on. 0: it stands in the frame. A node whose parameter `matte` is `media:7` has that picture as a key beside its own (`matte_channel`, `matte_offset`).

Still: `id`, `name`, `album`, `grade`, `image_path`, `source_clip`, `time`, `frame` (size of the timeline that it was grabbed from), `sizing` (the parameters of the table `reference_sizing`: how it lies beside a picture).

## Render job

`id`, `name`, `sequence`, `preset`, `renamed`, `params`, `held`, `mark_in`, `mark_out`.

## Snapshots

`uid`, `name`, `note`, `author`, `at`, `hash`, `state`. The first one's `state` is the project (without `snapshots`, `handoffs` and `ui`); every other one's is the difference to the one before it: `{"o": {key: difference}, "x": [keys that went]}` for objects, `{"a": [[index, difference], …]}` or `{"s": [at, how many, [new elements]]}` for lists, `{"r": value}` for everything else, `null` for nothing. `hash` is the hash of the canonical text of the state (xxHash-like 64 bit, `pn_base::hash64`): a snapshot that does not come out as it was kept is reported, not restored.

## Damage

Every file is checked once, after it was read and before anything uses it (`pn_model::load`). The rules are those of `validate`, which holds after every edit, and the limits of every field. A file that breaks none of them is read and written byte for byte as it was.

- **Repaired**: the right value follows from the file or from the rule: sorted, moved to the nearest possible value, a reference to nothing cleared, an id of its own given. Each repair is a note that names the object and what was changed; the notes are shown when the project is opened (`project op=open`: `notes`). Twelve objects are named per rule, the rest is counted. No clip is ever dropped: what cannot lie where it was lies on a track named 'Recovered'.
- **Refused**: the value could only be guessed, or the file is none that a project can be. The reason names the object and the field; the file is not touched.
- **Never**: a silent change, a crash, memory or time out of proportion to the file. Opening costs what the length of the file costs; depth, circles and repetitions add nothing.
- Opening is the same every time: the same file gives the same project, and what was repaired and saved opens without a note.
- A project with repairs counts as changed until it is saved, and says why (`unsaved_because`; in the window the state in the title bar). Opening writes nothing: autosave, a look from the command line and an agent's question leave the damaged file alone; a change, a save or leaving the project writes it, and the file as it was is the newest backup.
- A refused file leads to its older states: `project(op=versions, path)` lists restore points and backups, `project(op=open, path, version)` opens one in the place of the file. A version is one of that list and of the same project (`uuid`); anything else is refused by name, also by `restore`, and what another project left among the backups is listed as `other_projects`. That is a look: it counts as unsaved ("from an older version"), and the file is not touched before somebody changes something or saves; then it goes into the backups. Leaving it unchanged asks (save as, or not at all). Sessions without a window keep it, as all unsaved work, in the folder Autosave of the application's support folder.
- A file of a newer version (`minor`) is not held to the limits of this version's parameters; everything else holds for it too. What this version does not know is kept to the letter (above) and not checked.
- Sound may begin and end between two frames (footage of several devices, imports): that is no damage.

**What an edit stores is what a file may hold** (I-5, I-9). Every command, gesture, import and paste passes the same rules before it is stored (`load::beyond`, called by `Document`): what opening would have to repair is refused with the object, the value and what is possible, and nothing changes. The ranges stand once, in `pn_model::limits` and in the schemas of the parameters; commands and the fields of the window take them from there. Where a file may hold more than a command takes (`…_IN_FILES`), earlier versions took it and it shows what it says. Documents of other applications come in by the repairs of this table, which are said; what is found in media files is brought inside the limits. A project that could not be opened again (too large) is not written. `cargo test -p pn-commands --test range` takes every rule to its limit through the commands and calls them at random.

`cargo test -p pn-model --test load` breaks each rule, and breaks it again with the rule taken out; `--test load_fuzz` opens damaged and hostile files by the hundred thousand and checks the result with a checker of its own. A rule that is not in this table fails the test.

| Rule | Outcome | Holds afterwards | How, or why not |
|---|---|---|---|
| `file.size` | refused | at most 512 MB, 4 million objects and 40 million values | Counted before anything is built, so that the memory a file takes is bounded. |
| `file.field` | refused | every field holds its kind of value | A value of another kind (text for a number, a list for an object). Which value it was can only be guessed; the reason names the object and the field. |
| `file.twice` | repaired | a key stands once in an object; of several the last one counts | The last one counts, as in every other reader of JSON. |
| `file.missing` | repaired | what is always written is there; what is not has its default | The tracks of a timeline, the clips of a track, the path of a medium, the inputs of a node …: named, so that a loss is seen. A clip without a start has no place and lies on a track 'Recovered'. |
| `file.lost` | refused | the timelines are there, and the frame rate of each | Nothing is left to open, or every time would be a guess: an older state of the file is the way. |
| `file.number` | repaired | a number is a number; one that is none has its default | `null`, `1e999` and numbers beyond the kind of the field. The note names object and field. |
| `id.room` | refused | ids are far below 2^53, so that there is room for new ones | An id near 2^53 leaves no room for the next ones, and it may be anyone's. |
| `id` | repaired | every object has an id of its own; the first one keeps it | Later ones get the next free id. Wires of a grade, media and timelines that clips use, and the open timeline follow; a reference that could mean both keeps meaning the first. |
| `id.next` | repaired | the counter of ids is above every id | One above the highest id. |
| `text` | repaired | names and paths have at most 4,096 bytes, texts 1 MB | Cut at the end of a character. |
| `project.uuid` | repaired | the identity is letters, digits and dashes | A new one, the same at every opening of the file. |
| `project.defaults` | repaired | new timelines have a frame rate, size, pixels, sample rate and scaling that a timeline can have | The nearest possible value; 3840 x 2160 when a side is 0. |
| `project.color` | repaired | display peak and reference white are 1 to 10,000 nits, mixes 0 to 1 | The nearest value; for a light level of nothing or less the usual one (100 and 203 nits). |
| `color.own` | repaired | a project carries each colour space of one's own once, with its definition | Those that stand there twice, have no mark, are no object or have more than 16 KB go; of more than 256 the first are kept. What a definition says is read by the engine: one that is none, or another one than its mark says, is said at every opening and has no effect. |
| `color.id` | kept | colour spaces and display transforms are known; one that is not stays, named, with a stand-in that is named too | The file keeps the name. Every opening says it and what stands in: Rec.709 Gamma 2.4 for what is shown, for a medium and for the ends of a LUT, DaVinci Intermediate for what is graded in, Pounce for the display transform, a node's own space for its ends; a camera rule with such a name has no effect. It is no repair; the viewer and the check before a render say it too. An edit cannot set one. The names are in `pn_model::colour_ids`. |
| `project.fields` | repaired | fields of one's own have names, each its own | Left out. |
| `project.active` | repaired | one of the timelines is the open one | The first timeline. |
| `bin.place` | repaired | bins lie in each other without circles; what is in a bin that is not there lies outside | To the root. |
| `media.key` | repaired | media is filed under its own id | The key counts, because clips refer to it. |
| `media.info` | repaired | sizes, rates, lengths and counts of streams are possible | The nearest value; a rate that is none counts as 24; of more than 256 streams the first 256 are left. What is in the file itself is found again when it is there. |
| `media.values` | repaired | rating, exposure, order and turns are possible | The nearest value. |
| `media.marks` | repaired | in lies before out | Marks that contradict each other are cleared. |
| `media.limit` | repaired | a subclip has a range that is not empty | All of the media is its. |
| `media.transcript` | repaired | words of a transcript have text and length and follow each other; one per stream and language | Words without text or length are gone, words over each other are cut; of two transcripts the first. |
| `media.measured` | repaired | beats follow each other; levels of one stream are there once | What is not so is gone and is measured again. |
| `project.writing` | repaired | words and fonts that a project knows stand there once | The first one stays. |
| `project.scores` | repaired | notes and controllers are possible ones, in order | Others are gone. |
| `groups.count` | refused | at most 2,000 grade groups | Which of them to leave out would be a guess. |
| `timeline.rate` | repaired | a rate close to one that a timeline can have becomes that one | Within 2 % (29733/1000 is 29.97). Clips then begin with the frames of that rate. |
| `timeline.rate.unknown` | refused | the frame rate is one that a timeline can have | Times in frames depend on it: any other would move every cut. |
| `timeline.size` | repaired | sides are 16 to 16,384 and even | The nearest possible value of each side; 1920 x 1080 when a side is 0. |
| `timeline.sample_rate` | repaired | 8,000 to 768,000 Hz | 48,000 Hz. |
| `timeline.pixels` | repaired | a pixel is 0.25 to 4 times as wide as high, and the stored columns are as wide as the frame is seen | The columns that are; square pixels when there are none. |
| `timeline.settings` | repaired | scaling is one there is, display peak 1 to 10,000 nits, loudness −60 to 0 LUFS, true peak −24 to 0 dBTP | The nearest value. |
| `timeline.start` | repaired | the first timecode is a possible time | The nearest value. |
| `timeline.marks` | repaired | in lies before out | Marks that contradict each other are cleared (also those of render jobs). |
| `timeline.lost` | repaired | what clips are linked to is in the file | How many pictures or sounds are missing, and of which recordings, is told by the links of what is left. |
| `timeline.markers` | repaired | markers are in order and at possible times | Sorted; times to the nearest possible one. |
| `timeline.comments` | repaired | comments are at possible times and their drawings can be drawn | The nearest possible time; drawings that are none are gone, the words stay. |
| `timeline.guides` | repaired | guides lie in the frame or near it | Left out. |
| `trims` | repaired | a clip and a timeline have one trim for a target, and nothing of it moves | Left out. |
| `timeline.mixer` | repaired | tracks and buses go to buses and groups that are there, and no bus feeds itself | To the master; of a circle the connections that close it are gone. |
| `track.count` | refused | at most 1,000 tracks of a kind | Which of them to leave out would be a guess. |
| `track.kind` | repaired | a track is of the kind of its list | The list counts: it says what is mixed and what is shown. |
| `track.height` | repaired | 0 to 10,000 | The nearest value. |
| `clip.order` | repaired | clips of a track are in order | Sorted by time. |
| `clip.place` | repaired | clips lie between 0 and 1,000 hours | What lies before 0 is cut off there (what is seen and heard from 0 on stays). A clip that lies wholly where nothing can lie goes behind everything, on a track 'Recovered'. Beyond 1,000 hours it ends there. |
| `clip.place.full` | refused | what has no place fits behind the rest | There is no room behind the others. |
| `clip.length` | repaired | clips last from one frame to 1,000 hours | One frame, or up to the limit; if that does not fit between its neighbours, on a track 'Recovered'. |
| `clip.grid` | repaired | pictures and subtitles begin and end with a frame; sound may lie between two | To the nearest frame of its timeline, at least one long. |
| `clip.overlap` | repaired | clips of a track do not overlap | The earlier clip stays, the later one keeps its time on a track 'Recovered' of the same kind: as few tracks as hold them, and no clip is dropped. |
| `clip.overlap.many` | refused | at most 1,000 clips lie over each other | They would need more than 1,000 tracks. |
| `clip.speed` | repaired | 0.01 to 100 | A negative one runs backwards; 0 is 1; others the nearest value. |
| `clip.source` | repaired | the source begins at a possible time | The nearest value. |
| `clip.ramp` | repaired | points of a speed ramp are in order and at possible times | Sorted; impossible points are gone. |
| `clip.fades` | repaired | fades fit into their clip | Shortened, the one at the beginning first. |
| `clip.transition` | repaired | transitions fit between their clips | Shortened as after an edit; gone when it has no length. |
| `clip.markers` | repaired | markers are at possible times | The nearest value. |
| `marker.shapes` | repaired | what is drawn on a marker can be drawn | Left out. |
| `clip.chapters` | repaired | chapters are markers of timelines | A marker, no chapter. |
| `clip.cues` | repaired | cues of ADR are markers of timelines | A marker, no cue. |
| `clip.media` | repaired | the media of a clip is in the project | An offline placeholder with the name of the clip: choose the file for it. |
| `clip.timeline` | repaired | the timeline of a compound or multicam clip is in the project | An empty timeline 'Missing: ...' of the same size and rate. |
| `clip.loop` | repaired | no timeline contains itself | The clips and loaders that close the circle show an empty timeline 'Missing: ...'. |
| `clip.deep` | refused | timelines lie in each other at most 64 deep | More than 9 are opened with a note (the innermost are not shown), more than 64 are no edit. |
| `clip.take` | repaired | the take that is shown is one of the clip's, and takes begin and run at possible values | The first take; the nearest values. |
| `clip.runs` | repaired | looks of characters have possible values, at most 1,000 | Those that have none are gone; the characters look like the rest. |
| `clip.comp` | repaired | the composition of a clip or an effect is in the project | An empty composition 'Missing: ...'. |
| `clip.angle` | repaired | the angle of a multicam clip is one of its timeline | The last angle. |
| `clip.group` | repaired | the grade group of a clip is in the project | In none. |
| `clip.link` | repaired | linked clips have a partner on the same timeline | A clip without partner is unlinked (on a locked track it stays, as after an edit); a link that spans timelines is one link per timeline. |
| `clip.stabilise` | repaired | settings of a stabilisation are possible | The usual settings; the measured range stays. |
| `grade.wires` | repaired | nodes are connected to nodes that are there, with as many inputs as they take | To the source of the clip; inputs too many are gone. |
| `grade.circle` | repaired | nodes do not read themselves | The wire that closes the circle is cut, in the order of the nodes. |
| `grade.compound` | repaired | nodes stand inside compound nodes, wires stay in their graph, layers are compound nodes of the first graph | What stands inside no compound node stands in the first graph; a wire to another graph is cut; a layer that is none leaves the list; a compound node that is no layer loses its blend and opacity. |
| `grade.values` | repaired | places, mixes, curves and outlines are possible; curves are in order | The nearest value; curves are sorted. |
| `comp` | repaired | compositions are filed under their own id; their nodes, wires and published parameters are possible | Nodes stay; impossible wires and what is beyond the limits are gone; `made`, where it cannot be read, is forgotten. |
| `param.form` | repaired | a parameter holds its kind of value | Its default; numbers too many are gone, numbers too few are completed with the usual ones. |
| `param.value` | repaired | values are inside their limits | The nearest value; a choice that is none has its default. Not for files of a newer version: its limits are not known here, the value stays and is drawn as far as this version goes. |
| `param.keys` | repaired | keyframes are in order and at possible times | Sorted, one per time; those at impossible times are gone. |
| `param.links` | repaired | linked parameters do not follow themselves | The last link of the circle is removed; the parameter keeps its own value. |

Limits: 512 MB, 4 million objects and 40 million values in a file; 4,096 bytes of a name or path, 1 MB of a text; 2,000 grade groups; 1,000 tracks of a kind; timelines 64 deep; 1,000 hours of a timeline; times of 100 years; ids below 2^53.

## Backups

What a save replaces is kept in a hidden folder beside the file, `.film.pounce.saves` for `film.pounce` (`pn_model::backups`), and brought back from the list of `project(op=versions)`. A save that changes nothing makes none, one that fails changes none, and a process that dies in between loses none.

| File | Holds | Stays |
|---|---|---|
| `1.pounce` to `5.pounce` | the newest five, with the time at which they were saved | until five others came |
| `1795662571.pounce` (seconds since 1970, `-2` for a second one) | older ones | the last one of each of seven days in which something was replaced, then the last one of each of twelve weeks before those |
| `person.pounce` | the last state that a person saved and an agent saved over; a file that was damaged since is none (it is one of the newest five), one that opens with repairs only while there is no other | until an agent saves over a newer one of a person |
| `before-agent.pounce`, `before-agents.pounce` | the project before the first edit of an agent in a session, also what was not saved: of the latest session, and of the first one since a person saved | until a person saves the file; then they are the newest of the five, unless the same state is there anyway |
| `replaced-<seconds>.pounce` | what stood in the film when something was saved over it that was not made from it: an older version that was opened, or restored and not undone, another copy of the same template that has its place, work that was put back over a newer film, what is open over a file that changed on disk | for thirteen weeks from then, or until somebody throws it away (`project(op=forget, path)`); no save turns it out, and the answer names it (`replaced`) |
| `agents` | which of the last saves were an agent's, by their content | while an agent has the last word |
| `of` | whose the folder is: the film's `uuid`, the name of its file, and which file that was after the last save (its number, and its content) | always |
| `line` | every state that Pounce wrote into the film or replaced there, in order: the number of the file and the hash of its content (16 bytes of hash, as text), the first one as `begun`; `at`: where the film lay; `?`: here states are missing (a version before, another program); `from`: what stands before this was another file's. The last 4,000: at most 130 KB. A save adds one or two of them at the end, some 60 bytes, and reads the last 1 KB; nothing waits for the disk | always |
| `held` | what the film held while there was unsaved work on it, as work is compared with it: work that was done again and saved is in the film, also when that state has made room. 32 letters for each, the last 4,000; written only while there is such work | always |

**Whose they are** (`pn_model::saves`). A film is known by its `uuid`, and among copies of one template, which have one `uuid`, by its file: the number of it, else its content. Its folder is `.film.pounce.saves`; when that is another film's, `.film.pounce.<uuid>.saves` (`<uuid>-2` and so on). Nobody writes into the folder of another film, also when that was renamed or deleted and its name is used again: `new` and `save_as` at such a place say that they are there, `versions` lists them as `other_projects` (`same_origin`: the same `uuid`, and not known to be this film). A film that was renamed or moved while it was closed finds its folder (beside it, or where the library remembers that it was: `Films/<uuid>`) and takes it along with its first save, as it does at once when it is open; on another volume it stays, which the save says, and is found: the new folder says what it was begun from, and what the old one was signed with last is that. A folder of a version before has no `of`: its states say whose it is, one with states of two films is nobody's and stays as it is, and so does one that cannot be read, or in which something cannot be read (the save says where the states go until then; when none can be kept at all, it says that too). What cannot be read is never taken for the same as something else. A film that was deleted and comes back to its place (its work, a backup or a version of it is saved there) goes on with its folder. What came back from elsewhere with another number and another content (a version control system, another program that writes the file anew while it is closed) begins a folder of its own. What cannot be reached (no rights, a disk that is not connected) counts as there.

**Opened by its path**, a backup, a version of the library, an autosave or a thing in `Removed` is a copy without a file: nothing is saved into it, `save` says where its film is, and the answer how it is put back. Of several films that it can be none is taken: that is said, and none of them becomes an agent's to write.

At most 27 states beside those that were kept apart: a project of 10 MB costs at most 270 MB there, and 10 MB more while it is being saved. A save that the window makes by itself counts as an agent's when an agent made one of the edits since the save before, else as a person's; it does not settle what stays until a person saves.

Restore points in the library (the window makes them, and a save by a command): one every ten minutes in which something changed, none that is like the one before. The newest 50 stay, and the last one of each of 24 hours, of 7 days and of 12 weeks before those, in which there is one: at most 93 (930 MB for a project of 10 MB). How often, and how many of each, are settings of this Mac (`point_minutes`, `points_newest`, `points_hours`, `points_days`, `points_weeks`), which only a person changes.

## The file itself

A save takes the place of the file as a whole (written beside it, then renamed) and keeps what the file has besides its content: permissions, group and owner, access list, Finder tags and comments and every other extended attribute, date of creation, whether it is hidden. Its backups, and their folder, can be read by those who can read the film. A file that is read-only or locked is not replaced, whoever asks; what could not be kept (an owner on a volume that does not allow it) is said with the answer. The same holds for everything else that Pounce replaces (`Output`: renders, stills, OTIO, subtitles, LUTs, CDLs, settings). What is new has the rights of new files.

## Work that is in no file

It belongs to who made it, person or agent, until somebody takes it up and saves it, or throws it away with a word. No other session writes over it, moves it or removes it.

- **Where.** Servers keep it in `Autosave` in the library, the window in the folder of the project there (`Projects/…/journal*.pounce`). `Unsaved` in the library holds a file for every such folder that has, or had within a day, a journal (its path, written before the journal is), so that nobody looks into the folder of every project there ever was; all of them are looked into once a day. Every opening of a project has a file of its own; a name that is there is not taken (`journal 2.pounce`). An opening replaces and removes only its own: it goes when all of it is in the project file, or was taken back.
- **Header.** The file begins with `"journal": {"path", "of", "at", "pid", "boot", "session", "rev", "edits", "who", "by", "base", "file", "from"}`: the project file (`of`: of work that has none of its own because it was taken up), what is known of its film (`from`, see below; `base` and `file` are the same for versions before), when, the process that has it, the opening and which of its states this is, how many edits since the last save and whose (`person`, `agent:<client>`). Then the project as in its file. Of one opening the state with the highest `rev` is listed. Files of earlier versions say neither `session` nor `who`; they are listed all the same.
- **Told.** Whoever opens a project (`project(op=open)`, the window, also after a crash) is told of what is of its film (see below) and is not in it: what equals the file or one of its backups is not named. What another process has open is named with it, what this one has open is not.
- **Taken up** (`project(op=recover, path)`, Restore in the window): it stays where it was until it is saved, and then lies in `Removed` for a month. The state of the file goes into the backups as with every save. A look at it leaves no copy. Of a film that was moved it goes back into that, wherever it is.
- **Open** is what a living opening has, also one that only reads: it holds a lock (`Open/<session>` in the library, `"held"` in the header), which ends with its process.
- **Thrown away** (`project(op=forget, path)`, Remove in the window, `discard=true` with `new`, `open`, `close`): also to `Removed`, to its last edit, for a month. An agent throws away its own; for that of others it has to say that they want it (`discard=true`), and `discard` keeps what is also somebody else's.
- **Room.** Only an autosave behind the newest 20 whose content is in its file or in a backup of it is removed. Everything else stays, however many there are; more than 20 are said in the answers of `new` and `open` (`autosaves`: how many, how much on the disk), and `recover` without a path lists them.

## Whose it is

One rule (`pn_model::whose`) for work that is in no file. Of the films of its `uuid` that are known (at the place where it was begun, beside that and beside the one that is asked about, where the library remembers one, and wherever the number of a file is that it has seen) the work is of the one that fits best. What the work says of that (`"from"` in its header): the place (its path), the volume and the number of the file, the hash of what that held, and how it was opened (`film`; `older`, `restored`: what the film held is not what the work was made from; `copy`).

How well a film fits, the best first:

| | It fits because | |
|---|---|---|
| a | it has the number | the very file, not saved since, whatever it is called now |
| b | its line has the number and the hash | the film that went on from that file |
| c | its line has the hash, under another number or from before a `from`: on another volume, or at the place and with the folder of the file that had the number | brought back from a backup, its folder copied along |
| d | it only has the content, or its line has it or begins with it under another number of the same volume | a copy: of a template, in the Finder |
| e | nothing is known: no line, or one with something missing in it, or the work says nothing | versions before, other programs |
| f | its line is whole and does not have it | it is another film |

Whose it is then:

| Best | What else is there | The film at the place | Others |
|---|---|---|---|
| a or b, one | anything | its own if it is that one, else another's | its own if it is that one, else another's |
| a or b, several (a folder copied with its states) | | its own, if it is one of them | nobody can tell if none of them is at the place, else another's |
| c | it is at the place | its own; nobody can tell when the very file lies in a Trash | another's |
| c, one | nothing is at the place, or a film of f, or a new file (below) that is not a copy of what the film was saved as | another's | its own |
| c, one | a film of d or e at the place, or the place cannot be looked at, or the very file lies in a Trash | nobody can tell | nobody can tell |
| c, several | none of them at the place | nobody can tell | nobody can tell |
| d or e | it is at the place, is no new file (below), and no other one fits as well | its own | another's |
| d or e | it is at the place, and a new file, or another one fits as well or better, or the very file lies in a Trash, or a folder there has the line but is not its folder | nobody can tell | those on another volume: nobody can tell; else another's |
| d or e | none of them is at the place (it is gone, or f) | nobody can tell | nobody can tell |
| d or e | the place cannot be looked at | | another's |
| f | | nobody can tell | another's |

A new file is one whose number is another one than that of the file that the work was begun from, on the same volume, and that has not got its folder of states: a place that is filled anew from a template. What it holds says nothing (a new copy holds the same). The library remembers for each film (`Films/<uuid>.files`, the last 2,000): the volume, the number and the content of every file that was read or written here, the number of its folder, and where it was; so a film is found that went elsewhere with its folder, or without it, and that nobody has opened there, and a file that was seen elsewhere since is not looked for in what lies at its old place. Without that (a library of a version before) a file at the place counts as the film as before.

So a film at its place is not silent about work that was begun there, unless the work is taken for another film's; and a copy that nobody has touched is not proposed as the place to save into. Numbers count on volumes that keep them (APFS, HFS+), compared by the volume's own identity; elsewhere a film is at best of c. The same place, the same content as the last entry and another number (a sync service that writes the file anew) is the film itself as soon as it has a folder of states (from its second save on): its line goes on without a gap. Before that nobody can tell. An older state at the place (Time Machine, a version control system) is in the line and goes on with it. A file that was saved by a version of Pounce that writes no line is at its place the film, when such a version has kept its states there since; its line goes on behind a `?`.

Nobody can tell: the work is named with `perhaps` at each of these, opened by `recover` without a film to write over, and goes under another name, or into the one that a person names (an agent needs their right to replace).

## Where media lies

Every item has the absolute `path` of its file and, where both lie on one tree, `rel`: the same from the folder of the project file. Opening looks in this order:

1. `path`, when the project lies where it was saved (`rel` leads to `path`).
2. The project was moved or copied (`rel` leads elsewhere): the file that `rel` leads to, when it is the recording that was imported (size, first and last 64 KB). So a folder that was copied with its media works with its own copy of them, also while the old folder is there. Another name for the same file (links) is no copy.
3. `path`, when it is there. When another recording lies where `rel` leads, that is said.
4. The file that `rel` leads to, whatever it is (a recording that is not the one that was imported is said as everywhere); else the item is offline.

What 2 and 3 have decided is one remark each when the project is opened (`notes`; in the window a notice) and `beside` of the item in `media_get`, until the project is saved: then its `path` is the one that is used. Opening changes nothing and does not count as a change.

## Locked projects

`project(op=seal)` locks a project with a key that lies in the keychain of the person (service `Pounce project key`, account: the name of the key). What Pounce writes of it from then on (the file, its older states, unsaved work) is an envelope: `format` `"pounce"`, `version` 2 (a version that knows nothing of it refuses the file and writes nothing over it), `uuid`, an empty `name`, for unsaved work `journal`, and `sealed`: `key` (16 hexadecimal digits: the first half of HMAC-SHA-256 of `name` under the key), `iv`, `mark`, `data` (base64). `data` is the text of the project as this page has it, AES-256-CBC with PKCS#7 under the first 32 bytes of the key; `iv` is the first 16 bytes of HMAC-SHA-256 of `iv` and the text under the last 32 (the same text gives the same bytes); `mark` is HMAC-SHA-256 of the `uuid`, `iv` and `data` under the last 32. The recovery code is the 64 bytes of the key in base64. Each line of the log of agents' calls (`calls.jsonl` in the library) is such a `sealed`, with `uuid`; so are the lines that were there before. Steps of earlier sessions are not written; states that were kept before are not encrypted; what is made for others (packages, archives, bins, renders) is not.

## Films that several computers share

Beside a film that is shared lies `.<name>.pounce.shared/`, on the same volume, with `shared` (it is), `turn/` (who writes the film at this moment), `who-<opening>` (who has it open), `lock-<kind>-<origin>-<id>` (what is locked, by the origin of its id; `0` and the id where nobody noted one), `saved` (what the last save of those who share it wrote: `hash`, 16 hexadecimal digits of the hash of its bytes, and `was`, the one before, while that save is not over) and `saved-<hash>.pounce` (the film as that save wrote it). Each but the last is JSON with `pounce` (`"shared"`, `"claim"`, `"saved"`); a claim has `token` (the opening), `host` (as the computer is called, to be shown), `mac` (a name that the computer has given itself by chance), `boot` (its start), `pid`, `began` (when that process began), `role`, `name`, `since`, `what`. A claim is made by a hard link, which the storage makes or refuses as a whole, and is said again every 10 seconds. One of a process of the same start of the same computer that is gone is taken over at once; any other one when it is older than 60 seconds by the clock of the storage (or of a time to come) and nothing is heard of it for 13 seconds more; by one at a time (`<name>.taking`). Files of other names, and files that do not say that they are Pounce's, are left alone.

`turn/` is a folder that is made elsewhere and takes its name when nothing has it; `who` in it is a claim. The new film is made in it and takes its place by a rename out of it. Who takes the turn away from somebody who is gone renames the folder: what was made in it can take no place any more, also when its maker was only asleep. Whoever saves joins what the film holds with what is open and what was read last, by the origins of the ids, and writes the film as a whole; what both changed is written by nobody before it is decided. A lock keeps others from changing a thing from then on, and decides nothing. What loses against a decision is kept among the states of the film (`replaced-<seconds>.pounce`). A film that holds something that no save of those who share it wrote (no `saved-<hash>.pounce` is of it: an older copy that was put back, a version before, another program) is a state of its own: what their last save wrote is kept among the states, and is in what is open before anything else comes in; what the film holds is joined with it (or, where its numbers say nothing, with the newest state that it can have been made from), what it adds comes in, and whatever it changes or takes away is a conflict, also where nobody who shares it changed that. `.<name>.pounce.lock` says `"shared": true`: a version that does not know it finds the film open elsewhere. Whoever closes it while others have it open gives it to one of them (their `host`, `mac`, `boot`, `pid`, `began`, `role`, `since`); the last one takes it away.

## Minor version 3

- **What a track ducks under is named by its id**: `duck_source` of a track's sound is `"track:12"` (`""` = nothing), no longer the place of the track. Files before 3 are read with the track that lay at that place (nothing, where the place was beyond the last one; the first track, where ducking was on and nothing was said). A version before 3 opens a file of 3 with a note that the parameter held another kind of value: it ducks under the first track there.
- **`off_with`** of a clip that is disabled: of linked clips those that were disabled together have one number (not written when it was all of them), so that enabling one of them enables its partners of that number and no other. Not there (files before 3) is 0 for all: they come on together as before. A version before 3 keeps it to the letter.

## Minor version 5

- **What a cut divides stays what it was.** `fade_in_part`, `fade_out_part` and `life` of a clip, and transitions that reach over the parts of a clip. None of them is written where no cut fell into a fade, an animation or a transition. A version before 5 opens such a file with a note and keeps the words to the letter; it shows each part with a fade of its own, as long as what the part has of it, and with the animation of a whole title, and makes a transition that is longer than its clip as long as that.

## Minor version 6

- **Documents in grey with a colour profile are drawn by the tone curve of the profile.** Nothing is written otherwise. Opening a file before 6 that uses such Photoshop documents names them in its notes, once for each opening, until it is saved.

## Minor version 7

What is new is written only where it is used. A version before 7 opens such a file with a note, keeps what it does not know to the letter, and does without it:

- **Gapless timelines.** `gapless` of a timeline, `connected` of a clip. A version before 7 has a timeline of tracks, in which nothing moves by itself.
- **Compound nodes and node layers.** The node type `compound`, `inside` and `output` of a node, `layers` of a grade. A version before 7 shows another picture.
- **Cues.** `cue` of a marker, with its `character` and `of`. A version before 7 has a marker.
- **Sound fields.** `field` of `decode` (a recording is a sound field whatever its file says) and how a clip turns it (`field_yaw`, `field_pitch`, `field_roll` of its sound). A version before 7 hears what the file says, not turned. A clip can be put into a sound field (`field_on`, `field_azimuth`, `field_elevation`, `field_spread` of its sound), and a bus can be one (`format` `ambisonic`); a version before 7 hears both in stereo. Recordings of a sound field are decoded for the loudspeakers of their track: opening a file before 7 that uses some names them in its notes, once for each opening, until it is saved.
- **Broadcast safe.** `broadcast_safe` and `broadcast_show` of `color`. A version before 7 limits nothing.
- **Shot folders.** `shots` of `folders`. A version before 7 does not watch them.
- **Plug-ins of VST3.** Sound effects of the type `vst3:` and the class id. A version before 7 plays without them.

New types of effects, generators and nodes of compositions are in the tables of `schema_get`; a version that does not know one leaves it out or hands on what comes in.

## Proposals for a later minor version

Nothing of this is written yet.

- **Counts, so that a loss without a trace is named.** What is cut out of a file is known today by what is always written (`file.missing`) and by what still points to it: links, media, timelines, groups (`timeline.lost`, `clip.*`). A picture clip without linked sound, a title, a whole timeline that nothing uses leave no trace. Each timeline would write `tally`: the clips of each track by kind (`{"video": [{"media": 18, "title": 2}, …], "audio": […], "subs": […]}`), the project the number of its media, timelines, bins, stills and groups. About 60 bytes per track; opening compares numbers that it has anyway. Names of lost clips would need a second list of all clips (about 7 % of the file); kinds and numbers are enough to look for an older state.
- **A count is a remark, not a repair** ("V1 of 'Doc' has 14 of 18 clips: 4 are lost, or an older version has written the file"), and does not count as a change. A version that does not know `tally` keeps it to the letter and keeps the newer `minor` as well, so after its edits the numbers are old although nothing is damaged. No field that every version rewrites tells the two apart; scripts that edit the file have the same effect. The first save writes the right numbers.

## Earlier forms

| Form | Difference | What opening does |
|---|---|---|
| 1.0 | no `minor`; `stabilization` may be the path of a cache file | the path reads as none and is named in the notes |
| 1.1 | no `transcripts`, `words`, `language` of a track, `fields`, `good`, `limit`, `comments`, `notes`, `vars`, `folders`, `snapshots`, `handoffs`, `story`, `places`, `feed`, `buses`, `vcas`, `script`, `decode`, `original`, `synced`, `takes`, `take`, `angle_grade`, `grade_off`, `angle_sound`, `sound_angle`, `comps`, `comp`, `runs`, `masks`, `mask_params`, `link`, `default_chosen`, `default_sample_rate`, `default_scaling`, `grades`, `default_grade`, `shared`, `spaces`, `others`, `measured`, `scores`, `writing`, `data` of a clip, `over` of its `input`, `made` of a composition, `light` of an effect, `image` of a run of characters, `fx` of a track, a timeline and a grade group | defaults; a project without timelines and media takes rate and size of its first footage |
| 1.4 | no `fade_in_part`, `fade_out_part`, `life` | none; a fade, an animation and a counter of a part begin and end with it, as they did |
| 1.5 | `origins` may be missing | none; of ids from before nobody knows who gave them: what they mean is judged by what they are. Photoshop documents in grey with a colour profile look otherwise now: they are named in the notes |
| 1.6 | no `gapless`, `connected`, `inside`, `layers`, `cue`, `character`, `field` of `decode`, `broadcast_safe`, `broadcast_show`, `shots`, `growing`, `photo`, `on_picture`, `method` of the chromatic correction | none. Recordings of a sound field that clips use sound otherwise now: they are named in the notes. Photos that looked otherwise in two albums, or were in one twice, are second copies (media items of their own) and look as they did: how many is said in the notes. A correction of fringes without `method` is `classic`, as it was |
