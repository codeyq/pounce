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

**What follows a ripple.** Everything that begins behind the edit on tracks with sync lock moves by the same amount. A clip that lies across the edit on another track, such as music, is never cut; the track that did not follow is named.

**Gaps** are things too: press one to select it. Close gap, Close all gaps, Insert gap, Fill gap, Fill gap with speed, and `⌘C` `⌘V` for its length.

Sound can be moved by less than a frame: Sound a tenth of a frame earlier and later, and the same for its content and its ends. Sound onto frames puts it back.

## Multicam and sync

- **External sound**: select pictures and sound files in the Pool, then Sync external sound. Pounce compares the sound and, where that says nothing, the timecode. A list says for each what was found, how far it lies off, and how sure that is; another way (timecode, in points, out points, markers, beginnings, by hand) can be chosen there.
- **Multicam clips**: select the recordings, then Make multicam clip; or Group into multicam clips, which finds which recordings belong together.
- **Cutting**: select the multicam clip and switch Beside on (`⌥9`): the viewer shows the angles. `1` to `9` cut to an angle, also while it plays; cuts made during one playback are one step of undo. The clip's menu switches an angle without a cut.
- Sound follows angle, Grade replaces the angle's, Cut by voice (shows who speaks, by the levels), Synchronise angles again, Flatten multicam (the recordings instead of the multicam clip) are in the clip's menu.
- Align clips brings clips that are already on the timeline into sync.

Cut by voice is a first version: look at its cuts.

## Compound clips and takes

`⌃G` makes a compound clip of the selected clips, `⌃⇧G` takes it apart. The result looks and sounds the same; what cannot is refused with the reasons, and Make compound clip that looks or sounds different does it all the same. A double press opens the timeline inside as a tab; `⎋` goes back up.

A take is another source for the same place: select media in the Pool and a clip, then Add as take; Next take and Previous take change it, with the grade and the effects kept; Finalise takes keeps the one in use.

## Speed

- `⌘R` opens the speed of the clip: per cent, or the frames of the source that are shown in a second.
- Reverse, Freeze frame (`⌥F`), Fill the gap.
- **Ramps**: Slow start, Slow end, Speed up, Flash in, Flash out, Bullet time, Hero, Montage. The speed lane on the clip has boundaries that can be dragged; `⌥`-press on it makes a new one.
- **Between frames**: Nearest frame, Frame blend or Optical flow, in the Inspector under Speed (Frame interpolation).
- Recordings of a high frame rate: Play frame by frame plays every recorded frame of the media item as one frame of the timeline.

Known: after splitting at scenes, clips that run backwards or have a ramp are cut at wrong times; split first. Ease in, Ease out and Ease both write the same curve at a point of a ramp.

## Transitions and fades

- `⌘T` puts the default transition on the selected edit, else on the nearest one. `⇧⌘T` goes from cut to dissolve to smooth cut and back.
- All kinds are in the Browser under Transitions: dissolves, wipes, motion, stylised, light, and the audio crossfade. Hover to see one on your cut; double-press or drag to use it.
- Drag an end of a transition for its length, its middle for its place on the cut. Centre on the cut, start at the cut and end at the cut are commands.
- **Too little media**: a transition needs media beyond the cut. Hatching marks where there is too little; by default the edge frame is held. Fit transition to spare media, Trim clips for spare media and Select transitions with too little media mend it.
- **Fades**: drag the corner at the upper end of a clip; drag the curve up or down for another shape. Fade in and Fade out are commands.

A fade has the value of its curve at the middle of each frame: the first and the last frame are never completely black.

## Titles

- `⌃T` makes a title at the playhead; type in the viewer; `⎋` ends typing.
- The Browser has ready looks under Titles: basic, lower thirds, chapters, social, credits, information.
- In the Inspector: font with its weights and axes, size, tracking, line height, width, vertical text, fill with gradients, three strokes, shadow, glow, bevel, box; animation in, out and while it stands, by line, word or letter. Parts of a text can look different.
- Chinese and Japanese: vertical writing, emphasis dots, pinyin and furigana over the characters. Readings are worked out: proofread them.
- Titles keep clear of subtitles and inside the safe area as long as you do not place them yourself.
- **Watermark and burn-ins**: a text or picture over a range, and texts with words in braces such as `{timecode}` or `{clip}` in the files of a render.

Known: in Japanese titles a Latin word with digits may break in its middle; set the line break by hand.

## Subtitles and transcripts

**Subtitles** lie on tracks of their own (S1). Add subtitle makes one at the playhead. Import subtitles reads SRT, VTT, ASS, TTML, iTT, SBV, LRC and EBU STL; the encoding of the text is found, and the Inspector says which one and how sure. Looks for a whole track: Plain, Highlighted words, Karaoke, Field behind words, Popping words, Word by word, Boxed. Split, merge, snap to cuts or to speech, two languages one above the other, Fix subtitles (too long, too fast, gaps) are commands. The Index finds and replaces, and checks the spelling.

**Transcripts** are made on the Mac by the speech recognition of macOS. Nothing is sent anywhere.

1. Open the Browser's view Transcript and press Allow. macOS asks once.
2. The language must be on the Mac: System Settings, Keyboard, Dictation, Languages. Pounce says what is missing; it does not download anything.
3. Select media items and run Transcribe; Tell speakers apart separates the voices.
4. Correct words in place, or Save transcript, correct the text file (TXT, CSV or SRT) and Import corrected transcript: what stayed keeps its times.
5. Edit by words: select words and remove them, and the picture and sound go too. Remove fillers (um, uh, 嗯), Shorten pauses, Mark found words, Build rough cut.
6. Subtitles from speech makes subtitles of what the timeline says.

Translating subtitles needs somebody who translates: an agent, or texts that you bring. Pounce has no translator.

## Keyframes

- Press the diamond beside a value, or `A` with the parameter selected, to set a keyframe at the playhead. `⇧A` and `⌥A` go to the next and the previous one.
- `⌥K` opens the keyframe rows of a clip under it on the timeline. The Keyframes panel has a list of lanes and a graph of curves.
- Interpolation: Linear, Hold, Ease in, Ease out, Ease both, Bézier, Free curve, Motion path, Back, Bounce, Elastic, Spring. Loop keyframes, Ping-pong and Repeat onwards repeat them.
- Once a parameter has keyframes, changing it at another time sets a new one. `R` on the parameter takes all away.
- Pan and zoom (Push in, Pull out, Pan left and so on) makes a move of two ends; Pan and zoom rectangles shows them in the picture.

## Markers, flags, history

`M` sets a marker, `⇧M` and `⌥M` go to the next and the previous. A marker has a name, a note, a colour and a length; as a chapter it goes into the movie. Clip markers stay on the content of a clip. Flags (16 colours) and labels tell clips and media apart.

`⌘Z` and `⇧⌘Z` undo and redo. The History panel (`⌥⌘9`) lists all steps and goes to any of them. Project versions brings back restore points and backups; Timeline backups are kept about every ten minutes while a timeline changes; states with names can be kept in the project (snapshots) and compared.

## Assembling by machine

Assemble (a panel) makes a first cut of the footage, to music or to a narration, from what it measures in the pictures and the sound, and says why it chose each shot. It is a proposal; everything in it is an ordinary clip.

Next: [Colour](color.md).
