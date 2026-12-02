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

Pounce reads the recording format from what the camera wrote into the file and says by what evidence and how sure it is. Below a certainty of 0.6 the chip has a warning; set the Input yourself then, for the clip or for all media of this camera.

| Camera | Formats | How they are converted |
|---|---|---|
| Nikon | N-Log (N-Gamut), HLG | By the published formula. N-Log has no plain mark in the file; it is concluded from 10 bits with BT.2020 primaries |
| Sony | S-Log3 with S-Gamut3.Cine or S-Gamut3, S-Log2, HLG | By the published formula |
| DJI | D-Log (D-Gamut), D-Log2 | By the published formula |
| DJI | D-Log M | **An approximation.** DJI publishes no formula. The curve is fitted to measurements; colours differ from DJI's LUT by about 5 dE2000 on average. Use DJI's LUT when you need its look |
| Apple | Apple Log, Apple Log 2, HLG | By the published formula |

There are also Canon, Panasonic, Fujifilm, ARRI, Blackmagic, RED, Leica, GoPro, Insta360, Samsung, Xiaomi, OPPO and Kinefinity spaces; `pounce call color_manage '{"op":"spaces"}'` lists all. A space of your own is made from primaries and a curve, or from a 1D LUT, with Import colour space.

Exposure in the pipeline is exposure of the camera, before everything else: a stop there is a stop of light.

## A LUT of your own

Pounce contains no LUTs of camera makers. Where a maker offers its LUTs publicly, Pounce has a button that opens that page in your browser; Settings, Privacy lists these pages. Download a LUT there, then:

1. Import LUT (in the palette, or drop files on the Looks view of the Browser) copies them into `~/Library/Application Support/Pounce/LUTs`. Folders there become groups, for example one folder for each maker. Kinds: `.cube`, `.3dl`, `.spi3d`, `.spi1d`, `.dat`, `.mga`, `.m3d`, `.vlt`, `.clf`, `.ctf`.
2. The Looks view also shows the LUT folders of Final Cut Pro, DaVinci Resolve and Adobe programs on this Mac.
3. As the **conversion of the camera**: in the pipeline choose LUT and the file. Set the plate at the right to Camera rule and every clip of this camera uses it.
4. As a **look** after the conversion: the line Look in the pipeline, with its mix.
5. In a **node**: double-press the LUT in Looks, or drop it on a node.

Hover a LUT, or go through the list with `↑` `↓`, to see it on the picture. Pounce says which space a LUT expects and whether that fits the clip. Missing LUTs are named; Relink LUT points to the new place everywhere in one step.

Save as LUT writes the camera conversion and the grade of a clip as a `.cube` or `.clf`; Save as LUT for log monitoring writes one for a monitor that converts by itself. Windows, keys and effects that depend on the place in the picture cannot be in a LUT. A table has 17, 33 or 65 points; with 17 the colours of a strong grade can be a little off.

**LUTs for looking** (Inspector of the project: Viewer LUT, Clean feed LUT, Scopes LUT) are seen in the viewers, in the picture on another display or in the scopes alone. They are never in files, and numbers that agents read are without them.

## Nodes

A grade is a graph of nodes; each takes the picture of the one before it. `⌥N` adds a node behind, `⌥⇧N` in front, `⌥P` a parallel one, `⌥L` a layer, `⌥O` one for everything outside of the key of the node. Effects are nodes of the same graph.

- Press a node to work on it, `D` switches it off, `S` shows it alone, `R` resets it, `⌫` takes it out and joins the wires. Drag it onto a wire to put it there.
- Drag from a dot to make a wire; the triangles are keys.
- In the tab Key: Node space makes a node work on the numbers of another space or of Lab, Channel 1 to 3 choose which channels it changes, Key is transparency shows the picture below wherever the key of the node is not.
- The tab Timeline is a grade over everything, the tab Group one before and after the clips of a group, the tab Composition the graph of a [composition](compositions.md).
- **Shared nodes**: Share node makes one node of several clips, in any timeline: a change in one is a change in all; on or off, the place in the graph and the wires are each clip's own. Lock shared node holds it, Unlink shared node makes it the clip's own again, Select clips with this node shows where it stands. Nodes of groups and timelines are shared already.
- **Node presets** keep windows or HDR zones for all projects (menu of a node); some come with Pounce.
- `⌘C` `⌘V` copy a node; `⌥⌘V` (Paste onto) asks which of the copied things are wanted. `;` takes over the grade of the clip before, `⇧;` the one of two clips back.
- A middle press on a shot gives its grade to the selected clips. Ripple change gives the last change of a grade to other clips, as the same values, as an offset or as a percentage.

## Wheels, curves and the rest

- **Wheels**: Lift, Gamma, Gain, Offset. The puck is the colour, the ring the hue, the dial below the brightness. Exposure, Contrast, Pivot, Detail, Temp, Tint above; Saturation, Hue, Boost, Lum mix, Shadows and Highlights below.
- **Log**: shadows, midtones, highlights with ranges. **HDR**: zones with limits and a falloff that you set, on light or on perceptually even steps. **Bars**: the same numbers as bars. **RGB mixer**.
- **Curves** for luma, red, green and blue, with soft clip. **Hue**: hue against hue, saturation and luma, and the other pairs.
- **Printer lights** are commands that can be given keys.
- **Pickers**: Pick white, Pick grey and Pick black make a place in the picture neutral.
- **Auto grade** balances exposure, white and the contrast of flat scenes from the picture. An exposure that nothing in the picture proves is not changed much; Apply suggested exposure sets what it would guess. It takes out at most a moderate cast on purpose: with a tungsten picture that was shot for daylight use the pickers.
- **Detail**: blur, sharpening, mist, noise reduction in the frame and over time (slow: look at the frame rate).

- **Sizing**: position, zoom, rotation, pitch, yaw and flips in five places. Input sizes the picture inside its own frame, Edit is the transform of the clip, Node works in one node (Key moves too takes its key with it), Output sizes the finished picture and can blank its edges, Reference sizes the still that you compare with. They apply in this order; subtitles lie on the blanked picture. Presets fit every place, Keep as preset makes one of your own.
- **Warper**: a plane of hue and saturation, or of chroma and lightness. Pull takes a colour elsewhere and what is near goes along, a press makes a pin that stays, `⌫` removes the chosen point. What would fold over is held back, and the panel says how far it goes.
- **Color slice**: seven hues (red, skin, yellow, green, cyan, blue, magenta), each with density, saturation, hue, centre and softness. More saturation makes a colour darker, as dyes do; greys stay.
- **Keyframes**: every parameter has them. Keyframe the curves and Keyframe the outline hold the shape of that moment, Keyframe the node holds everything that the node has set. While curves or an outline have keyframes, a pull makes one at the playhead.

## Qualifier

Select the node, then Qualifier, and hold `'` and press or drag in the picture. `⇧` adds colours, `⌘` takes them out. HSL, RGB, luma and 3D modes; 3D makes a volume of the colours that your strokes went over, in a space of your choice. Below them the rows that clean the key: denoise, clean black and white, shrink and grow, blur, in/out ratio. `H` shows the key.

## Windows, outlines and tracking

![Windows on the Color page](images/windows.jpg)

- Add window: Circle, Rectangle, Polygon, Curve, Gradient. Its shape and softness are dragged in the picture (`⌥7` shows or hides the handles). Windows are added, subtracted or intersected, inverted, switched off one by one.
- **Outline**: Person outline and Object outline find the subject in every frame on this Mac and follow it; at most four in one grade. Pick subject takes what you press; Outline by name finds what is called so (person, dog, car), with the recognition of macOS. Its rows clean the mask as those of the qualifier do. Paint over mask and Erase from mask mend it with a brush, for this frame or for the whole clip.
- **Depth**: Depth window (a guess) works on what is near, the more the nearer. What the depth is and is not is in [Effects](effects.md), By depth.
- **External matte**: Add in the graph makes a node whose key is a picture or a clip of the media pool; connect it like any other key. Nodes of groups and of the timeline have none, and a saved grade leaves it out.
- **Windows as curves and files**: Convert to curve makes a curve of a circle, rectangle or polygon; its track stays. Matte of a node, a setting of a job, writes the key of a node as a file.
- **Tracking**: select the window and press `⇧T` forward, `⌥T` backward, or Track both ways. Region follows position, size and rotation, Planar also perspective, Point one or two places. Weak frames are listed; go there, put the window right and track on from it. Clear track removes it. Track features shows what the tracker goes by: press a point to leave it out, another place to add one. With A drag in the viewer moves: Track, this frame a drag corrects one frame.
- Effects and clips can have outlines of their own (ellipse, rectangle, face), which follow the picture as well. Draw a mask draws one in the viewer: press for corners, drag for curves, the first point closes it. How outlines join, their feather, expand and opacity are in the Inspector under the effect.

## Scopes

Luma waveform, RGB overlay, coloured luma, YRGB, RGB and YCbCr parade, vectorscope, vectorscope HLS, histogram, CIE 1931 and CIE 1976. Choose one, two, four or nine, the scale (per cent, code values, nits, stops), reference lines and the skin tone line in their menu. They measure the picture as it will be written. Where a gamut limit is chosen, what lies outside of it is red on the CIE diagrams. Agents and scripts read the same numbers with `scope_read`.

In the viewer: False colour (`⌥3`), Focus peaking (`⌥4`), Zebra (`⌥5`), Gamut warning (`⌥6`), Limits warning, single channels, and Data (`⌥8`).

## Matching, stills, versions, memories

- **Stills**: `G` grabs the picture with its grade. They are in Looks. Press a still to see its grade on the clip; double-press makes it the reference. `C` compares, `⇧C` changes the kind of wipe, `⇧G` and `⌥G` go through the stills.
- **Match reference** brings the clip towards the reference; look at the result. The middle of two pictures of different scenes is not a meaningful aim.
- **Match color chart** finds a ColorChecker in the picture of the selected clip and sets a node in front of the others that makes its patches what they are. `pounce call grade '{"op":"chart",...}'` also takes its corners, another white, a display, or the numbers of another chart. A chart that is very small in the frame is not found by itself. Solved for a display, strong colours stay off: the answer says how far each patch is from what it should be.
- **Versions** of a grade: `V` makes one, `⇧V` and `⌥V` go through them. A version can be shared by clips.
- **Memories**: `⌥⇧1` to `⌥⇧9` store the grade, `⇧1` to `⇧9` apply it.
- Save as look keeps a grade for all projects; Save CDL and Import CDL exchange primaries; several nodes are written as one CDL where that says all of them.
- Tiles (`⌥C`) and Lightbox (`⌥⇧C`) show several pictures at once.

## The rendering for the display

The display transform turns scene light into what a display can show. It is chosen in the pipeline or for the project:

| Name | What it is |
|---|---|
| Pounce | The default: a soft shoulder and a path to white. Like every rendering with a path to white it turns the hue of very saturated colours a little |
| Filmic | More contrast (1.32 instead of 1.15) |
| ACES tone | The tone curve of ACES 2.0, the same for every camera, with the colours of Pounce |
| ACES 2.0 | The output transform of ACES 2.0. The pipeline then lists its outputs by name (ACES output) |
| True hue | Lightness and chroma of the default, the hue of the light (at most 1 degree off) |
| None | No rendering: the working space is only converted |

The project setting `contrast` changes the contrast of the rendering (1 is that of its look). The film looks in the list of looks are models and not measurements of any film.

## ACES

`pounce call color_manage '{"op":"set","values":{"science":"aces"}}' -p film.pounce` makes a project work in ACEScct and render by ACES 2.0; the pipeline has the same settings by hand. Compress camera colours is the gamut compression of ACES 1.3 for all camera footage. The inputs of S-Log3, Apple Log, ARRI, Canon, Panasonic and RED are those of ACES; other spaces are converted by their published curves and primaries. The output transforms of ACES 1 and ACES Metadata Files are not there.

## HDR

- Output: Rec.709, sRGB, Display P3, P3, Rec.2020, HLG and PQ, with a peak in nits and a white for graphics (203 nits unless you change it). The badge HDR in the top bar says whether the display shows it.
- HDR footage (HLG, PQ, Dolby Vision 8.4 as its base layer) is converted like any other input. In an SDR timeline it is rendered as light, or mapped as BT.2408 describes (HDR in SDR).
- SDR footage and graphics in an HDR timeline have their white at the reference white. As it is: all of it as much brighter. Expanded: dark and mid tones about as on an SDR display, highlights stretched to the reference white.
- Gamut limit keeps the colours of a wider output inside P3 or Rec.709. White of the picture shows it with the white D60 or DCI.
- The badge HDR also says the peak of the display and whether it is in a reference mode. Without one the brightness of the display decides how bright white is. Reference modes have not been looked at on an HDR display.
- MaxCLL and MaxFALL are measured while rendering, or beforehand: `pounce call light_report '{}' -p film.pounce`.
- HDR10+ and Dolby Vision mastering are not there.

Check colour that matters on a calibrated display. Whether the picture of the window is the same as that of the file on your display has been checked by calculation, not with a measuring device.

Next: [Audio](audio.md).
