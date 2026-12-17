# Colour

[中文](zh-CN/color.md) · [Contents](index.md)

## From the camera to the screen

Every clip goes the same way: what the camera recorded (Input), into a working space in which you grade, through the nodes, then through a rendering for the display (Display transform), to the Output. The chip in the top bar says it for what is selected, for example `S-Log3 → DI → 709 2.4`. Press it:

![The colour pipeline](images/pipeline.png)

At the top is the way the clip is treated:

| Mode | What it does |
|---|---|
| Inherit | As the media item, the rule for the camera or the project says |
| Managed | Pounce converts by the published formula of the input and renders for the output |
| LUT | A LUT of your choice converts the camera's picture |
| Bypass | The codes are shown as they are |

At the right of each line a plate says where the value is set: Default, Project, Camera rule, Media or Clip. Change a value and it is set for this clip; choose another level in the menu of the plate to set it for all clips of that camera, for example.

Use managed colour or a LUT, as you like it, by project, by camera, by media item or by clip. In both cases nodes are graded before the conversion to the display.

## Camera logs

Pounce reads the recording format from what the camera wrote into the file and says by what evidence and how sure it is. Below a certainty of 0.6 the chip has a warning. Where it is below 0.75, the spaces that this camera is likely to have recorded in stand below what was recognised, in the pipeline and in the Inspector of the media item: rest the pointer on one to see it in the viewer, press it to set it. If other recordings of the camera are as uncertain, a button below them sets those too, in the same undo step. Any other space is in the list Input.

| Camera | Formats | How they are converted |
|---|---|---|
| Nikon | N-Log (N-Gamut), HLG | By the published formula. N-Log has no plain mark in the file; it is concluded from 10 bits with BT.2020 primaries |
| Sony | S-Log3 with S-Gamut3.Cine or S-Gamut3, S-Log2, HLG | By the published formula |
| DJI | D-Log (D-Gamut), D-Log2 | By the published formula |
| DJI | D-Log M | **An approximation.** DJI publishes no formula. The curve is fitted to measurements; colours differ from DJI's LUT by about 5 dE2000 on average. Use DJI's LUT when you need its look |
| Apple | Apple Log, Apple Log 2, HLG | By the published formula |

There are also Canon, Panasonic, Fujifilm, ARRI, Blackmagic, RED, Leica, GoPro, Insta360, Samsung, Xiaomi, OPPO and Kinefinity spaces; `pounce call color_manage '{"op":"spaces"}'` lists all. A space of your own is made from primaries and a curve, or from a 1D LUT, with Import colour space.

Pictures of digital cinema (JPEG 2000 of DCP, X'Y'Z' of SMPTE ST 428-1) are in the space DCDM X'Y'Z': CIE XYZ with gamma 2.6, white at 48 cd/m². They are converted like any other display picture, with their colours as they are (no white is adapted). DCDM X'Y'Z' is also an output.

Exposure in the pipeline is exposure of the camera, before everything else: a stop there is a stop of light.

### Logs without a published formula

Blackmagic Film Gen 1 to 3, Gen 4 and Gen 6, Z-Log2, vivo Log and OM-Log400 have no published formula, and Pounce invents none. It recognises them where the metadata of the file say them; else set the Input yourself.

1. Download the maker's LUT and import it (below). It is known by its name, such as `Blackmagic Pocket 6K Film to Video v4.cube` or `Z-Log2 to Rec709.cube`; where there are several, the one for the model of the camera comes first.
2. Footage that is imported then goes through it, with the codes of the camera as they are; the pipeline shows the log and the LUT. For footage that was there before, set the Input again.

Without the LUT the codes are shown as they are (Blackmagic: as Film Gen 5). A camera rule that you have set counts before all of this. `pounce call color_manage '{"op":"cameras"}' -p film.pounce` says for each camera what is used and what is missing.

## A LUT of your own

Pounce contains no LUTs of camera makers. Where a maker offers its LUTs publicly, Pounce has a button that opens that page in your browser; Settings, Privacy lists these pages. Download a LUT there, then:

1. Import LUT (in the palette, or drop files on the Looks view of the Browser) copies them into `~/Library/Application Support/Pounce/LUTs`. Folders there become groups, for example one folder for each maker. Kinds: `.cube`, `.3dl`, `.spi3d`, `.spi1d`, `.dat`, `.mga`, `.m3d`, `.vlt`, `.clf`, `.ctf`, and camera profiles of the DNG format, `.dcp`.
2. The Looks view also shows the LUT folders of Final Cut Pro, DaVinci Resolve and Adobe programs on this Mac.
3. As the **conversion of the camera**: in the pipeline choose LUT and the file. Set the plate at the right to Camera rule and every clip of this camera uses it.
4. As a **look** after the conversion: the line Look in the pipeline, with its mix.
5. In a **node**: double-press the LUT in Looks, or drop it on a node.

Hover a LUT, or go through the list with `↑` `↓`, to see it on the picture. Pounce says which space a LUT expects and whether that fits the clip. Missing LUTs are named; Relink LUT points to the new place everywhere in one step.

Save as LUT writes the camera conversion and the grade of a clip as a `.cube` or `.clf`; Save as LUT for log monitoring writes one for a monitor that converts by itself. Windows, keys and effects that depend on the place in the picture cannot be in a LUT, nor can highlights and shadows that keep white and black or follow tones as they are seen, even slices of the colour mixer, or a key as it is seen: the save says what it left out. A table has 17, 33 or 65 points. The values of one for a display are chosen so that the colour that is farthest off is as near to the grade as it can be, between the points as well; one for log monitoring holds the graded log at its points. Each table is measured against the grade on the colours that the footage can hold (of log footage every code from the camera's black up; below black a channel would be less than no light, and nothing is measured there), and around the worst colours it finds the measure looks further until the worst stops growing. A table for log monitoring is measured as both are seen through Pounce's own conversion of that log. When a table is off by more than can be seen (ΔE2000 above 1) the save says by how much at most: that happens with most log footage, with strong grades and with few points, in very bright and very colourful colours most. Where it can be seen, a table for a display with more points is never farther off than one with fewer. The number is for a table that is read in tetrahedra, as Pounce reads it. Many monitors and boxes read in cubes (trilinear), which is often farther off, most of all with few points; a comment at the top of the file has both numbers. Values of a table may lie beyond 0 and 1 where the grade goes beyond what the display shows; a device that cuts them in the table is farther off than it says. By command, `shaper` puts curves in front of the table, which brings log footage nearer; not every reader takes them. The save shows how far it is and can be cancelled; then no file is written.

**LUTs for looking** (Inspector of the project: Viewer LUT, Clean feed LUT, Scopes LUT, Video output LUT) are seen in the viewers, in the picture on another display, in the scopes or at the output of a video card alone. They are never in files, and numbers that agents read are without them.

### Calibrating a display

**Display calibration** (Window menu) makes a LUT that brings a display to the output of the project: Rec.709 (BT.1886), Rec.2020, P3 or sRGB. You need a probe and its program; Pounce reads no probe by itself.

1. Choose where the colours are shown (the viewer, or the picture on another display) and how many, then **Show colours**. They are shown without any LUT.
2. Put the probe on the colour. Type what it says, `X Y Z` in cd/m², and press Return: the next colour follows. Or measure with your program and use **Read file…** (CGATS, or a table with R, G, B and X, Y, Z or Y, x, y). **Save colours…** writes all colours as 16-bit PNG files and lists.
3. **Make LUT**. Then other colours are shown with the LUT: read these too.
4. **Use in the viewer**, or **Use on the other display**. Like all LUTs for looking it is never in files.
5. **Save report…** or **Print report…**: for every colour what was wanted, what was read, and the difference (ΔE2000).

Every reading is kept; a calibration goes on where it was. `Esc` takes the colour out of the viewer. Colours that the display cannot show stay as near as they can be. HDR outputs are not calibrated.

## Nodes

A grade is a graph of nodes; each takes the picture of the one before it. `⌥N` adds a node behind, `⌥⇧N` in front, `⌥P` a parallel one, `⌥L` a layer, `⌥O` one for everything outside of the key of the node. Effects are nodes of the same graph.

- Press a node to work on it, `D` switches it off, `S` shows it alone, `R` resets it, `⌫` takes it out and joins the wires. Drag it onto a wire to put it there.
- Drag from a dot to make a wire; the triangles are keys.
- In the tab Key: Node space makes a node work on the numbers of another space or of Lab, Channel 1 to 3 choose which channels it changes, Key is transparency shows the picture below wherever the key of the node is not.
- The tab Timeline is a grade over everything, the tab Group one before and after the clips of a group, the tab Composition the graph of a [composition](compositions.md).
- **Shared nodes**: Share node makes one node of several clips, in any timeline: a change in one is a change in all; on or off, the place in the graph and the wires are each clip's own. Lock shared node holds it, Unlink shared node makes it the clip's own again, Select clips with this node shows where it stands. Nodes of groups and timelines are shared already.
- **Compound nodes**: Make compound node puts the chosen nodes into one with a graph of its own; the picture stays. A double press opens it, `⎋` goes back up, Decompose compound node puts its nodes back.
- **Node layers**: Add node layer gives a clip further graphs, up to eight, in the bar over the graph. They work one after the other: a new layer goes on from what is below it and changes nothing until you grade in it. Its key, blend and opacity say how much of it is seen; `···` moves it, switches it off or lets it begin with the source instead.
- **Node presets** keep windows or zones for all projects (menu of a node); some come with Pounce.
- `⌘C` `⌘V` copy a node; `⌥⌘V` (Paste onto) asks which of the copied things are wanted. `;` takes over the grade of the clip before, `⇧;` the one of two clips back.
- A middle press on a shot gives its grade to the selected clips. Ripple change gives the last change of a grade to other clips, as the same values, as an offset or as a percentage.

## Wheels, curves and the rest

- **Wheels**: Lift, Gamma, Gain, Offset. The puck is the colour, the ring the hue, the dial below the brightness. Exposure, Contrast, Pivot, Detail, Temp, Tint above; Saturation, Hue, Boost, Lum mix, Shadows and Highlights below.
- **Contrast** and **Saturation** say how much more or less of it there is, like Temp, Tint, Boost, Shadows and Highlights: 0 leaves the picture as it is, −100 takes all of it away (Saturation −100 is grey), 20 is a fifth more. The slider goes from −100 to 100; up to 700 can be typed. The Photo page, keyframes and commands use the same numbers.
- **Log**: shadows, midtones, highlights with ranges. **Zones**: zones of brightness with limits and a falloff that you set, on light or on perceptually even steps. **Bars**: the same numbers as bars. **RGB mixer**.
- **Curves** for luma, red, green and blue, with soft clip. **Hue**: hue against hue, saturation and luma, and the other pairs.
- **Printer lights** are commands that can be given keys.
- **Pickers**: Pick white, Pick grey and Pick black make a place in the picture neutral.
- **Auto grade** balances exposure, white and the contrast of flat scenes from the picture. An exposure that nothing in the picture proves is not changed much; Apply suggested exposure sets what it would guess. It takes out at most a moderate cast on purpose: with a tungsten picture that was shot for daylight use the pickers.
- **Detail**: blur, sharpening, mist, noise reduction in the frame and over time (slow: look at the frame rate). Spatial + temporal NR is both by one strength; what you set yourself of either stands in its place. Temporal NR range says how far things move from frame to frame. Neural NR is the strongest and the slowest: while you play, the other two stand in for it.

- **Sizing**: position, zoom, rotation, pitch, yaw and flips in five places. Input sizes the picture inside its own frame, Edit is the transform of the clip, Node works in one node (Key moves too takes its key with it), Output sizes the finished picture and can blank its edges, Reference sizes the still that you compare with. They apply in this order; subtitles lie on the blanked picture. Presets fit every place, Keep as preset makes one of your own.
- **Warper**: a plane of hue and saturation, or of chroma and lightness. Pull takes a colour elsewhere and what is near goes along, a press makes a pin that stays, `⌫` removes the chosen point. What would fold over is held back, and the panel says how far it goes.
- **Colour slice**: eight hues (red, skin, yellow, green, cyan, blue, purple, magenta), each with density, saturation, hue, centre and softness. More saturation makes a colour darker, as dyes do; greys stay.
- **Keyframes**: every parameter has them. Keyframe the curves and Keyframe the outline hold the shape of that moment, Keyframe the node holds everything that the node has set. While curves or an outline have keyframes, a pull makes one at the playhead.

## Qualifier

Select the node, then Qualifier, and hold `'` and press or drag in the picture. `⇧` adds colours, `⌘` takes them out. HSL, RGB, luma and 3D modes; 3D makes a volume of the colours that your strokes went over, in a space of your choice. Below them the rows that clean the key: denoise, clean black and white, shrink and grow, blur, in/out ratio. `H` shows the key.

## Windows, outlines and tracking

![Windows on the Colour page](images/windows.jpg)

- Add window: Circle, Rectangle, Polygon, Curve, Gradient. Its shape and softness are dragged in the picture (`⌥7` shows or hides the handles). Windows are added, subtracted or intersected, inverted, switched off one by one.
- **Outline**: Person outline and Object outline find the subject in every frame on this Mac and follow it; at most four in one grade. Pick subject takes what you press, wherever you press it: a rider is not the horse, and the horse is whole behind the rider's leg; two flowers on one stem are two; a head or a wheel belongs to what it is on, a bird on a feeder does not; what somebody holds in their hands (a bottle, a guitar) is not the person; a press on glass, or just beside a thing where nothing else is, is on that thing. Outline by name finds what is called so (person, dog, car, duck), with the recognition of macOS. Its rows clean the mask as those of the qualifier do. Paint over mask and Erase from mask mend it with a brush, for this frame or for the whole clip. **Make outlines again** (menu of Add window, or the command palette) finds the outlines of the node once more: those that are not on this Mac, and those that an earlier version of Pounce found, as this one finds them. It is one step; undo brings the old ones back.
- **Sky**: Sky window works on the sky of the clip, found on this Mac.
- **Depth**: Depth window (a guess) works on what is near, the more the nearer. What the depth is and is not is in [Effects](effects.md), By depth.
- **External matte**: Add in the graph makes a node whose key is a picture or a clip of the media pool; connect it like any other key. Nodes of groups and of the timeline have none, and a saved grade leaves it out. A matte lies beside its clip by both timecodes (also over midnight), by the numbers of numbered pictures, or from its first picture; numbered pictures have no timecode. Where a matte has no picture the key is empty, which the node and the check before a render say.
- **Windows as curves and files**: Convert to curve makes a curve of a circle, rectangle or polygon; its track stays. Matte of a node, a setting of a job, writes the key of a node as a file.
- **Tracking**: select the window and press `⇧T` forward, `⌥T` backward, or Track both ways. Region follows position, size and rotation, Planar also perspective, Point one or two places. Weak frames are listed; go there, put the window right and track on from it. Clear track removes it. Track features shows what the tracker goes by: press a point to leave it out, another place to add one. With A drag in the viewer moves: Track, this frame a drag corrects one frame.
- Effects and clips can have outlines of their own (ellipse, rectangle, face), which follow the picture as well. Draw a mask draws one in the viewer: press for corners, drag for curves, the first point closes it. How outlines join, their feather, expand and opacity are in the Inspector under the effect.

## Scopes

Luma waveform, RGB overlay, coloured luma, YRGB, RGB and YCbCr parade, vectorscope, vectorscope HLS, histogram, CIE 1931 and CIE 1976. Choose one, two, four or nine, the scale (per cent, IRE, code values, nits, stops), reference lines and the skin tone line in their menu. They measure the picture as it will be written; Full resolution in the menu measures every pixel of the timeline. Where a gamut limit is chosen, what lies outside of it is red on the CIE diagrams. Agents and scripts read the same numbers with `scope_read`.

In the viewer: False colour (`⌥3`), Focus peaking (`⌥4`), Zebra (`⌥5`), Gamut warning (`⌥6`), Limits warning, single channels, and Data (`⌥8`).

## Matching, stills, versions, memories

- **Stills**: `G` grabs the picture with its grade. They are in Looks. Press a still to see its grade on the clip; double-press makes it the reference. `C` compares, `⇧C` changes the kind of wipe, `⇧G` and `⌥G` go through the stills.
- **Show before and after** (menu Color, and Grade in the menu of a clip) shows in the film what your grade does: each chosen shot begins as it was recorded (log footage flat, anything else without its grade), and a white line goes over the picture behind which it is graded, with the words Before and After. One undo takes it back.
- **Match reference** brings the clip towards the reference; look at the result. The middle of two pictures of different scenes is not a meaningful aim.
- **Match colour chart** finds a ColorChecker Classic or Digital SG in the picture of the selected clip and sets a node in front of the others that makes its patches what they are. `pounce call grade '{"op":"chart",...}'` also takes its corners, another white, a display, or the numbers of another chart. A chart that is very small in the frame is not found by itself. **Match colour chart as shown** does it for what the output of the project shows: of a camera as it is rendered, of a movie that was made for a display as it is converted. The clip gets the look "Colour chart" too, which brings bright colours where no grade can; a clip that has a look of its own keeps it, and the answer says so. Light that is brighter on one side of the chart is allowed for.
- **Versions** of a grade: `V` makes one, `⇧V` and `⌥V` go through them. A version can be shared by clips: what is changed in one of them is changed in all. Covers of faces, plates and screens stay each clip's own. Where one step gives such clips each another grade (Auto grade, matching), each keeps it as a grade of its own, Pounce says so, and the shared version stays as it was.
- **Memories**: `⌥⇧1` to `⌥⇧9` store the grade, `⇧1` to `⇧9` apply it.
- Save as look keeps a grade for all projects; Save CDL and Import CDL exchange primaries; several nodes are written as one CDL where that says all of them.
- Tiles (`⌥C`) and Lightbox (`⌥⇧C`) show several pictures at once.

## The rendering for the display

The display transform turns scene light into what a display can show. It is chosen in the pipeline or for the project:

| Name | What it is |
|---|---|
| Pounce 2 | What new projects have: a soft shoulder and a path to white. Saturated colours keep their hue until they come near white |
| Pounce | The same, but saturated colours turn: oranges towards red, for example. Projects of version 0.6.0 and before have it and keep it |
| Filmic | More contrast (1.32 instead of 1.15) |
| ACES tone | The tone curve of ACES 2.0, the same for every camera, with the colours of Pounce |
| ACES 2.0 | The output transform of ACES 2.0. The pipeline then lists its outputs by name (ACES output) |
| True hue | Lightness and chroma of Pounce, the hue of the light also near white (at most 1 degree off) |
| None | No rendering: the working space is only converted |

Version 0.6.0 and before show a project with Pounce 2 as Pounce, and say so; the setting stays in the file.

With the output set to a camera's log (S-Log3, N-Log, Apple Log and the others) nothing is rendered for a display. Adjustment clips, compound clips and the grade of the timeline work on all of the light of what lies below them. Only the finished picture ends where the codes end, whatever it was recorded in: light brighter than their top ends there channel by channel, so that a highlight that is white in Pounce is white on a monitor that converts the log; very bright and very colourful light is taken back first with its hue, so that it turns into no other colour. A movie with Keep sub-black and super-white and an EXR file keep what lies beyond. Apple Log and Mi-Log have no codes below 0: inside Pounce such light goes on below 0, so that a grade over it can bring it back, and where it leaves Pounce it ends at 0.

The project setting `contrast` changes the contrast of the rendering (1 is that of its look). The film looks in the list of looks are models and not measurements of any film.

## ACES

`pounce call color_manage '{"op":"set","values":{"science":"aces"}}' -p film.pounce` makes a project work in ACEScct and render by ACES 2.0; the pipeline has the same settings by hand. Compress camera colours is the gamut compression of ACES 1.3 for all camera footage. The inputs of S-Log3, Apple Log, ARRI, Canon, Panasonic and RED are those of ACES; other spaces are converted by their published curves and primaries. The output transforms of ACES 1 are not there.

**ACES Metadata Files.** Save AMF (Grade menu, or the menu of a clip) writes what a clip is seen through: the input transform of its colour space, the gamut compression, its grade as a CDL and the output transform. A grade that is more than one correction, or of a project that does not work in ACES, is written as a look in a `.clf` file beside it, without windows; so is the input of a camera that ACES has no transform for (Nikon N-Log, for example). The output transform is there where the project renders by an output of ACES 2.0. What cannot be written, and what else is seen over the clip (effects, adjustment clips, the grade of the timeline), is said. A `.clf` file of somebody else that has the same name stays; the new one gets a number. Import AMF puts such a file on the chosen clips: colour space and corrections as nodes, and ACES with its output for the project. An output transform of ACES 1 has that of ACES 2.0 for the same display in its place. A look in a `.clf` file beside it becomes a LUT of the library.

## OpenColorIO

1. OpenColorIO configuration (in the palette and under File, Import) opens a `config.ocio` of version 1 or 2, or an archive `.ocioz`, for the project. OpenColorIO configuration: CG (built in) and Studio (built in) take the latest configurations that OpenColorIO has built in; the others by their names through the command (`ocio://default`, `ocio://cg-config-latest`, `ocio://studio-config-latest` and the versioned names).
2. In the pipeline, choose the view of one of its displays (OpenColorIO view): it renders the project, and Output becomes the space that the display is made for. Looks in place of those of the view are set by command.
3. The effect and node OpenColorIO converts between the spaces of the configuration and uses its views, looks, files and CDLs, on a clip, in a grade or in a composition.

Remove OpenColorIO configuration takes it away; the rendering of Pounce comes back. A view can render the project when the configuration says which of its spaces is ACES (the role `aces_interchange`).

Transforms of files are read of every kind that OpenColorIO 2 reads: cube, 3dl, spi1d, spi3d, spimtx, cc, ccc, cdl, clf, ctf, csp, cub, hdl, lut, itx, look, vf, mga and ICC profiles of a matrix and curves (icc, icm, pf). The grading transforms primary, tone and RGB curve are read; the hue curve is not, and says so. The way into ADX10 and ADX16 of the Studio configuration is not made (a table over every half float is not turned round). Files are read from the folder of the configuration (or the archive) alone, from the folders of its search path where it has one. Where a picture has to come back from the display, as for titles and graphics, the rendering of Pounce stands in for the view. A file of the configuration that has changed is read when the configuration is opened again. An archive of the project holds the configuration with its files. Where it is missing, pictures are rendered otherwise, and the viewer and the finished job say so.

## Grades of another edit

Trace grades gives a timeline the grades that the same recordings have in another one, for example after a new conform.

1. Open the timeline that is to get the grades and choose Trace grades (its menu, Conform, or the menu Timeline).
2. In its Inspector choose whose grades they are, and how clips are found: Timecode (the same moment of the same recording), Name, Similarity (pictures that look alike; off at first).
3. Look through the list. Each row says the clip, where its grade comes from and by which rule; `look at it` marks what is not sure. A press goes to the clip. A lit choice is seen on it; Left as it is leaves it.
4. Copy traced grades: everything that is ticked, in one step. Keyframes stay on their pictures, and groups come along.

Where several grades fit equally well nothing is chosen for you. What the timecode alone says, without a reel name, is not chosen for you either; another camera, where the files name it, is never taken. Copied is the grade in use, not its other versions; groups of another project do not come along; titles and generators are not traced; clips at another speed get their keyframes from the head on. Similarity compares three pictures of each clip, so shots that differ in little are alike.

The grades can come from another project by command:

```sh
pounce call grade '{"op":"trace","from_seq":"timeline:1@/Volumes/Film/v1.pounce","to_seq":"timeline:3","dry_run":true}' -p v2.pounce
```

## SDR and HDR from one timeline

A target is a deliverable of the timeline with an output and a peak of its own. While the timeline is seen for a target, what you trim is of that target alone.

1. New HDR target or New SDR target (menu of the timeline, Deliverables) makes one and shows it: SDR is Rec.709 with 100 nits, HDR is PQ with 1000. The viewer, the scopes and the cache are for the target that is seen.
2. The Inspector of a clip has a section Trim for the target: exposure, contrast, saturation, temperature, wheels, highlights and shadows, hue, position, zoom and rotation. It works behind the grade. The Inspector of the timeline has the same for all of it.
3. Show the next target goes on to the next one, and at the end to the timeline itself. Reset trim and Remove target are beside it.
4. In a job, Colour, Target says for which one is rendered. Its own is the one that the timeline is seen for, or the timeline itself when that is none.

A trim has no keyframes, windows, curves or LUTs. Other targets, other values, and the sizing and blanking of a whole target are set by command:

```sh
pounce call color_manage '{"op":"trim","target":"HLG","values":{"output":"hlg","peak_nits":1000}}' -p film.pounce
pounce call color_manage '{"op":"trim","target":"HLG","whole":true,"values":{"blanking":[0,0,140,140]}}' -p film.pounce
pounce call color_manage '{"op":"trim","target":"HDR","clips":["selected"],"values":{"exposure":0.3}}' -p film.pounce
```

Thumbnails of clips and the handles in the viewer show a clip without its trim.

## HDR

- Output: Rec.709, sRGB, Display P3, P3, Rec.2020, HLG and PQ, with a peak in nits and a white for graphics (203 nits unless you change it). The badge HDR in the top bar says whether the display shows it.
- HDR footage (HLG, PQ, Dolby Vision 8.4 as its base layer) is converted like any other input. In an SDR timeline it is rendered as light, or mapped as BT.2408 describes (HDR in SDR): PQ from the brightness that its file names (MaxCLL, mastering display).
- SDR footage and graphics in an HDR timeline have their white at the reference white. As it is: all of it as much brighter. Expanded: dark and mid tones about as on an SDR display, highlights stretched to the reference white.
- Gamut limit keeps the colours of a wider output inside P3 or Rec.709. White of the picture shows it with the white D60 or DCI.
- The badge HDR also says the peak of the display and whether it is in a reference mode. Without one the brightness of the display decides how bright white is. Reference modes have not been looked at on an HDR display.
- MaxCLL and MaxFALL are measured while rendering, or beforehand: `pounce call light_report '{}' -p film.pounce`.
- Dynamic HDR metadata (SMPTE ST 2094-40, HDR Vivid) is taken from the recordings or from a file, see [Deliver](deliver.md). It is not made from pictures. Dolby Vision is written as profile 8.4 over HLG; its mastering is not there. Metadata (.xml) that other tools made for a master can be kept with the timeline and handed on unchanged: File › Import › Import Dolby Vision metadata, File › Save › Save Dolby Vision metadata.
- Broadcast safe (colour of the project) keeps the picture that is written inside of a range: nominal, 0 to 100 %, or preferred, -5 to 105 %. What is outside keeps its hue and loses colour only as far as needed; everything else stays as it is. Show what is made safe marks it in the viewer.

Check colour that matters on a calibrated display. Whether the picture of the window is the same as that of the file on your display has been checked by calculation, not with a measuring device.

Next: [Audio](audio.md).

## Grading a live input

A camera or a capture stick can be graded while it plays, as a clip (`capture op=live_grade action=start source=camera:…`; Screen and camera recording has to be on). Its pictures are those of a clip on a new timeline, Live grade, as long as it goes on: every tool of the Color page works on it, and the scopes show it.

- Freeze holds the picture; once more lets it go on.
- Snapshot puts a still of the moment on the same timeline, after the clip, with the same grade. It looks exactly as the live picture did. One step of undo takes it back.
- Save LUT… writes the grade of the clip as a `.cube` file, for a monitor or a LUT box.
- Hear plays the sound of the input that you name through the output (`device`, one that `audio_record op=devices` lists; the stick's own sound is one of them). Without a name no input is opened.
- End: the clip shows the first moment again; the stills stay.

Only you can start it and open an input. Switching Screen and camera recording off closes its camera and its input; End closes them whatever became of its timeline.

