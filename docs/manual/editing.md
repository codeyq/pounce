# Editing in depth

[中文](zh-CN/editing.md) · [Contents](index.md)

The names are those of the interface; all keys are in [Keyboard](keys.md). What has no key is in the menus, in the menu of a right press and in the palette (`⌘K`).

## Selecting

- Press a clip, an edit point, a transition, a marker or a keyframe. `⇧`-press extends, `⌘`-press adds or takes away one. Dragging over empty tracks draws a rectangle.
- `↑` `↓` go to the clip or edit before and behind, `⌘↑` `⌘↓` to the first and last, `⌥↑` `⌥↓` move the selection to the track above and below.
- `⇧P` selects the nearest edit, `⇧D` the nearest clip. `⇧⌘↓` selects everything from here on the track, `⌥⌘↓` on all tracks.
- `⇧H` switches a selected edit between both sides, out and in; `⌥H` between picture and sound, picture, and sound.
- `⇧R` brings the last selection back, `⇧⌘A` deselects.
- Choose range (`⇧X` held while dragging over the tracks) selects a stretch of time on some tracks, whatever lies there. Cut out range, Remove range (`⌥⌫`) and Remove range and close (`⌥⇧⌫`) act on it, else on in to out of the target tracks.

Picture and sound of one recording are linked. With `⇧N` held only the thing under the pointer is touched; this is how a J cut or an L cut is made: hold `⇧N` and drag the edit of the sound.

## Placing: three and four points

The source is what is selected in the Pool. `I` and `O` mark its part; on the timeline they mark where it goes. Any three of the four marks decide; a missing one is worked out, also backwards from an out without an in. With no mark on the timeline the playhead counts.

| Command | Key | What it does |
|---|---|---|
| Insert | `,` or `F9` | Opens time at the playhead |
| Insert at nearest cut | `⌥,` | Opens time at the cut nearest to the playhead, splits nothing |
| Overwrite | `.` or `F10` | Covers what is there |
| Append | `⇧,` | Behind the last clip |
| Place on top | `⇧.` or `F12` | On the next free track above |
| Replace | `\` or `F11` | The clip under the playhead is replaced, its length stays |
| Replace at playheads | no key | Replace so that the two playheads show the same moment |
| Fit to fill | `⇧\` | Changes the speed so that the source fills in to out |
| Ripple overwrite | `⌥.` | Replaces the clip; what follows moves by the difference |

When four marks do not agree, Pounce asks beside the pointer: fit with a speed, or which of the four marks is left out.

Where it lands: on the target tracks, which are the ones whose number in the header is bright. Press the number, or `⌃1` to `⌃8` for V1 to V8 and `⌃⌥1` to `⌃⌥8` for A1 to A8. The small plate beside it (`V`, `A1–2`) says which stream of the source lands there; drag the plate to another track to change that.

By dragging from the Pool or the Finder: the upper third of a track inserts, below it overwrites, above all tracks a new one is made. Dropping on the picture offers the seven ways as plates.

**By timecode.** Place at timecode (menu Clip, Place) lays the source over what was recorded at the same time, on the first free track above. With Paint over the timeline (menu View, Overlays) a drag in the source viewer lays over the timeline what it passes over. Synced angles (the same menu) shows, beside each other, every recording that was running at the moment of the playhead; a press lays that one over the timeline. They are stills of the moment and are not played.

**Close-up** (menu Clip) lays the shot under the playhead once more above itself, closer and framed on the largest face, to the end of the shot. Without a face it is refused; a place in the picture can be given by command.

## Trimming

Without any key, what happens depends on where the pointer takes a clip; the pointer says which it is:

| Where | What the drag does |
|---|---|
| On the line between two clips | Roll: the cut moves, nothing else |
| Just inside an edge, in the body | That edge alone; leaves a gap or covers the neighbour |
| Just inside an edge, in the name strip | Ripple: what begins later follows |
| The grip at the bottom of the middle | Slip: other media inside the same clip |
| The grip at the top of the middle | Slide: the clip moves between its neighbours |

Held keys do it everywhere on the clip: `T` ripple, `Y` slip, `U` slide, `B` splits where you press.

With the keyboard:

- `Q` and `W` trim the head and the tail to the playhead and close the gap; `⌥Q` and `⌥W` leave the gap.
- `E` extends the selected edit, or the nearest one, to the playhead as a roll; `⇧E` as a ripple; `⌥E` leaves a gap.
- `[` and `]` move what is selected by one frame, `⇧[` `⇧]` finely, `⌘[` `⌘]` in steps. Nudge by in Settings is the length of one step.
- **By numbers**: `⌥↩` (Move, trim or size by a number). For clips: Move, Slip, Length; for edit points: Roll, Ripple, Trim. It takes frames, seconds and timecodes (`+12`, `−1:05`, `2s`, `01:00:20:00`): with a sign so much further, without one the place or the length itself. The duration of a clip can also be typed in the Inspector under Speed.
- While it plays, `K` with `J` and `L` goes frame by frame; held, a quarter of the speed.

Several edges can be selected and trimmed together; they go as far as all of them can. What stopped a trim is said.

**What follows a ripple.** Everything that begins behind the edit on tracks with sync lock moves by the same amount. A clip that lies across the edit on another track, such as music, is never cut; the track that did not follow is named. With Ripple keeps sync on (bottom bar), a ripple trim cuts such a clip and opens it, or takes out of it what is closed, so that nothing behind the edit goes out of sync; the message says which tracks were changed.

**The trim editor** is in the viewer while one edit is selected: the last outgoing and the first incoming picture, under them the film of both sides with what is left of the recordings (dark), and the transition that lies on the edit. Drag a picture or its film to trim that side, between the pictures to roll; `T` held ripples. Below are −5, −1, +1 and +5 frames and Loop around the edit, which plays around it again and again while you trim.

**Position lock** (menu of a track header, or of all tracks in the menu Timeline) keeps clips where they are: moves, trims and removals are refused and say so; grades, effects, levels, names and markers go on. A pin in the track header shows it.

**Gaps** are things too: press one to select it. Close gap, Close all gaps, Insert gap, Fill gap, Fill gap with speed, and `⌘C` `⌘V` for its length.

Sound can be moved by less than a frame: Sound a tenth of a frame earlier and later, and the same for its content and its ends. Sound onto frames puts it back.

## Tracks in order

These commands of the menu Timeline change what lies on which track and nothing that is seen:

- Clips onto the lowest tracks: every clip goes as low as it can.
- Bring tracks together: tracks become one where one has room for all of the next.
- Tracks by kind: pictures, titles and graphics, adjustments on tracks of their own.
- Remove empty tracks.

A clip never passes one that it lies over or under; locked tracks and tracks with effects stay.

**Roles** say what clips are for: dialogue, music, effects, ambience, B-roll, titles, or a name of your own (by command). Without one a clip has that of its track's name. Set them in the menu Edit, Roles, or in the menu of a clip under Flags and roles; Select clips of this role and Solo role use them. Clips can be coloured by role (Settings, Appearance), a render can hold only some roles (Only roles), and sound streams can be one for each role.

## Multicam and sync

- **External sound**: select pictures and sound files in the Pool, then Sync external sound. Pounce compares the sound and, where that says nothing, the timecode. A list says for each what was found, how far it lies off, and how sure that is; another way (timecode, in points, out points, markers, beginnings, by hand) can be chosen there.
- **Multicam clips**: select the recordings, then Make multicam clip; or Group into multicam clips, which finds which recordings belong together.
- **Cutting**: select the multicam clip and switch Beside on (`⌥9`): the viewer shows the angles. `1` to `9` cut to an angle, also while it plays; cuts made during one playback are one step of undo. The clip's menu switches an angle without a cut. Above the angles you choose how many are shown at a time (2, 4, 9, 16, 25 or all), turn the pages, and show them on the whole display (`⎋` goes back).
- **What is heard** is in the Inspector: one angle, the angle that is seen, all of them mixed, every track that an angle recorded on a track of its own, or all its channels as one sound.
- Sound follows angle, Grade replaces the angle's, Cut by voice (shows who speaks, by the levels and by the mouths in the pictures; of a picture with no face or several the sound alone decides, and that is said), Synchronise angles again, Flatten multicam (the recordings instead of the multicam clip) are in the clip's menu.
- Align clips brings clips that are already on the timeline into sync.

Cut by voice is a first version: look at its cuts.

## Compound clips and takes

`⌃G` makes a compound clip of the selected clips, `⌃⇧G` takes it apart. The result looks and sounds the same; what cannot is refused with the reasons, and Make compound clip that looks or sounds different does it all the same. A double press opens the timeline inside as a tab; `⎋` goes back up.

A timeline can be placed on another one like a clip. With Placed as its clips on (Inspector of the timeline) its clips are placed instead.

A take is another source for the same place: select media in the Pool and a clip, then Add as take; Next take and Previous take change it, with the grade and the effects kept; Finalise takes keeps the one in use.

## Speed

- `⌘R` opens the speed of the clip: per cent, or the frames of the source that are shown in a second.
- Reverse, Freeze frame (`⌥F`), Fill the gap.
- **Ramps**: Slow start, Slow end, Speed up, Flash in, Flash out, Bullet time, Hero, Montage. The speed lane on the clip has boundaries that can be dragged; `⌥`-press on it makes a new one. The speed of each stretch can be typed in the Inspector under Speed.
- **Between frames**: Nearest frame, Frame blend or Optical flow, in the Inspector under Speed (Frame interpolation).
- Recordings of a high frame rate: Play frame by frame plays every recorded frame of the media item as one frame of the timeline.

Jump cut leaves out frames at the markers of a clip, Rewind plays it back and on again. In the Keyframes panel the curve of a ramp has handles, Free curve smooths a point, and a second lane shows the speed in per cent.

## Transitions and fades

- `⌘T` puts the default transition on the selected edit, else on the nearest one. `⇧⌘T` goes from cut to dissolve to smooth cut and back.
- All kinds are in the Browser under Transitions: dissolves, wipes, motion, stylised, light, and the audio crossfade. An image wipe is driven by the brightness of a picture or a film. Hover to see one on your cut; double-press or drag to use it.
- Drag an end of a transition for its length, its middle for its place on the cut. Centre on the cut, start at the cut and end at the cut are commands.
- **Too little media**: a transition needs media beyond the cut. Hatching marks where there is too little; by default the edge frame is held. Fit transition to spare media, Trim clips for spare media and Select transitions with too little media mend it.
- **Wipe by what passes**: for a transition after a recording in which something passes through the frame. Where it has passed, the next clip is seen. The project must be saved: the picture that drives the wipe is kept in `Wipes` beside it.
- **Fades**: drag the corner at the upper end of a clip; drag the curve up or down for another shape. Fade in and Fade out are commands.

A fade has the value of its curve at the middle of each frame: the first and the last frame are never completely black.

## Titles

- `⌃T` makes a title at the playhead; type in the viewer; `⎋` ends typing.
- The Browser has ready looks under Titles: basic, lower thirds, chapters, social, credits, information.
- In the Inspector: font with its weights and axes, size, tracking, line height, width, vertical text, fill with gradients, three strokes, shadow, glow, bevel, box; animation in, out and while it stands, by line, word or letter. Parts of a text can look different.
- Chinese and Japanese: vertical writing, emphasis dots, pinyin and furigana over the characters. Readings are worked out: proofread them.
- Titles keep clear of subtitles and inside the safe area as long as you do not place them yourself.
- A text frame: with a height under Layout the text stands in a box and is aligned to its sides; what does not fit can become smaller.
- A picture between letters: choose it in the Pool, then Insert picture in title. It stands where the caret is or was last.
- **Shapes and callouts**: rectangle, ellipse, polygon, star, line and arrow, drawn arrows and circles, highlight box, counter and progress bar stand under Generators, the magnifier under Effects. Callouts come and leave by themselves, however long the clip is.
- **Palette of the picture** takes the main colours at the playhead and puts them over the picture as a generator that can be changed.
- **Attach to picture** (menu Clip, Titles and templates): the title goes with what lies under it at the playhead, turns and grows with it; Detach leaves it where it is.
- **Templates**: Save as template keeps a title or a composition, with its effects, fades and grade, in the Browser under Titles; what cannot come along is said. Saving one that was made of a template makes its next version; Update to newest template brings other compositions made of it to it (titles stay as they were made). Export and Import template for other Macs. Delete takes a chosen template out of the Browser, `⌘Z` brings it back. Publish parameter offers a parameter of a node of a [composition](compositions.md) in the Inspector of every clip of it. Places for media are filled in the Inspector.
- **Watermark and burn-ins**: Add watermark puts the picture that is chosen in the Pool, or a text, over the marked range or all of the timeline; Without the timeline's watermark in the settings of a render leaves it out. Burn-ins are texts with words in braces such as `{timecode}` or `{clip}` in the files of a render.

Known: in Japanese titles a Latin word with digits may break in its middle; set the line break by hand.

## Subtitles and transcripts

**Subtitles** lie on tracks of their own (S1). Add subtitle makes one at the playhead. Import subtitles reads SRT, VTT, ASS, TTML, iTT, SBV, LRC and EBU STL; the encoding of the text is found, and the Inspector says which one and how sure. Looks for a whole track: Plain, Highlighted words, Karaoke, Field behind words, Popping words, Word by word, Boxed. Split, merge, snap to cuts or to speech, two languages one above the other, Fix subtitles (too long, too fast, gaps) are commands. The Index finds and replaces, and checks the spelling.

- Link subtitles to clips ties each to the clip that says it: it moves with it, loses what it says in time that closes, and takes another speed along. Linked subtitles limit no edit of pictures and sounds.
- Subtitles to titles makes titles of them that look the same; Titles to subtitles the other way. A timeline that is placed on another one shows its subtitles.

**Transcripts** are made on the Mac by the speech recognition of macOS. Nothing is sent anywhere.

1. Open the Browser's view Transcript and press Allow. macOS asks once.
2. The language must be on the Mac: System Settings, Keyboard, Dictation, Languages. Pounce says what is missing; it does not download anything.
3. Select media items and run Transcribe; Tell speakers apart separates the voices.
4. Correct words in place, or Save transcript, correct the text file (TXT, CSV or SRT) and Import corrected transcript: what stayed keeps its times.
5. Edit by words: select words and remove them, and the picture and sound go too. Remove fillers (um, uh, 嗯), Shorten pauses, Mark found words, Build rough cut.
6. Subtitles from speech makes subtitles of what the timeline says.

**Translating** writes a second track with the same times. The texts come from an agent, from you, or on macOS 26 from macOS itself, on this Mac and for languages that are installed there (System Settings, Language & Region, Translation Languages); Pounce downloads none. The language of the subtitles has to be set. Terms of a glossary have to be translated as it says. Read the result: Pounce does not judge it.

```sh
pounce call subtitle '{"op":"language","track":"S1","language":"en"}' -p film.pounce
pounce call subtitle '{"op":"translate","track":"S1","language":"zh","provider":"apple"}' -p film.pounce
```

## Keyframes

- Press the diamond beside a value, or `A` with the parameter selected, to set a keyframe at the playhead. `⇧A` and `⌥A` go to the next and the previous one.
- `⌥K` opens the keyframe rows of a clip under it on the timeline. The Keyframes panel has a list of lanes and a graph of curves.
- Separate axes, on a place, a size or a colour with several numbers, gives each of them keyframes and a curve of its own. Once more puts them together.
- Interpolation: Linear, Hold, Ease in, Ease out, Ease both, Bézier, Free curve, Motion path, Back, Bounce, Elastic, Spring. Loop keyframes, Ping-pong and Repeat onwards repeat them.
- Once a parameter has keyframes, changing it at another time sets a new one. `R` on the parameter takes all away.
- **Auto keyframe** (menu View, Toggles): what is changed at the playhead sets a keyframe, also the first one. While it plays, a control that is held and moved records its movement, with as few keyframes as it needs.
- **Keyframes as a table**: a row for each moment, a column for each parameter; a cell that is typed sets its keyframe. Reverse keyframes plays what lies between the selected ones backwards.
- **Keyframes go with** (Inspector of a clip) says what its keyframes do when it is trimmed or gets another speed: they stay on what they were set on (Stay on content), as far from its edges (Edges), or on the same part of it (Stretch). Those that come to lie outside are kept.
- Pan and zoom (Push in, Pull out, Pan left and so on) makes a move of two ends; Pan and zoom rectangles shows them in the picture.

## Markers, flags, history

`M` sets a marker, `⇧M` and `⌥M` go to the next and the previous. A marker has a name, a note, a colour and a length; as a chapter it goes into the movie. Clip markers stay on the content of a clip. Flags (16 colours) and labels tell clips and media apart. Markers go with a ripple unless Ripple markers (menu Timeline) is off.

**Annotations.** Draw arrow, line, ellipse, rectangle or freehand (menu Mark, Annotate) draws on the picture of a marker, with colour and width. Annotations (menu View, Overlays) hides them. They are never part of the film; Burn in annotations in a job draws them into that file.

**Comparing.** Index, Compare lists what is different between this timeline and another one, a snapshot or a restore point: added, removed, moved, trimmed, other track, changed, and tracks, markers, mix and settings. Press a row to go there. Take over makes one thing here as it is in the other, Take all over everything.

```sh
pounce call timeline_compare '{"a":"timeline:1","b":"timeline:2"}' -p film.pounce
pounce call timeline '{"op":"merge","timeline":"timeline:1","from":"timeline:2","dry_run":true}' -p film.pounce
```

**Pace.** Mark the pace (Settings, Timeline) marks shots that are longer or shorter than the limits there, jump cuts and shots that repeat; the Index can show only these. `qc` with `pace` gives the list.

`⌘Z` and `⇧⌘Z` undo and redo. The History panel (`⌥⌘9`) lists all steps and goes to any of them. Project versions brings back restore points and backups; Timeline backups are kept about every ten minutes while a timeline changes; states with names can be kept in the project (snapshots, in History), brought back and compared, and `snapshot` with `branch` makes a project file of one.

## Options of the timeline and the viewer

- Settings, Timeline: the playhead stays in the middle, the selection follows it, zooming about the pointer or the playhead, scrolling along and across or one way at a time, a shadow of the playhead.
- `⇧S` switches skimming on; held, it skims as long as it is held.
- Menu View, Overlays: Rulers (pixels or per cent) and Own guides, which are dragged out of the rulers, have a colour, can be locked and are snapped to; Gang playheads moves the playheads of source and timeline together; Timecode window. Surround of the viewer: black, dim, 10 %, 18 % or checker. Stop on a dropped frame is in Settings, Playback.

## Macros

Record macro (menu Pounce, Macros) keeps the commands that you use, Run macro 1 to 9 run them again and can be given keys. `macro` lists, edits, exports and imports them and gives them parameters.

## Assembling by machine

Assemble (a panel) makes a first cut of the footage, to music or to a narration, from what it measures in the pictures and the sound, and says why it chose each shot. It is a proposal; everything in it is an ordinary clip, and the next best shots are kept beside it as takes.

Next: [Effects](effects.md).
