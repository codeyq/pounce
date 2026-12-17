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

macOS uses `F11` for Show Desktop unless that is turned off in System Settings › Keyboard › Keyboard Shortcuts › Mission Control.

Only the picture, or only the sound, of a source: Insert, Overwrite, Append and Place on top with `⌃` (picture) or `⌃⌥` (sound) added to their keys. They also stand in the menu of a recording in the Pool, under Place.

When four marks do not agree, Pounce asks beside the pointer: fit with a speed, or which of the four marks is left out.

Where it lands: on the target tracks, which are the ones whose number in the header is bright. Press the number, or `⌃1` to `⌃8` for V1 to V8 and `⌃⌥1` to `⌃⌥8` for A1 to A8. The small plate beside it (`V`, `A1–2`) says which stream of the source lands there; drag the plate to another track to change that.

By dragging from the Pool or the Finder: the upper third of a track inserts, below it overwrites, above all tracks a new one is made. Hold `⇧N` while dragging to bring the picture alone onto a video track, or the sound alone onto an audio track. Dropping on the picture offers the seven ways as plates.

**By timecode.** Place at timecode (menu Clip, Place) lays the source over what was recorded at the same time, on the first free track above. With Paint over the timeline (menu View, Overlays) a drag in the source viewer lays over the timeline what it passes over. Synced angles (the same menu) shows, beside each other, every recording that was running at the moment of the playhead; a press lays that one over the timeline, and over a clip that is slower, faster or backwards it goes as that clip does. They play with it; where this Mac does not keep up they show fewer pictures a second, and say so.

**Close-up** (menu Clip) lays the shot under the playhead once more above itself, closer and framed on the largest face, to the end of the shot. Without a face it is refused; a place in the picture can be given by command.

**Finish talking head** (menu Timeline) finishes the recording of somebody who speaks on the timeline: it is transcribed, if it was not yet; filler words and long pauses go, subtitles come, every other shot comes closer, transitions and titles that move are heard, and the loudness is right. One undo takes all of it back.

**Punch in** (menu Timeline) is for somebody who speaks: every other shot of the same recording comes closer, around the face, so that jump cuts look meant. Shots longer than eight seconds are cut first where a sentence begins, if there are subtitles or a transcript. With several clips selected it works on those, else on the lowest track with recordings.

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

## Gapless storyline

Gapless storyline (menu of the timeline, or View, Toggles) makes the first video track a storyline without gaps. The other mode, Tracks, is as described above; nothing moves when you change between them.

- What you remove or trim closes by itself. A clip that is pulled along the storyline goes between two others.
- Clips on other tracks are connected to the picture below them, with a line, and go where it goes. Markers, subtitles and levels go along too.
- What would cover another clip goes to the next free track.
- Connect to storyline (menu Clip) connects the chosen clips to the picture below them anew.
- A compound clip in the storyline whose inside gets shorter ends with what it shows, at any speed and at any depth; what follows moves up. The same when the work of two people is merged.

A timeline whose first track has gaps is changed after they are closed (Close all gaps); the message names them. Lifting a clip out of the storyline is refused, because it would leave a gap.

## Multicam and sync

- **External sound**: select pictures and sound files in the Pool, then Sync external sound. Pounce compares the sound and, where that says nothing, the timecode. A list says for each what was found, how far it lies off, and how sure that is; another way (timecode, in points, out points, markers, beginnings, by hand) can be chosen there.
- **Multicam clips**: select the recordings, then Make multicam clip; or Group into multicam clips, which finds which recordings belong together.
- **Cutting**: select the multicam clip and switch Beside on (`⌥9`): the viewer shows the angles. `1` to `9` cut to an angle, also while it plays; cuts made during one playback are one step of undo. The clip's menu switches an angle without a cut. Above the angles you choose how many are shown at a time (2, 4, 9, 16, 25 or all), turn the pages, and show them on the whole display (`⎋` goes back).
- **What is heard** is in the Inspector: one angle, the angle that is seen, all of them mixed, every track that an angle recorded on a track of its own, or all its channels as one sound.
- Sound follows angle, Grade replaces the angle's, Cut by voice (shows who speaks, by the levels and by the mouths in the pictures; of a picture with no face or several the sound alone decides, and that is said), Synchronise angles again, Flatten multicam (the recordings instead of the multicam clip) are in the clip's menu.
- Align clips brings clips that are already on the timeline into sync.
- **Split multicam at gaps** makes a multicam timeline of every stretch of a day that was recorded without a pause; the first one stays. **Make multicam of timeline** makes one of a timeline or of compound clips: every video track becomes an angle.
- **Import switcher recording…** (menu File) takes the folder that a live switcher recorded: its inputs become the angles of a multicam clip, cut as a list in the folder says (EDL, OpenTimelineIO, FCPXML or XML). Without a list the first input is shown. **Link camera originals…** finds the recordings of the cameras' own cards for each angle by timecode and picture; Show camera originals changes between them and those of the switcher.
- **Replays**: Mark for replay marks the moment under the playhead on the clock of the cameras, also while their files are still being written. Build replays makes slow-motion clips of every angle of what is marked, at the end of the timeline Replays. Choose a movie with transparency in the Pool first, and it lies over each cut; without one the pictures push each other.

Cut by voice is a first version: look at its cuts.

## Compound clips and takes

`⌃G` makes a compound clip of the selected clips, `⌃⇧G` takes it apart. The result looks and sounds the same; what cannot is refused with the reasons, and Make compound clip that looks or sounds different does it all the same. A double press opens the timeline inside as a tab; `⎋` goes back up.

A timeline can be placed on another one like a clip. With Placed as its clips on (Inspector of the timeline) its clips are placed instead.

Stack timelines (menu View) shows a second timeline above the one that is edited, and in the source viewer. A press looks at a place of it, a double press marks a clip, `I` and `O` mark a range; Insert, Overwrite and the other placing commands bring the marked clips down with their grades, effects and levels. The name at its top chooses another timeline. Open in source viewer shows the timeline that is selected in the Pool without the second pane.

A take is another source for the same place: select media in the Pool and a clip, then Add as take; Next take and Previous take change it, with the grade and the effects kept; Finalise takes keeps the one in use.

## Speed

- `⌘R` opens the speed of the clip: per cent, or the frames of the source that are shown in a second.
- A speed at which the pictures of a clip are held unevenly (one frame and two by turns, as a time-lapse at 69 %) is seen as a stutter. The command `speed` says so in its answer, with the even speeds beside it; Frame blend or Optical flow makes frames between them.
- Reverse, Freeze frame (`⌥F`), Fill the gap.
- **Freeze and introduce** (menu Clip): the picture at the playhead stands still for two and a half seconds and comes slowly closer. Whoever is in it keeps their colour, all else turns grey, and a name with a line under it comes where there is room. The words are chosen then: type who it is. Music goes on; a shutter is heard, on a track of its own.
- **Ramps**: Slow start, Slow end, Speed up, Flash in, Flash out, Bullet time, Hero, Montage. The speed lane on the clip has boundaries that can be dragged; `⌥`-press on it makes a new one. The speed of each stretch can be typed in the Inspector under Speed.
- **Speed to the beat** (menu Clip): the chosen pictures go slow on a beat of the music and fast towards the next one. They keep their place and length, and begin and end with the same pictures. The beat is that of the longest clip of sound alone on the timeline.
- **Zoom to the beat** and **Shake to the beat** (menu Clip): on the beats of the music the chosen pictures come closer for a moment, or shake, and go back; between the beats they are as they were. Where the beats come fast, every second or fourth one is taken. Clips that already move (zoom or position with keyframes) are left as they are, and so are, for Shake, clips that orient along the path. Shake makes the picture a little larger all the time, about the middle of what is seen, so that no edge comes into the frame that was not there before.
- **Dolly zoom** (menu Clip): record while the camera goes towards somebody or away from them. Pounce finds them and gives the clip keyframes for zoom and position, so that they stay as large as they are and what is behind them seems to come or go.
- **Zoom in on screen recording** (menu Clip): in a recording of a screen the picture comes closer to where somebody types, points or opens something, goes on to the next place, and away when nothing happens or the page changes. It goes by what changes in the picture, so any screen recording will do. What it makes are keyframes of zoom and position.
- **Text behind subject** (menu Clip): large words lie behind whoever or whatever is in the picture at the playhead. Pounce puts the words on one track and a copy of the clip on the track above, of which only the subject is seen. Type your own words; move and style them like any title.
- **Cut out subject** (menu Clip): nothing is seen of a clip but who or what is in it. Over another picture it is cut out where it lies: lay two takes of one camera that stands still over each other, cut out the upper one, and the same person is seen twice. With nothing below, a copy on the track above is cut out, and what you put between the two is behind the subject. Hair and fast movement may show at the edges. **Make sticker** does the same and adds a white edge and a shadow.
- **3D photo** (menu Clip) gives photos on the timeline depth: who or what is in front is cut out onto the track above, the hole behind it is filled in, and the front comes nearer faster than the rest. Both layers are ordinary clips.
- **Between frames**: Nearest frame, Frame blend, Optical flow or Machine learning, in the Inspector under Speed (Frame interpolation). Machine learning uses the frame processor of macOS where only one of the two frames shows something, and optical flow for the rest; where macOS has none, and while playing, it is optical flow.
- **Upscale**, in the Inspector of a clip: 2x, 3x or 4x the pixels, with sharpness and noise reduction. Model of macOS uses the model that macOS has on this Mac (nothing is downloaded); without it, and while playing, Pounce enlarges the picture itself.
- Recordings of a high frame rate: Play frame by frame plays every recorded frame of the media item as one frame of the timeline.

Jump cut leaves out frames at the markers of a clip, Rewind plays it back and on again, Boomerang runs it back at its own speed and plays it again. In the Keyframes panel the curve of a ramp has handles, Free curve smooths a point, and a second lane shows the speed in per cent.

## Aligning pictures

Align (menu Clip, or the menu of a clip) puts pictures, titles and shapes at the left, right, upper or lower edge or in the middle, by what is seen of them, also behind Lens distortion and Corner pin. One goes to the frame, or to the safe area while the viewer shows it; of several, the one that was pressed last stays. Distribute across and Distribute up and down make equal gaps between three or more.

## Transitions and fades

- `⌘T` puts the default transition on the selected edit, else on the nearest one. `⇧⌘T` goes from cut to dissolve to smooth cut and back.
- All kinds are in the Browser under Transitions: dissolves, wipes, motion, stylised, light, and the audio crossfade. An image wipe is driven by the brightness of a picture or a film. Hover to see one on your cut; double-press or drag to use it.
- Drag an end of a transition for its length, its middle for its place on the cut. Centre on the cut, start at the cut and end at the cut are commands.
- **Too little media**: a transition needs media beyond the cut. Hatching marks where there is too little; by default the edge frame is held. Fit transition to spare media, Trim clips for spare media and Select transitions with too little media mend it.
- **Wipe by what passes**: for a transition after a recording in which something passes through the frame. Where it has passed, the next clip is seen. The project must be saved: the picture that drives the wipe is kept in `Wipes` beside it.
- **Transitions of your own**: compositions with two inputs ([Compositions](compositions.md#templates)) and plug-ins ([Effects](effects.md#plug-ins)) stand in the Browser under Transitions. Their values are in the Inspector. A composition is fitted into whatever length the transition has.
- **Fades**: drag the corner at the upper end of a clip; drag the curve up or down for another shape. Fade in and Fade out are commands.

A fade has the value of its curve at the middle of each frame: the first and the last frame are never completely black.

## Titles

- `⌃T` makes a title at the playhead; type in the viewer; `⎋` ends typing.
- The Browser has ready looks under Titles: basic, lower thirds, chapters, social, credits, information.
- In the Inspector: font with its weights and axes, size, tracking, line height, width, vertical text, fill with gradients, three strokes, shadow, glow, bevel, box; animation in, out and while it stands, by line, word or letter. Parts of a text can look different.
- Chinese and Japanese: vertical writing, emphasis dots, pinyin and furigana over the characters. Readings are worked out: proofread them.
- Titles keep clear of subtitles and inside the safe area as long as you do not place them yourself.
- The style of subtitles: press the header of their track. Font, size, colour, box and the rest in the Inspector are those of all its subtitles, also of new ones; what you set for one subtitle stays its own.
- A text frame: with a height under Layout the text stands in a box and is aligned to its sides; what does not fit can become smaller.
- A picture between letters: choose it in the Pool, then Insert picture in title. It stands where the caret is or was last.
- **Shapes and callouts**: rectangle, ellipse, polygon, star, line and arrow, drawn arrows and circles, highlight box, counter and progress bar stand under Generators, the magnifier under Effects. Callouts come and leave by themselves, however long the clip is.
- **Flight data** (menu Clip) of a drone: height, speed, distance and the route lie over its picture and change with it, also where the speed of the clip is changed. They come from the `.SRT` file that a DJI drone writes beside the recording when Video Subtitles are on in its app; keep the two files together. Distance is what was flown since the clip begins. The numbers, their colour and that of the dot are in the inspector.
- **Add audio spectrum** (menu Timeline): bars over the picture that move with the sound, of the chosen clip or of the whole film. Style (bars, mirrored, wave, ring), colours, size and place are in the Inspector. After the sound was changed, choose the spectrum and use the command again.
- **Palette of the picture** takes the main colours at the playhead and puts them over the picture as a generator that can be changed.
- **Attach to picture** (menu Clip, Titles and templates): the title goes with what lies under it at the playhead, turns and grows with it; Detach leaves it where it is.
- **Templates**: Save as template (menu Clip, Titles and templates) keeps a title or a composition, with its effects, fades and grade, in the Browser under Titles; what cannot come along is said. Saving one that was made of a template makes its next version; Update to newest template brings other compositions made of it to it (titles, effects and transitions stay as they were made). Save template to a file and Import template for other Macs. Delete takes a chosen template out of the Browser, `⌘Z` brings it back. Publish parameter offers a parameter of a node of a [composition](compositions.md) in the Inspector of every clip of it. Places for media are filled in the Inspector under Media zones. Templates that are effects or transitions: [Compositions](compositions.md#templates).
- **3D titles**: the section 3D of a title makes bodies of its letters: extrusion depth, bevel, a colour, a roughness and a share of metal for the front, the sides, the bevel and the back, rotation, a camera with a field of view and depth of field, a light with soft shadows, and a shadow on a wall behind. Units that are animated one by one can turn in space and go farther away. The shadow of flat letters works too; strokes, boxes, glow and gradients belong to flat letters and are not drawn then. The titles Solid and Solid Gold are made so; `title op=add type=text3d` makes one.
- **Watermark and burn-ins**: Add watermark puts the picture that is chosen in the Pool, or a text, over the marked range or all of the timeline; Without the timeline's watermark in the settings of a render leaves it out. Burn-ins are texts with words in braces such as `{timecode}` or `{clip}` in the files of a render.

Known: in Japanese titles a Latin word with digits may break in its middle; set the line break by hand.

### Titles from a table

1. Choose Titles from table (menu Clip, Titles and templates) and a CSV or TSV file. Its first line names the columns.
2. Look is the style of the titles; it is seen at the playhead while it is lit. Text may have columns in braces: `{Name}, {Role}`. Begins at and Length are columns, or the titles stand one after the other from the playhead, 5 s each. Named by is the column by which a row is found again; without one it is the number of the row.
3. Press Add … titles. Every row becomes a title, all of them are one step. Each goes to a track that has room for it. A command that names a track is refused when one of them has no room there.

Update titles from data reads the table again: every title gets the words of its row, also where you had typed others; look and place stay. What is not found again stays and is named. Where the table lies somewhere else now, press Choose table… in the section Data of the Inspector. Release titles from data lets titles be as they are. Save tables as UTF-8 if you can. Other encodings are found by what the text would be, and a table of a word or two can be taken for another language: Text encoding in the window of the table, or in the section Data of the Inspector, says what it is.

Titles from clip names puts the name of each chosen clip over it; updated, a title says what is known of its clip for as long as it lies over it. By command the text can be anything that is known of the footage, and any parameter of a title can come from a column:

```sh
pounce call title '{"op":"from_clips","clips":["track:V1"],"mapping":{"text":"{scene} {take}"}}' -p film.pounce
pounce call title '{"op":"from_csv","path":"names.csv","preset":"lower_third","key":"Name","mapping":{"text":"{Name}\n{Role}","at":"In","color":"Colour"}}' -p film.pounce
```

### Fonts and spelling

- **Fonts** (menu Clip, Titles and templates, with titles chosen) shows the families of this Mac, each with the first line of the title; a lit one is seen in the viewer. The star keeps favourites for this Mac. The tick says which fonts may be used in this project; without a tick all may. A title in another font, or in one that is not installed, is named by Check spelling.
- **Check spelling** looks up titles, subtitles and the texts of compositions and animations in the dictionaries of macOS, in the languages that you read; a word of one of them is right. Replace with has what may be meant; It is right keeps a word with the project. Web addresses, names with @ or #, words with digits and words in braces are left out. Chinese, Japanese, Korean and Thai have no spelling to check and are named as not checked. Grammar is not checked.

### Lottie animations

`.json` and `.lottie` files are imported like other media and are clips with transparency, as sharp as they are large; speed, reverse and freeze work as with every clip. Under Animation the Inspector has their texts and colours: what is set there is of the chosen clips alone, As in the file takes it back.

Expressions, effects, layer styles, animated letters, texts on a path, merged paths, zig-zag, offset and twist, turns in space and cameras are not drawn; the Inspector says which of them a file has. Sound in an animation is not played. Pictures are read from the file itself, its archive and its folder, never from the network.

### HTML graphics (OGraf)

A graphic of an OGraf template (a folder with a `.ograf.json` manifest) is placed with `title op=add template=<its folder>`. Its fields are rows of the clip in the Inspector, with keyframes; its actions (play, stop and its own) happen at times of the clip. A folder with several manifests has several graphics: name the manifest. Pounce keeps a copy of the template on this Mac; archives and packages of the project and jobs for other Macs hold it, and it comes along where they are opened, merged or rendered.

A frame is the same every time and on every Mac: it is made of the fields, the actions and the time in the clip. The clock that a graphic reads begins at 1 January 2026, 00:00 UTC, with the clip; its language is English (US); nothing that its page keeps lasts until the next frame.

Every frame is drawn from the template at the time of that frame: the page's clock (`Date`, `performance.now`, timers) is that time, and chance (`Math.random`, `crypto.getRandomValues`, `crypto.randomUUID`) begins the same at every frame, so a frame is the same each time it is drawn. Pages reach no network and read no file but those of the template.

## Subtitles and transcripts

**Subtitles** lie on tracks of their own (S1). Add subtitle makes one at the playhead. Import subtitles reads SRT, VTT, ASS, TTML, DFXP, iTT, IMSC, EBU-TT, SBV, LRC, SCC and EBU STL; Save subtitles writes them, in the format of the name; the encoding of the text is found, and the Inspector says which one and how sure. Looks for a whole track: Plain, Highlighted words, Karaoke, Field behind words, Popping words, Word by word, Boxed. Split, merge, snap to cuts or to speech, two languages one above the other, Fix subtitles (too long, too fast, gaps) are commands. The Index finds and replaces, and checks the spelling.

- Link subtitles to clips ties each to the clip that says it: it moves with it, loses what it says in time that closes, and takes another speed along. Linked subtitles limit no edit of pictures and sounds.
- **Dub subtitles** (menu Timeline) says the subtitles of the last subtitle track with a voice of this Mac, each when it is shown, as one recording on a new audio track; the other sound goes down while it speaks. What does not fit into the time of its subtitle is said a little faster, and else ends where the next one begins. Ask the assistant to translate subtitles first, and the new language is spoken. The voices are those of macOS (System Settings › Accessibility › Spoken Content adds more).
- Subtitles to titles makes titles of them that look the same; Titles to subtitles the other way. A timeline that is placed on another one shows its subtitles.

**Transcripts** are made on the Mac by the speech recognition of macOS. Nothing is sent anywhere.

1. Select media items and run Transcribe. The first time a question appears in the window: press Allow, and macOS asks once more. The same question appears when an agent or the assistant needs a transcript.
2. The language is found out: Pounce listens to a few short pieces of the recording in the languages that are on the Mac. The Transcript panel shows which one was taken; Use, beside it, listens again in another. If two languages are spoken, Pounce says so and writes everything down in the one that is heard more.
3. The language must be on the Mac: System Settings, Keyboard, Dictation, Edit beside Languages. If it is missing, or the recording sounds like none that is there, Pounce says which one is needed and opens System Settings for you. macOS downloads the language, and Pounce goes on by itself.
4. Tell speakers apart separates the voices. If a recording gives no words, Pounce says whether nobody speaks in it or nothing was understood in that language.
5. Correct words in place, or Save transcript, correct the text file (TXT, CSV or SRT) and Import corrected transcript: what stayed keeps its times.
6. Edit by words: select words and remove them, and the picture and sound go too. Where macOS gives several words as one, their times are estimated; the panel then says “about”, and it is worth listening to the cut. Remove fillers (um, uh, 嗯), Shorten pauses, Mark found words, Build rough cut.
7. Subtitles from speech makes subtitles of what the timeline says.
8. **Align script…** (menu File, Media items) reads a script (Fountain, Final Draft or text) and looks for its lines in the transcripts. It makes a timeline in the order of the script, with the take that fits each line best; the other takes lie above it, switched off.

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
- **Keyframes as a table**: a row for each moment, a column for each parameter; a cell that is typed sets its keyframe, a double-click puts the default there. A cell takes what every number takes (sums, `+=5`, the unit); a value out of range stays in the cell with the range that is. Reverse keyframes plays what lies between the selected ones backwards.
- **Keyframes go with** (Inspector of a clip) says what its keyframes do when it is trimmed or gets another speed: they stay on what they were set on (Stay on content), as far from its edges (Edges), or on the same part of it (Stretch). Those that come to lie outside are kept.
- Pan and zoom (Push in, Pull out, Pan left and so on) makes a move of two ends; Pan and zoom rectangles shows them in the picture.

### Expressions

An expression makes the value of a parameter out of time, other parameters and sound.

- Type `=` and a formula into a number: `=50 + 20 * sin(time * 2)`. Or choose Expression in the menu of a parameter, or drag its link glyph onto the parameter that it is to follow.
- The section Expressions of the Inspector has the text and the value at the playhead. A formula that is refused stays in the field with the reason, and what was there before goes on. Remove expression gives the parameter its own value back.
- In the Keyframes panel the row and the curve show what the formula makes.

| In a formula | What it is |
|---|---|
| `value` | The parameter's own value, with its keyframes |
| `time`, `frame`, `elapsed`, `duration`, `fps`, `width`, `height` | When and where |
| `@clip:12.opacity`, `@this.zoom`, `@clip:12.position.x` | Another parameter |
| `at(@clip:12.position, time - 0.5)` | The same at another time |
| `@A1.level`, `@clip.level`, `@timeline.beat` | What is heard of a track, the clip or the timeline: `level` (0 to 1), `db`, `beat` (seconds since the last one), `beats`, `bar` |
| `@midi:4.velocity` | Notes of a MIDI file: `velocity`, `gate`, `note`, `since` |
| `noise(time, 3)`, `random(frame, 3)` | Numbers by chance; the last one is the seed |

`pounce call link '{"op":"help"}'` lists the whole language. A formula has the same value in every render: what is random has a seed, and nothing is read from the clock, the disk or the network. Circles are refused with their names. Sound is measured once; where that has not been done, Measure sound stands below the formula.

### Modifiers

Add modifier, below the text of an expression, changes the value; several work one after the other. While a kind is lit it is seen at the playhead.

| Modifier | What it does |
|---|---|
| Shake | Goes to a new place around the value, so many times a second |
| Perturb | Wanders around the value in waves of several sizes |
| Random | Holds a new value every so many seconds |
| Follow | Does what another parameter did some time ago, smoothed if you like |
| Stretch | Plays the animation before it at another speed, from a moment on |
| Audio | Adds as much as is heard of a clip, a track or the timeline |
| Beat | Adds on every beat of what is heard, or of a tempo, and goes back |
| MIDI | Adds what the notes or controllers of a MIDI file do; the file is read into the project |

```sh
pounce call keyframe '{"op":"modifier","target":"clip:8","param":"position","type":"shake","params":{"amount":6,"speed":5,"seed":2}}' -p film.pounce
pounce call keyframe '{"op":"expression","target":"clip:8","param":"opacity","expr":"100 - 60 * @A1.level"}' -p film.pounce
```

Known: levels are those of the clips with their volume, fades and faders, before effects and buses; a compound clip has levels and no beats. Parameters of sound cannot have expressions.

## Markers, flags, history

`M` sets a marker, `⇧M` and `⌥M` go to the next and the previous. A marker has a name, a note, a colour and a length; a double press opens its note, `↩` its name. As a chapter it goes into the movie. **Add chapter bar** (menu Timeline) lays a bar along the lower edge of the picture that says how far the film is, with the names of its chapters; after chapters were changed, use it again. Clip markers stay on the content of a clip. Flags (16 colours) and labels tell clips and media apart. Markers go with a ripple unless Ripple markers (menu Timeline) is off.

**Annotations.** Draw arrow, line, ellipse, rectangle or freehand (menu Mark, Annotate) draws on the picture of a marker, with colour and width. Annotations (menu View, Overlays) hides them. They are never part of the film; Burn in annotations in a job draws them into that file.

**Comparing.** Index, Compare lists what is different between this timeline and another one, a snapshot or a restore point: added, removed, moved, trimmed, other track, changed, and tracks, markers, mix and settings. Press a row to go there. Take over makes one thing here as it is in the other, Take all over everything.

```sh
pounce call timeline_compare '{"a":"timeline:1","b":"timeline:2"}' -p film.pounce
pounce call timeline '{"op":"merge","timeline":"timeline:1","from":"timeline:2","dry_run":true}' -p film.pounce
```

**Pace.** Mark the pace (Settings, Timeline) marks shots that are longer or shorter than the limits there, jump cuts and shots that repeat; the Index can show only these. `qc` with `pace` gives the list.

`⌘Z` and `⇧⌘Z` undo and redo. The History panel (`⌥⌘9`) lists all steps and goes to any of them. Project versions brings back restore points and backups; Timeline backups are kept about every ten minutes while a timeline changes; states with names can be kept in the project (snapshots, in History), brought back and compared, and `snapshot` with `branch` makes a project file of one.

## Playing what is slow

What costs more than the Mac can draw while it plays is drawn ahead, or made into a movie. Proxies are in [Media](media.md).

### The cache

The list behind the cache, at the lower right of the window, has the render cache: Off, Smart (what cannot be drawn as fast as it plays, and marked ranges) or Marked ranges. It draws while nobody plays or records; a line over the ruler shows which frames are there. Pictures whose clips, effects or settings have changed are not shown. A run of numbered pictures (a time-lapse, plates) is kept picture by picture: one that is painted over is drawn again.

- **Cache range** and **Do not cache range** (menu Playback) mark in to out, or where the selected clips, effects, nodes or tracks are.
- **Cache alone** (menu Playback) keeps the picture of the selected clip, effect, node of a clip's grade or video track by itself. What comes after it can be changed and plays on the kept picture: the effects and nodes behind it, the clips beside it, the tracks above. Under Parts the list says how many of its pictures are there; the cross, or Do not cache alone, lets it go. It works in Smart and Marked ranges. Nodes of groups and of the timeline, nodes of a clip with effects behind them (cache the effect or the clip), adjustment clips, and effects that look at what lies behind them or at other times cannot be kept alone: cache their range.
- **Written as**: Half float is bit for bit what rendering gives. 10 bit and 8 bit are smaller and at most half a step of that off. Renders of the queue take only pictures of half float from the cache, and no parts.
- Clear pictures throws all of it away. Location and size of the cache are in Settings, Cache and saving. How large pictures are kept, and for how many days when they are not used, is set by command (`scale`, `days`).

```sh
pounce call cache '{"op":"keep","of":["node:8/1","track:V2"]}' -p film.pounce
pounce call cache '{"op":"set","mode":"manual","format":"10_bit"}'
```

### Render in place

Render in place (menu Clip) puts a ProRes movie of a clip in its place, in the folder `Render in Place` beside the project; the project must have been saved.

- In the movie are the effects, the grade, stabilisation, transform and speed. Opacity, blend mode, fades and transitions stay on the clip.
- Settings, Timeline have the codec (ProRes 422 LT, 422, 422 HQ, 4444, 4444 XQ) and the handles: frames before and behind the clip, as far as there is material and never less than its transitions need. Only 4444 and 4444 XQ keep transparency; a clip that does not fill the frame is refused in the others.
- It begins at once. Whether the clip fills the frame in every picture is looked at while it renders; where it does not, the movie is stopped and the reason is said.
- The movie takes the place of the clip when it looks as the clip does now; otherwise the clip stays and the reason is said.
- Revert to original brings the clip back as it was, at the place and length that the movie has now. The movie stays on the disk.

A movie of a render in place is a picture of the output of the timeline: light above 109 % of the video range is cut off, and a later change of the output does not reach it.

## Options of the timeline and the viewer

- Settings, Timeline: the playhead stays in the middle, the selection follows it, zooming about the pointer or the playhead, scrolling along and across or one way at a time, a shadow of the playhead.
- `⇧S` switches skimming on; held, it skims as long as it is held.
- Menu View, Overlays: Rulers (pixels or per cent) and Own guides, which are dragged out of the rulers, have a colour, can be locked and are snapped to; Gang playheads moves the playheads of source and timeline together; Timecode window. Surround of the viewer: black, dim, 10 %, 18 % or checker. Stop on a dropped frame is in Settings, Playback.

## Macros

Record macro (menu Pounce, Macros) keeps the commands that you use, Run macro 1 to 9 run them again and can be given keys. A macro is for the clips that it was recorded on: where others are chosen, the notice says which clips it changed. `macro` lists, edits, saves to files and imports them and gives them parameters. When nobody knows who made a macro (it is from an older version, or the agent that made it was removed) and it does more than edit, you are shown what it does and asked once whether it is yours.

## Assembling by machine

Assemble (a panel) makes a first cut of the footage, to music or to a narration, from what it measures in the pictures and the sound, and says why it chose each shot. It is a proposal; everything in it is an ordinary clip, and the next best shots are kept beside it as takes.

**Film from text…** (menu Timeline) makes a whole film of a text. Type or paste it into Voices in the Inspector, choose a voice if you like, and press **Make a film**: a voice of this Mac says it, recordings and photos of the project that show what is said lie over it, with captions, music that is made for it and the right loudness. An empty line is a longer pause. Everything in it is an ordinary clip; one undo takes it all away. Better voices than those that macOS comes with can be downloaded in System Settings, Accessibility, Spoken Content.

Photos can be in it too: select them in the pool with the footage, or switch on **Photos** where nothing is selected. They fill the frame and move slowly, towards what one looks at first. On the Photo page, **Make film of photos** in the menu of a photo makes one of the photos you chose, or of the whole album.

Next: [Effects](effects.md).
