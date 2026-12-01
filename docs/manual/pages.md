# The pages

[中文](zh-CN/pages.md) · [Contents](index.md)

The window has five pages, one for each kind of work: Media (`⌘1`), Edit (`⌘2`), Color (`⌘3`), Audio (`⌘4`) and Deliver (`⌘5`). They show the same project, the same selection and the same playhead. `⌘0` goes back to the last page.

The footage in the pictures of this manual is generated; no camera recorded it. The names of cameras in it are those that a file of such a camera would have.

## What is the same on every page

The **top bar** says what is open: the menu with the mark, the project, the timeline, a dot while changes are newer than the file, the colour pipeline of what is selected (press it to change it), the rate, the playback resolution, the agent chip, the second display, the list of panels and the command palette.

The **bottom bar** has the pages, eleven toggles, a line of hints and the state of the machine. The hint line says what the pointer is over and what a press or a drag will do, and when a key does nothing it says why. At the right are background work, the cache, the GPU, dropped frames and free space; each opens its list.

The **toggles**, in their order: Snapping (`N`), Linked selection (`⇧N`), Skimming (`⇧S`), Loop (`⌘L`), Use proxies (`⌥⌘P`), Beside (`⌥9`), Compare (`C`), Bypass everything (`P`), Show key (`H`), Write automation, and the count of what is soloed (`S`). Nothing else stays on without being seen.

**Panels** are the Browser, the Viewer, the Inspector, the Timeline, Nodes, Scopes, Keyframes, the Mixer, Loudness, Meters, the Queue, History and Assemble. `⌥⌘1` to `⌥⌘9` show and hide nine of them on the page where you are; the others are in the list of panels in the top bar. A panel keeps its scroll and its zoom on every page. Drag the gaps between panels to change sizes; `⌥⌘0` restores the page; `` ` `` makes the panel under the pointer as large as the window.

**The command palette** (`⌘K`) finds every command by its English or Chinese name, says its key, and says why a command cannot be used now.

![The command palette](images/palette.png)

### How things are handled

- A press selects. What is selected shows its settings in the Inspector.
- A double press opens: a clip its source, a title its text, a node its first parameter, a job its file.
- A right press shows the menu of the thing, with everything that can be done to it.
- A drag moves a thing or changes a value. `⇧` while dragging is careful: a tenth of the way, on one axis, without snapping. `⌘` is stepped: from target to target, round values. `⌥` drags a copy.
- `⌫` removes, `⇧⌫` removes and closes the time, `D` switches off and on, `S` solos, `R` resets, `↩` renames or types the value, `⌘D` duplicates, `[` and `]` move by one unit, `↑` `↓` go to the one before and behind. These keys do the same to clips, nodes, windows, markers, jobs and every other thing.
- Nothing is removed while it only follows the playhead: press it first.
- `⇧⌘/` (Why) explains a value or an automatic decision.
- Numbers: drag them, or double-click and type; sums such as `1+2` are worked out. A value that is not possible stays in the field with the range that is.
- Two fingers pan, pinch or `⌘`-scroll zooms at the pointer, `Z` fits the panel under the pointer.

## Media

![The Media page](images/media.png)

- **Locations**, at the left: favourites, volumes, cameras (volumes with a folder structure of a known camera).
- **Files**: what lies in the chosen place. Files are played and skimmed without being imported. A tick marks what is in the project. Below: `Import media`, which leaves the files where they are, and `Copy and import`, which copies cards with all their companion files, reads every copy back and compares checksums (xxHash64 or MD5) and writes a list (MHL).
- **Viewer** and **Inspector** for what is selected: metadata, input colour space and the evidence for it, range, exposure, sound.
- **Pool**, at the bottom: the bins of the project, smart bins (a search that keeps itself up to date; the generators are there too) and bins by camera.

A card that Pounce has ejected may be taken out; if it is in use Pounce says what uses it.

## Edit

![The Edit page](images/edit.png)

- **Browser**, at the left, with its views as tabs: Pool, Effects, Transitions, Titles, Generators, Looks, Index (edits, markers and subtitles as a list) and Transcript (the last ones under the three dots).
- **Viewer** in the middle: the timeline, or the source when one is selected; `⌥9` (Beside) shows both. The name at its upper left says which it is.
- **Inspector** at the right, with the tabs All, Video, Audio, Nodes and Metadata. A diamond beside a value sets a keyframe.
- **Edit bar**: the commands used most, with their names, and at the right the zoom of the timeline and the height of its tracks.
- **Timeline**: subtitle tracks on top, video tracks, then audio tracks; at the left the header of each track; below, the overview of the whole timeline. **Meters** at the right.

In a track header: the track's number (bright on a target track, where placed material lands), lock, sync lock (the track follows ripples), the eye or M (shown, heard), S (solo), auto-select (the track takes part in pasting, marks and navigation), on audio tracks the button that arms recording.

## Color

![The Color page](images/color.png)

- **Shots**, at the left: one picture for every clip of the visible video tracks. Glyphs say what a shot has: a grade, a window, a tracker, a LUT, keyframes.
- **Viewer** with the overview below it.
- **Nodes**: the graph of the clip; the tabs are Clip, Timeline, Group and Composition.
- **Scopes**: choose the kind above each. The arrow shows them in a window of their own.
- **Inspector**, below, in two parts: Wheels, Log, HDR, Bars and RGB mixer at the left; Curves, Hue, Qualifier, Windows, Tracker, Detail, Key and Looks in the middle.
- **Keyframes** at the right.

[Colour](color.md) has the rest.

## Audio

![The Audio page](images/audio.png)

- **Timeline** with the same tracks as on Edit; under a track its automation lanes.
- **Viewer** and **Inspector**: of a clip, a track or a bus.
- **Mixer**: a strip for every track and bus, the main output at the right.
- **Loudness**: the target, what is measured, the history.

[Audio](audio.md) has the rest.

## Deliver

![The Deliver page](images/deliver.png)

- **Queue**: the card New job, then the jobs in their order, and `Render all`.
- **Viewer**: the picture as it will be written.
- **Inspector**: all settings of the job.
- **Timeline**: in and out may be set here.

[Deliver](deliver.md) has the rest.

## A second display

The button in the top bar, or `⌃⌘2`, opens a second window. Its layouts are Reference, Scopes, Grade, Media and Mixer. `⇧⌘F` is the cinema viewer: the picture alone, over the whole screen. Picture on another display (in the palette) shows a clean picture on a display of your choice.

Next: [Editing in depth](editing.md).
