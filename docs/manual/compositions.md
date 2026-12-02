# Compositions

[中文](zh-CN/compositions.md) · [Contents](index.md)

A composition is a graph of nodes that makes one picture. It stands on the timeline as a clip, or works on a clip as an effect. Its nodes load recordings, timelines and stills, put them over each other, key, mask, warp, paint and draw; every parameter can have keyframes and expressions.

## Making one

1. Select a clip, go to Color (`⌘3`) and press the tab Composition above the nodes.
2. **New composition of the clip** makes one that looks as the clip does. **New composition as effect** adds one to the effects of the clip; its node Input is the picture of the clip.
3. Add (above the nodes, or a right press on the empty graph) has the kinds of nodes in groups, your macros and your own nodes.

`pounce call comp '{"op":"create"}' -p film.pounce` makes an empty one, which `place` puts on a timeline.

## The graph

![A composition: the graph, the viewer and a node](images/compositions.jpg)

- Press a node to see its parameters in the Inspector. `D` switches it off, `R` resets it, `⌫` takes it out and joins the wires, `⌘C` `⌘V` `⌘D` copy it. Drag a node onto a wire to put it there.
- Round ports carry pictures, triangles masks, a third kind outlines. A wire that does not fit is refused with the reason.
- **Group** (menu of a node) puts nodes into one; a double press opens it. Right-press a parameter of a node and choose Publish parameter: it stands in the Inspector of whoever uses the group or the composition. Published parameters, in the Inspector of the group, sets name, page, slider and order.
- **Save as macro** keeps a group for all projects, under Macros.
- **Instance**: the same node once more; what is set at one is set at all. Make independent lets it go on alone.
- **Versions** of a node are what else it can be set to; New version makes one, a choice in the menu changes to it.
- **Notes**, underlays and bookmarks stand beside the nodes; an underlay takes along what lies on it. Router and Mask Router are points of a wire.
- **Keep on disk** writes the pictures of a node into the cache, so that what lies before it is not made again (8 GB at most, the least used go first). A node that depends on the picture of the clip that the composition works on cannot be kept, and says so.

## Nodes

| Group | Nodes |
|---|---|
| Sources | Input, Media, Timeline, Color, Gradient (linear, radial, angle, diamond), Noise, Shape, Text, Background, Plasma, Fractal, Day Sky, and the generators |
| Merging | Merge (over, in, held out, atop, xor, under, plus and others, with blend modes), Multi Merge, Dissolve, Set Alpha, Alpha Multiply, Alpha Divide, Channels |
| Transform | Transform, Crop, Corner Pin, Plane, Resize, Letterbox |
| Colour | Colour, Matrix, Log, Gamut, Grade (a node of a grade) |
| Masks | Ellipse, Rectangle, Outline, Paint, Wand, Gradient, Range, Channel, Combine |
| Keys and mattes | Screen Key, Difference Key, Chroma Key, Luma Key, Ultra Key, Volume Key, Clean Plate; Matte, Despill, Light Wrap, Edge Colour |
| Time | Time Offset, Time Speed, Freeze, Echo, Time Stretcher, Frame Average, Keyframe Stretcher, Switch, Fields |
| Filters | Defocus, Variable Blur, Vector Motion Blur, Custom Convolution, Rank Filter, Erode / Dilate, Bump Map, Grain, and the picture effects |
| Shapes | Rectangle, ellipse, polygon, star, text and path as outlines; Outline Shape, Boolean, Merge Shapes, Transform Shape, Jitter, Shape Grid, Duplicate, Connect Lines, Draw Shape, Replicator, Pattern, Halftone |
| Warp | Grid Warp, Displace, Vector Distortion, Lens Distort (and back), Coordinate Space |
| Channels | Swizzle, Depth Mask, Relight, Cryptomatte |
| Paint, Custom | below |

- **Grid Warp**: its points are dragged in the viewer and can have keyframes.
- **Lens Distort** is calibrated by lines that are straight in the world: `comp` with `calibrate`.
- **Shape nodes** hand outlines on; Draw Shape makes a picture of them.

## Passes of 3D programs

`comp` with `passes` makes a loader for every layer of an OpenEXR file; depth, normals and vectors stay numbers. Depth Mask, Relight, Vector Motion Blur and Displace read them.

**Cryptomatte** makes mattes of things by their names: press a thing in the viewer to pick it, `⌥`-press to take it out. Names come from the manifest of the file; without one a thing is an id. Picture sequences work like movies.

## Paint

A Paint node holds strokes: a colour, a clone of another place, another picture, or an eraser. Draw in the viewer; a pen gives its pressure to width or opacity, `⌥` takes away. Strokes are written on by the share of their length, one after the other or together. A stroke can follow what lies under it: `motion_track` with `node`.

## Custom nodes

A Custom node works by a small program, typed in the Inspector under Program: one expression such as `a * 2`, or statements:

```
param gain = 1 in 0..4 "Gain";
let l = luma(a);
out = mix(l, a, gain);
```

`a`, `b` and `c` are the pictures of its inputs, `x` and `y` the place, `time` and `frame` the moment; `at(a, x, y)` and `near(a, dx, dy)` read another place. What `param` declares is a parameter with keyframes. `pounce call comp '{"op":"check"}'` lists the whole language. A program that is not sound keeps the node as it was and says where the fault is, with line and column. Programs end by themselves and read nothing but their pictures, values, place and time: no files, no network, no code of the graphics card. Save as own node keeps one for all projects.

## Looking at nodes

![Two viewers on nodes](images/node-viewers.jpg)

`Node viewers` (View, Toggles), or Show in viewer 1 and 2 in the menu of a node, opens two viewers. Each has buffers A and B with a line between them, one channel, the LUT of the viewer on or off, a part of the frame alone, a small second picture, and Flipbook, which makes the marked frames ahead (120 at most) and plays them. They show what the node makes, whatever comes behind it. For agents and scripts: `frame_get` and `frame_save` with `node`.

Keyframes of nodes are in the Keyframes panel, as rows, as curves and as a table (Keyframes as a table): a cell that is typed sets its keyframe. Reverse keyframes turns a movement round.

## Using a composition again

Several clips can use one composition. `comp` with `unique` gives a clip a copy of its own. Save as template keeps a composition in the Browser ([Editing in depth](editing.md), Titles).

## Known

- Rank Filter over 8 pixels and Replicator with very many copies are slow at 4K.
- A grid that folds over itself shows one of its sides.
- Calibration finds two numbers of the lens, not its centre.
- Fields are the lines of the picture that is made, not of the file.
- Keyframe Stretcher counts from the beginning of the composition: in a clip whose head was trimmed, or that shows a recording from a later frame on, it begins too early by that much.
- Strokes have no bitmap brushes.
- Particles, 3D, deep pictures and USD are not there.

Next: [Colour](color.md).
