# The pages

[中文](zh-CN/pages.md) · [Contents](index.md)

The window has six pages, one for each kind of work: Media (`⌘1`), Edit (`⌘2`), Colour (`⌘3`), Audio (`⌘4`), Deliver (`⌘5`) and Photo (`⌘6`). Two more, Quick (`⌘7`) and Comp (`⌘8`), come into the page bar when you open them once; right press the page bar to take any page out of it or put it back. All of them show the same project, the same selection and the same playhead. `⌘0` goes back to the last page.

The footage in the pictures of this manual is generated; no camera recorded it. The names of cameras in it are those that a file of such a camera would have.

## What is the same on every page

The **top bar** says what is open: the menu with the mark, the project, the timeline, a dot while changes are newer than the file, the colour pipeline of what is selected (press it to change it), the rate, the playback resolution, the agent chip, the second display, the list of panels and the command palette.

The **bottom bar** has the pages, twelve toggles, a line of hints and the state of the machine. The hint line says what the pointer is over and what a press or a drag will do, and when a key does nothing it says why. At the right are background work, the cache, the GPU, dropped frames and free space; each opens its list. While something is open to devices or other programs ([Connections](connections.md)), or timecode is followed or sent, a light says so.

The **toggles**, in their order: Snapping (`N`), Linked selection (`⇧N`), Ripple keeps sync, Skimming (`⇧S`), Loop (`⌘L`), Use proxies (`⌥⌘P`), Beside (`⌥9`), Compare (`C`), Bypass everything (`P`), Show key (`H`), Write automation, and the count of what is soloed (`S`). Nothing else stays on without being seen. On the Photo page they give way to the ways of looking at photos.

**Panels** are the Browser, the Viewer, the Inspector, the Timeline, Nodes, Scopes, Keyframes, the Mixer, Loudness, Meters, the Queue, History and Assemble. `⌥⌘1` to `⌥⌘9` show and hide nine of them on the page where you are; the others are in the list of panels in the top bar. A panel keeps its scroll and its zoom on every page. Drag the gaps between panels to change sizes; `⌥⌘0` restores the page; `` ` `` makes the panel under the pointer as large as the window.

**The command palette** (`⌘K`) finds every command by its English or Chinese name, says its key, and says why a command cannot be used now.

![The command palette](images/palette.png)

### How things are handled

- A press selects. What is selected shows its settings in the Inspector.
- A double press opens: a clip its source, a title its text, a generator, an effect and a node its first parameter, a marker its note, a track its lanes, a job its file, a keyframe (on a clip or in the lanes of a track), a point of a curve or of a window or an EQ band its value to type. It does so wherever the thing is shown: in the timeline, the Shots, the Index, the mixer and the Inspector, and `⌘↩` does the same. It never renames: `↩` does. On a control that shows a value it puts the value back.
- A right press shows the menu of the thing, with everything that can be done to it.
- A drag moves a thing or changes a value. `⇧` while dragging is careful: a tenth of the way, on one axis, without snapping. `⌘` is stepped: from target to target, round values. `⌥` drags a copy.
- `⌫` removes, `⇧⌫` removes and closes the time, `D` switches off and on, `S` solos, `R` resets, `↩` renames or types the value, `⌘D` duplicates, `[` and `]` move by one unit, `↑` `↓` go to the one before and behind. These keys do the same to clips, nodes, windows, markers, jobs and every other thing.
- Nothing is removed while it only follows the playhead: press it first.
- `⇧⌘/` (Why) explains a value or an automatic decision.
- Numbers: drag them, or click and type; sums such as `1+2` are worked out, also in times (`1:00:00+12`), and `+=12` adds to what is there. A double-click puts a value back: on the number itself or its name, a slider, a knob, a fader, a wheel, a bar, the ends of a range, a handle in the picture, the line or the fade of a clip, or the automation line of a track (where it is double-clicked). A timecode is typed after a click or a double-click. A colour opens its picker with a click. A value that is not possible stays in the field with the range that is.
- Text: in one line `↩` or a press elsewhere takes over what you typed, and `Esc` gives the old text back. In several lines (notes, expressions, scripts, the text of the prompter) `↩` makes a new line, and `⌘↩`, `Esc` and a press elsewhere all keep what you typed.
- A double press on a divider between panels, the edge of a track or a column, a zoom or size slider or the line of a comparison puts it back. `Esc` while you drag one gives back the size that it had. While a tool is on (a colour is picked, an arrow, guide lines or a mask are drawn), `Esc` first takes back what you are dragging or drawing, and the next `Esc` puts the tool away.
- What comes in by itself (a photo from a camera, a finished merge, a change that an agent makes) waits until you have finished what you are typing, dragging or choosing from a menu.
- Two fingers pan, pinch or `⌘`-scroll zooms at the pointer, `Z` fits the panel under the pointer.

### Without a pointer

Everything in the window is reached by keys when Keyboard navigation is on (System Settings, Keyboard). `Tab` and `⇧Tab` go from stop to stop; a line is drawn around what has the keyboard.

- Controls that stand together are one stop: the arrows go from one to the next, `Space` or `↩` presses, `[` and `]` change a slider, knob, fader or wheel.
- A list, a tree, the nodes, the points of a curve and the timeline are one stop each: `↑` `↓` choose in it, `⌘↑` `⌘↓` its first and last.
- `⌃↩` opens the menu of what has the keyboard, else of what is selected. `⌃M` opens the menu of the place where the pointer is, as a right click there does.
- The edges between panels and under tracks come last: the arrows go from one to the next, `[` and `]` pull.
- Nodes: `Space` on the end of a wire and then on another end connects them, `⌫` on a wire removes it.
- `⌃P` puts a cross over what has the keyboard, which does what the pointer does: the arrows move it (`⇧` by a point, `⌘` far), `Space` holds the button down while the arrows drag, `↩` clicks (twice: a double click), `⌥↩` is an `⌥`-click and `⌘↩` a `⌘`-click, which chooses one more, `⌃M` or `⌃↩` is a right click: the menu of that place opens, also where nothing is, and the keys are the menu's until it is closed (on the empty node graph it has Add node). `Esc` ends it (while `Space` is held it first takes back what is carried, as with the pointer). While you type into a field, the keys are the field's: `↩` settles what you typed. So an outline is drawn with the pen, a stroke painted, a colour picked in the picture, the handle of an ease pulled and a point set anywhere on a curve, with keys alone.
- A parameter follows another one: `⌥⌘C` copies the address of the one, `=@` and that address are typed into the other.
- Transcript: `[` and `]` carry the chosen words (of one word its paragraph) to the paragraph before or behind.
- The size of the interface is `⌥⌘=` and `⌥⌘-`; increased contrast and reduced motion follow the system or are set in the settings of the application.

## Media

![The Media page](images/media.jpg)

- **Locations**, at the left: favourites, volumes, cameras (volumes with a folder structure of a known camera).
- **Files**: what lies in the chosen place. Files are played and skimmed without being imported. A tick marks what is in the project. Below: `Import media`, which leaves the files where they are, and `Copy and import`, which copies cards with all their companion files, reads every copy back and compares checksums (xxHash64 or MD5) and writes a list (MHL). Beside them: the checksum, the ingest preset and where to copy to.
- **Viewer** and **Inspector** for what is selected: metadata, input colour space and the evidence for it, range, exposure, sound.
- **Pool**, at the bottom: the bins of the project, smart bins (a search that keeps itself up to date; the generators are there too) and bins by camera.

A card that Pounce has ejected may be taken out; if it is in use Pounce says what uses it.

[Media](media.md) has the rest.

## Edit

![The Edit page](images/edit.jpg)

- **Browser**, at the left, with its views as tabs: Pool, Effects, Transitions, Titles, Generators, Looks, Index (edits, markers, sound, comments, subtitles and tracks as lists, and Compare) and Transcript (the last ones under the three dots).
- **Viewer** in the middle: the timeline, or the source when one is selected; `⌥9` (Beside) shows both. The name at its upper left says which it is.
- **Inspector** at the right, with the tabs All, Video, Audio, Nodes and Metadata. A diamond beside a value sets a keyframe.
- **Edit bar**: the commands used most, with their names, and at the right the zoom of the timeline and the height of its tracks.
- **Timeline**: subtitle tracks on top, video tracks, then audio tracks; at the left the header of each track; below, the overview of the whole timeline. **Meters** at the right.

In a track header: the track's number (bright on a target track, where placed material lands), lock, sync lock (the track follows ripples), the eye or M (shown, heard), S (solo), auto-select (the track takes part in pasting, marks and navigation), on audio tracks the button that arms recording.

## Quick

For cutting fast: the Browser is wide at the left, the picture large beside it, and the whole timeline below with the edit bar. Nothing else is in the way; the Inspector and other panels come in when you ask for them.

## Comp

For compositions: the picture on top; below it the graph of the composition under the playhead, and beside the graph its keyframes; the Inspector at the right shows the node that you chose. A clip without a composition offers to make one.

## Colour

![The Colour page](images/color.jpg)

- **Shots**, at the left: one picture for every clip of the visible video tracks. Glyphs say what a shot has: a grade, a window, a tracker, a LUT, keyframes.
- **Viewer** with the overview below it.
- **Nodes**: the graph of the clip; the tabs are Clip, Timeline, Group and Composition.
- **Scopes**: choose the kind above each. The arrow shows them in a window of their own.
- **Inspector**, below, in two parts: Wheels, Log, Zones, Bars and RGB mixer at the left; Curves, Hue, Qualifier, Windows, Tracker, Detail, Key, Looks, Sizing, Warper and Colour slice in the middle.
- **Keyframes** at the right.

[Colour](color.md) has the rest, [Compositions](compositions.md) what the tab Composition is.

## Audio

![The Audio page](images/audio.jpg)

- **Timeline** with the same tracks as on Edit; under a track its automation lanes.
- **Viewer** and **Inspector**: of a clip, a track or a bus.
- **Mixer**: a strip for every track and bus, the main output at the right.
- **Loudness**: the target, what is measured, the history.

[Audio](audio.md) has the rest.

## Deliver

![The Deliver page](images/deliver.jpg)

- **Queue**: the card New job, then the jobs in their order, and `Render all`.
- **Viewer**: the picture as it will be written.
- **Inspector**: all settings of the job.
- **Timeline**: in and out may be set here.

[Deliver](deliver.md) has the rest.

## Photo

![The Photo page](images/photo.jpg)

Photos are developed here, without a timeline and without sound. The page opens an album; every other page opens the film that was there before, as you left it. Film that plays stops.

- **Albums**, at the left: those of the project, smart albums and the cards of cameras. The tab Looks is beside it.
- **Viewer**: the photo alone; `⌥⇧C` shows all photos of the album.
- **Inspector**: the histogram, what a change is for (the group or this photo), masks, and the tabs Light, Colour, Detail, Frame, Repair and Info.
- **Photos**, below: all photos of the album. Those of a group stand on one ground.

[Photos](photos.md) has the rest.

## Layouts

- Right press on the head of a panel: Maximize, hide it, or (most panels) put it into a window of its own. Closing that window brings the panel back.
- Right press on a page in the page bar: Hide this page. Show all pages brings them back; a hidden page still opens by its key.
- Settings, Workspaces: keep the layout of all pages under a name and load it again. Usual, Fast cutting and Vertical pictures come with Pounce. Fast cutting (Layout for fast cutting in the palette) opens Edit with the quick strip over the tracks, the whole film in a strip under them, and more room for the picture.
- With a vertical timeline, or a vertical recording in the source viewer, the viewer stands in a column of its own on Media, Edit, Audio and Deliver.
- Settings, Density, Compact: rows and controls are smaller and letters are not, so more is seen. Interface size changes both.
- `⌥⌘0` resets the layout of the page.

## A second display

The button in the top bar, or `⌃⌘2`, opens a second window. Its layouts are Reference, Scopes, Grade, Media and Mixer. `⇧⌘F` is the cinema viewer: the picture alone, over the whole screen. Picture on another display (in the palette) shows a clean picture on a display of your choice. The menu of the same button can match that display's refresh rate to the timeline while the picture is there. Displays stay on while something plays.

Next: [Media](media.md).
