# Compositions

[中文](zh-CN/compositions.md) · [Contents](index.md)

A composition is a graph of nodes that makes one picture. It stands on the timeline as a clip, or works on a clip as an effect. Its nodes load recordings, timelines and stills, put them over each other, key, mask, warp, paint and draw; every parameter can have keyframes and expressions.

## Making one

1. Select a clip, go to Colour (`⌘3`) and press the tab Composition above the nodes.
2. **New composition of the clip** makes one that looks as the clip does. **New composition as effect** adds one to the effects of the clip; its node Input is the picture of the clip.
3. Add (above the nodes, or a right press on the empty graph) has the kinds of nodes in groups, your macros and your own nodes.

`pounce call comp '{"op":"create"}' -p film.pounce` makes an empty one, which `place` puts on a timeline.

## The graph

![A composition: the graph, the viewer and a node](images/compositions.jpg)

- Press a node to see its parameters in the Inspector. `D` switches it off, `R` resets it, `⌫` takes it out and joins the wires, `⌘C` `⌘V` `⌘D` copy it. Drag a node onto a wire to put it there.
- Round ports carry pictures, triangles masks; others carry outlines, particles, 3D scenes and materials. A wire that does not fit is refused with the reason.
- **Group** (menu of a node) puts nodes into one; a double press opens it. Right-press a parameter of a node and choose Publish parameter: it stands in the Inspector of whoever uses the group or the composition. Published parameters, in the Inspector of the group, sets name, page, slider and order.
- **Save as macro** keeps a group for all projects, under Macros.
- **Instance**: the same node once more; what is set at one is set at all. Make independent lets it go on alone.
- **Versions** of a node are what else it can be set to; New version makes one, a choice in the menu changes to it.
- **Notes**, underlays and bookmarks stand beside the nodes; an underlay takes along what lies on it, and a double press on its head chooses what lies on it; a double press on a note opens its text. Edit text in their menu changes what they say. Router and Mask Router are points of a wire.
- **Keep on disk** writes the pictures of a node into the cache, so that what lies before it is not made again (8 GB at most, the least used go first). A node that depends on the picture of the clip that the composition works on cannot be kept, and says so.

## Nodes

| Group | Nodes |
|---|---|
| Sources | Input, Media, Timeline, Colour, Gradient (linear, radial, angle, diamond), Noise, Shape, Text, Background, Plasma, Fractal, Day Sky, and the generators |
| Merging | Merge (over, in, held out, atop, xor, under, plus and others, with blend modes), Multi Merge, Dissolve, Set Alpha, Alpha Multiply, Alpha Divide, Channels |
| Transform | Transform, Crop, Corner Pin, Plane, Resize, Letterbox |
| Colour | Colour, Matrix, Log, Gamut, OpenColorIO, Grade (a node of a grade) |
| Masks | Ellipse, Rectangle, Outline, Paint, Wand, Gradient, Range, Channel, Combine |
| Keys and mattes | Screen Key, Difference Key, Chroma Key, Luma Key, Ultra Key, Volume Key, Clean Plate; Matte, Despill, Light Wrap, Edge Colour |
| Time | Time Offset, Time Speed, Freeze, Echo, Time Stretcher, Frame Average, Keyframe Stretcher, Switch, Fields |
| Filters | Defocus, Variable Blur, Vector Motion Blur, Custom Convolution, Rank Filter, Erode / Dilate, Bump Map, Grain, and the picture effects |
| Shapes | Rectangle, ellipse, polygon, star, text and path as outlines; Outline Shape, Boolean, Merge Shapes, Transform Shape, Jitter, Shape Grid, Duplicate, Connect Lines, Draw Shape, Replicator, Pattern, Halftone |
| Warp | Grid Warp, Displace, Vector Distortion, Lens Distort (and back), Coordinate Space |
| Channels | Swizzle, Depth Mask, Relight, Cryptomatte, Ambient Occlusion, Depth Fog, Position Matte |
| Optical flow | Optical Flow, Tween, Frame Repair, Smooth Motion, Vector Warp, Denoise Along Motion |
| Deep | Deep Read, Deep Merge, Deep Holdout, Deep Recolor, Deep Transform, Deep to Image, Deep to Points |
| File | Saver |
| Particles | Emitter, Image Emitter, Directional Force, Point Force, Vortex, Turbulence, Drag, Bounce, Flock, Spawn, Merge Particles, Draw Particles |
| 3D, Materials | below |
| Paint, Custom | below |

- **Grid Warp**: its points are dragged in the viewer and can have keyframes.
- **Lens Distort** is calibrated by lines that are straight in the world: `comp` with `calibrate`.
- **Shape nodes** hand outlines on; Draw Shape makes a picture of them.
- **Optical flow** works along the movement of a recording: Tween makes the moment between two frames, Frame Repair makes the frames that you list from the good ones beside them, Vector Warp moves a picture as its plate moves, so that paint stays where it was painted.
- **Saver** writes the picture it gets as numbered files (OpenEXR, TIFF, PNG or DPX): Write files in its menu. It hands the picture on.

## 3D scenes

Solid, Image Plane, Text 3D, Model, Point Cloud, Light, Surroundings and Camera stand in space; **Draw Scene** makes a picture of them, over what its port Below gets. When one is added from the menu it is joined to what is drawn. Merge 3D puts things together and places them as one.

- Space is measured in pixels of a 1080-line frame from its middle: x to the right, y down, z away. A thing that is turned by x faces up, by y to the right, by z it goes clockwise.
- A camera without keys stands where the frame is as large as it is. It has a field of view, a lens shift, a diameter of the lens (depth of field), and can look at a point. Without a camera the scene is seen from there too.
- Lights are suns, points, spots and light from everywhere, with falloff, soft shadows (Size of the light) and density. Surroundings light with a colour or with a picture: a panorama, twice as wide as high. A scene without light gets one, unless **A light when there is none** is off.
- **Draw Scene** has samples per pixel, reflections, depth of field, motion blur and other pictures of the scene: depth, normals, positions, texture places, things.
- Materials go into the port of a thing, or with **Give Material** onto all that comes through, or onto what is called so: Physical Material (colour, roughness, metal, height, normals, glow, coverage, each with a picture), Blinn, Phong, Unlit, **Shadow Catcher** (nothing but the shadow), **Camera Projection** (a picture through the eye of a camera), **Texture Map** (how a picture lies on a thing).
- A thing, a light, a camera or a material that is looked at alone is drawn by itself.

**Models** are files: FBX (7.0 and later), OBJ with its materials, PLY, glTF and GLB, USD (usd, usda, usdc, usdz) and Alembic (Ogawa). Meshes with the colours of their corners and two sets of texture places, materials with their pictures (as they are scaled, moved and repeated), the hierarchy and its animation, skins of glTF, FBX and USD, shapes that are blended (FBX, glTF, USD), places that move over time in USD and Alembic, instancers of USD and glTF, points, cameras (also those that zoom) and lights are read. Of USD, layers below, references, payloads, classes and the variants that are chosen are read too. A file whose time begins at a frame of its own (1, 1001) begins with that frame. What is left out is said. *Fit into* makes a model as large as is wanted, 0 leaves it as it is. A model that brings a camera can be seen from it (Its camera).

**Save camera** (menu of a camera, a model or Draw Scene) writes its way frame by frame as USD or glTF: y up, 100 pixels are one unit.

**USD scenes.** Of a USD file, **Variants** in the menu of its model lists every set of variants with its choices; the one that is drawn is ticked, pointing at another shows it in the viewer, choosing it draws it (one step of undo). Agents do the same with `comp op=variants`. MaterialX surfaces are read, in the file and in .mtlx files that it references: standard_surface, open_pbr_surface, gltf_pbr and UsdPreviewSurface, with their colour, metal, roughness, index of refraction, glow, opacity, normal maps and pictures (also through node graphs and as they are repeated), and nodes that compute: mathematics, mixes, ramps, colours and channels. Noises, coat, sheen, transmission and subsurface are not drawn, and that is said. Lights are drawn as the file has them: what each gives by its intensity, exposure, colour, colour temperature and size, falling off with the square of the distance; discs and rectangles shine to one side; cones and their softness; shadows that are off; a dome with its picture is what is around. The brightest light where the things are is a light of 1, the others as much more or less as the file says. Lights of meshes and portals, the focus of a light and shadows of a colour are not drawn. **Save scene** (menu of a thing, Merge 3D, a model or Draw Scene) writes what it holds as a USD file: meshes with their materials, lights, the camera, and what moves frame by frame; y up, 100 pixels are one unit. Pictures on surfaces go along, in a folder beside the file; a picture of the composition on a surface is not written.

**Track the camera of the footage** (menu of a Camera; `motion_track op=camera target=comp:5`) follows what can be followed in the footage and finds from it how the camera went, its field of view, how its lens bends lines, and the ground. With a composition as target it makes the camera, the points it was found by, and a scene over the footage; a thing at the origin stands on the ground. What moves by itself can be left out, a known field of view can be given. A camera that only turns is told: then there is no depth.

## Passes of 3D programs

`comp` with `passes` makes a loader for every layer of an OpenEXR file; depth, normals and vectors stay numbers. Depth Mask, Relight, Vector Motion Blur and Displace read them.

**Cryptomatte** makes mattes of things by their names: press a thing in the viewer to pick it, `⌥`-press to take it out. Names come from the manifest of the file; without one a thing is an id. Picture sequences work like movies.

**Deep pictures** of OpenEXR files have several samples at their depths in every pixel. Deep Read loads them, Deep Merge and Deep Holdout put them together without mattes, Deep to Image makes a picture of them. Ambient Occlusion, Depth Fog and Position Matte work with ordinary passes of depth and positions.

To hand shots to a compositor elsewhere, see [Deliver](deliver.md#visual-effects).

## Particles

Particles have wires of their own. An emitter makes them, the nodes behind it move them, Draw Particles makes a picture of them.

1. Add, Particles, **Emitter**: from a point, a line, a rectangle, an ellipse, a box or a sphere; how many a second or at the beginning, their life, direction, spread, speed, size, rotation and colour, each with how much it varies. **Image Emitter** lets them come out of a picture, with its colours.
2. Put behind it what happens to them:

| Node | What it does |
|---|---|
| Directional Force, Point Force, Vortex, Turbulence, Drag | Gravity and wind, a place that draws or pushes, a whirl, unrest, resistance |
| Bounce | They bounce off a floor, a box or an ellipsoid, from inside or outside |
| Flock | They keep apart, go along and stay together |
| Spawn | New ones come out of them, at their end or every so often |
| Merge Particles | Several streams become one |

3. **Draw Particles** draws them flat, or in space with a camera (field of view, position, distance, turn, tilt): soft, as dots, squares, streaks, or as the picture of the port Image of a particle; laid over or added as light. Below is the picture that they lie on.

The same Seed gives the same picture, in whatever order it is looked at and on every render. A stream is looked at through Draw Particles; its own nodes show nothing.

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

Several clips can use one composition. `comp` with `unique` gives a clip a copy of its own.

### Templates

A template keeps a composition for all projects. There are four kinds:

| Kind | The composition has | In the Browser under | By command |
|---|---|---|---|
| Title | a Text node | Titles | `title` with `template_apply` |
| Generator | no Input | Titles | `title` with `template_apply` |
| Effect | one Input | Effects | `fx` with `add`, `type` `template:Name` |
| Transition | two Inputs: the picture before and the one after | Transitions | `transition` with `set`, `type` `custom`, `template` |

Save as template (menu Clip, Titles and templates) keeps the composition of a clip as a title or generator ([Editing in depth](editing.md), Titles). Effects and transitions are kept by command:

```sh
pounce call comp '{"op":"template_save","comp":"comp:5","kind":"effect","name":"Frame","dur":3,"intro":0.5,"outro":0.5}' -p film.pounce
pounce call comp '{"op":"set","comp":"comp:6","node":"comp:6/2","values":{"stream":1}}' -p film.pounce
pounce call comp '{"op":"template_save","comp":"comp:6","kind":"transition","name":"Spin","dur":1}' -p film.pounce
```

- `stream` 1 makes an Input the picture after the cut.
- What is published stands as parameters, with keyframes, where the template is used.
- **Length**: `dur` is how long the composition is. A transition is fitted into its length. Of titles, generators and effects `intro` and `outro` stay as they were made, and what lies between is stretched.
- **Drop zones**: a Media node with `{"drop_zone":true}` (`comp` with `set`) is filled where the template is used: in the Inspector under Media zones for a clip, by `media` for effects and transitions. An empty one shows nothing.
- Update to newest template brings clips to the next version of their template, not effects and transitions: set those again.

## Known

- Rank Filter over 8 pixels and Replicator with very many copies are slow at 4K.
- A grid that folds over itself shows one of its sides.
- Calibration finds two numbers of the lens, not its centre.
- Fields are the lines of the picture that is made, not of the file.
- Keyframe Stretcher counts from the beginning of the composition: in a clip whose head was trimmed, or that shows a recording from a later frame on, it begins too early by that much.
- Strokes have no bitmap brushes.
- Particles whose nodes follow other parameters (expressions, published values) are worked out from their beginning for every picture, which is slow. At most 30,000 particles are drawn; a warning says when there are more. Flock with thousands of them is slow; a system that takes too long is worked out to a time and stands still there, and a warning says when.
- A scene is drawn by following rays: 32 samples of a frame of 1080 lines with two lights take some tenths of a second; more samples are cleaner and slower, and what asks for too many rays gets fewer. Two million triangles, 4096 things, 16 lights and 32 pictures on surfaces are drawn at the most; what is left out is said.
- Light does not go from one matt surface to another. Glass does not bend light.
- Of files: curves, compressed geometry of glTF (Draco, meshopt), Alembic files of the old kind (HDF5) and FBX before 7.0 are not read; skins of dual quaternions are moved as those of matrices; what shines through a material (transmission) and coats, sheens and iridescence of glTF materials are not drawn. The first animation and the first layer of it are shown.
- Letters that are pictures (emoji) have no body. Letters of bodies come and go as flat letters do, but are not blurred (Blur, Defocus).
- Deep pictures are worked out on the processor for every frame: large ones are slow.
- A Vector Warp over a long stretch moves a little away from its plate (about a quarter of a pixel after 37 frames).

Next: [Colour](color.md).
