# Quick start

[中文](zh-CN/quick-start.md) · [Contents](index.md)

A film in ten minutes: import, cut, colour, sound, title, file. You need a few clips and a piece of music. Every step can be undone with `⌘Z`.

If you forget a key: `⌘K` finds every command by its name, in English or Chinese, and hold `⌘/` to see the names and keys of what is on screen.

## 1. Project and media

1. Press `⌘N`. The project is untitled; there is nothing to fill in.
2. Press `⌘I` and choose the clips and the music, or drop them on the window. They appear in the Pool at the left of the Edit page (`⌘2`).
3. Press `⌘S`, give the project a name and a place. From now on it saves by itself.

Clips of cameras that record log show their recording format (S-Log3, N-Log and so on) at the lower right of their card and are shown as a normal picture at once.

## 2. The timeline

1. Press a clip in the Pool. The viewer shows it as the source.
2. Play with `Space`, go frame by frame with `←` `→`, second by second with `⌘←` `⌘→`.
3. Press `I` where the piece begins and `O` where it ends.
4. Press `⇧,` (Append). The first clip makes the timeline, with the rate and the size of this clip.
5. Do the same with the next clips. Instead of appending, `,` inserts at the playhead and `.` overwrites from the playhead on.

The rate and the size of the timeline can be changed afterwards: Timeline settings in the command palette.

## 3. The cut

1. Press the ruler above the tracks to set the playhead, or press a clip.
2. `B` splits at the playhead. Press the piece you do not want, then `⇧⌫` removes it and closes the gap; `⌫` leaves the gap.
3. `Q` cuts away everything of the clip in front of the playhead, `W` everything behind it, and closes the gap.
4. To move a cut, drag it: on the line between two clips the cut moves and nothing else; just inside the edge of one clip only that edge moves. Hold `T` while you drag and everything behind follows.
5. Drag a clip to move it. Hold `⌥` to drag a copy.
6. `⌘T` puts a dissolve on the nearest cut. `A` sets a keyframe of the selected parameter.

`⌘Z` takes back the last step, as often as you want.

## 4. Colour

1. Press `⌘3`. At the left are the shots; press one.
2. Run Auto grade from the palette (`⌘K`, type `auto grade`) for a first balance, or skip it.
3. Set Exposure, Contrast, Temp and Tint over the wheels by dragging their numbers; double-click a number to type it.
4. Drag in the wheels: Lift for the dark, Gamma for the middle, Gain for the light parts. The scopes at the right show what happens.
5. Go to the next shot (`↓`). `;` gives it the grade of the clip before it.
6. `P` shows the picture without grades and effects while you hold it.

## 5. Sound

1. Press `⌘2` and drag the music from the Pool onto a free audio track of the timeline, to the beginning.
2. The line across the clip is its volume: drag it down. The small corners at the upper ends of the clip are fades: drag them inwards.
3. Press `⌘4` for the mixer. Set the faders while it plays.
4. In the Loudness panel press Analyse loudness, then Normalise to bring the whole mix to the target (Streaming −14 LUFS unless you choose another).

## 6. The title

1. Press `⌘2`, set the playhead and press `⌃T`. Type the text in the viewer; `⎋` ends typing.
2. Font, size, colour and animation are in the Inspector at the right. The tab Titles of the Browser has ready looks; double-click one.

## 7. The file

1. Press `⌘5`. The card New job has the preset, the name, the place and the range.
2. Choose a preset, for example YouTube 4K, and a folder.
3. Press Add to queue, then Render all (`⇧⌘↩`).
4. When the job is done its card says so. Its menu has Show in Finder and Verify the file, which decodes the file again and compares it with the timeline.

`⌘E` adds the job as the card New job stands and renders it at once, from any page.

Next: [The pages](pages.md).
