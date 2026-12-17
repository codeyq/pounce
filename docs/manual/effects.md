# Effects

[中文](zh-CN/effects.md) · [Contents](index.md)

Effects of sound are in [Audio](audio.md), transitions in [Editing in depth](editing.md), keys and masks as nodes in [Compositions](compositions.md).

## Using them

![Effects in the Browser, and those of a clip in the Inspector](images/effects.jpg)

- The Browser has them under Effects. Hover to see one on the clip, double-press or drag to use it. Effects go on clips, video tracks, the whole timeline (as an adjustment clip or in its Inspector), groups of grades and nodes of a grade.
- In the Inspector they work from top to bottom. `D` switches one off, `R` resets it, `⌫` removes it, a drag changes the order. Every parameter can have keyframes.
- **Outlines** limit an effect to a part of the picture: ellipse, rectangle, face or drawn by hand. They lie on the picture of the clip and go with it when it is moved, and can follow what is in it ([Colour](color.md), Windows, outlines and tracking).
- Save as preset keeps one effect for all projects, Save all as preset a stack of them; they stand among the effects of the Browser. The settings of a section of the Inspector are kept and applied under Presets in its menu.
- Compare with `D`, or hold `P` for the picture without grades and effects.

## What there is

| Group | Effects |
|---|---|
| Blur | Gaussian, box, directional, radial, zoom, motion vector, lens blur, tilt shift, soft focus, synthetic focus |
| Sharpen | Sharpen, unsharp mask, detail recovery, motion deblur |
| Stylize | Mosaic, chromatic aberration, edge detect, posterize, mirror, invert, glitch, scanlines, kaleidoscope, threshold, JPEG damage, emboss, prism, surface graphic |
| Artistic | Pencil, watercolor, abstraction, halftone, dither, style transfer |
| Light | Glow, light rays, sky gradient, diffusion filter, lens flare, aperture diffraction, lens reflections, atmospheric haze, sky replacement, relight |
| Film | Halation, film grain, vignette, film look, old film, VHS tape |
| Time | Echo, smear, stop motion, time displacement |
| Distort | Lens distortion, corner pin, camera shake, warp (ripple, wave, pinch, twirl, fisheye, dent, vortex, ball), pin warp, curve warp |
| Colour | Tint, colour space transform, LUT, gamut compress, split tone, monochrome, colour compression |
| Matte and shape | Chroma key, luma key, shape mask, mask, matte tools, drop shadow, inner shadow, border, bevel and emboss, background fill, depth map, magnifier |
| Restore | Deband, dehaze, noise reduction, flicker removal, beauty, clarity, chromatic correction, dust removal, dead pixels, patch, frame repair, object removal, face retouch, face age |

A composition of your own can be an effect too ([Compositions](compositions.md#templates)), and so can a plug-in (below).

## By depth

![Haze by the depth of the clip](images/effects-depth.jpg)

Depth Map, Synthetic Focus, Atmospheric Haze, and Lens Blur with Focus Gradient set to By depth go by how near things are. Press Guess the depth in the effect first; it works on this Mac and looks at the whole clip.

The depth is a **guess from the pictures**: what moves more when the camera moves, what stands lower on the ground, what lies in haze. It orders things and measures no distances. Where nothing moves, nothing stands on a ground and there is no haze, it is little more than the place in the picture. It is made for recordings, not for titles, compositions and adjustment clips.

- **Synthetic Focus**: the focus is a point in the picture or a distance, with an aperture as an f-number and the shape of the blades. Keyframes on the point rack from one thing to the other.
- **Atmospheric Haze**: density, where it begins, height, colour, light from a side, halos, turbulence.
- **Depth Map** shows the depth, or makes a matte between two distances. In a grade, Depth window limits a node by it.

## Repairs

- **Dust Removal** finds specks that one frame has and the frames beside it have not, and takes them out; dark or bright dust alone, up to a size. Stamp marks: click a mark in the viewer to mend it in that frame, Shift-click takes a stamp away.
- **Dead Pixels**: Find dead pixels looks for pixels of the recording that stand out in every frame; they are filled from what is beside them.
- **Patch** covers what lies in its outline with another place of the picture, matched to its surroundings. The outline can follow the picture.
- **Frame Repair**: Replace this frame makes a frame from the good ones beside it; By says how.
- **Object Removal** takes out what lies in its outline (which can follow the picture), or people or things: press Find them. What other frames show behind it is put in its place; what no frame shows is made from what is around. Frames Away and Frames Looked At say how far it looks; it is slow.

## Surfaces, skies, faces, light

- **Surface Graphic**: Follow a surface, then click its four corners. It is followed as a mesh that bends, through the whole clip. Drop a medium on the effect: it lies on the surface, hidden by what passes before it. Show Mesh shows how it lies. What is too even to be followed is refused.
- **Sky Replacement**: Find the sky first; it is found on this Mac, also with clouds, at dusk and through an opening. Show Mask shows what was found. Find the sky once more finds a sky that an earlier version of Pounce found as this one does; undo brings the old one back. The new sky is made (colours, clouds) or a composition; the foreground takes its light. An outline that follows the picture takes the sky along.
- **Face Retouch**: Find the faces first (with the recognition of macOS). Skin, forehead, cheeks, eyes, lips, teeth, and the shape of the face. Nothing beyond the face changes.
- **Style Transfer**: the picture in the style of a model of your own: a Core ML model that makes a picture of a picture (`.mlmodel`; Create ML, which comes with Xcode, makes one from a painting). Bring it with Settings, Networks, Install a network…; without one the effect is not added, and Pounce has none of its own. The model sees the whole frame at its own size, so that the strokes of one for 512 pixels are coarse in 4K. Temporal Stability takes what it makes of the two frames on each side along the motion, so that the style does not flicker; Keep Colours changes only how bright things are. A project uses one style at a time. The content credentials of the film say that a model did it.
- **Face Age**: how old each face looks, by a network for it that somebody gave you (Settings, Networks, Install a network…). Pounce has none of its own and downloads none; without one the effect is not added. Find the faces first. Each face (up to four; Face 1 is the largest) has its own slider, from −100 (younger) to 100 (older); Show Mask shows each face in a colour of its own. Nothing beyond the faces changes. Where it is first added to a clip, the window reminds you to change how real people look only with their consent; the content credentials of the film say that a model did it. Not tried with a real network of ages: none comes with Pounce.
- **Relight**: up to three lights, as a picture or as a matte. The form of things is a **guess**: people and things from their outlines, the rest from the depth, which is guessed where the recording has none of its own. Press Guess the form first.

## Light

Glow, Halation and Light Rays find their threshold from the light of the clip. The number is in the Inspector and is measured again after a regrade; set it yourself and it stays. Light rays come from a point or a direction, from what is bright, from the coverage or from outlines.

**Aperture Diffraction** draws the star of a bright light after the blades of the aperture, **Lens Reflections** what a lens reflects of it (round, anamorphic or uncoated). In log and RAW recordings lamps are much brighter than white and the star is large; in footage made for a display it is faint.

## Moments

Echo shows earlier frames together (average, lighten, darken, behind), Smear draws them into each other, Stop Motion holds frames, Time Displacement takes every place of the picture from another moment. They read many frames: the first time after a jump takes longer. As nodes of a grade they do nothing and say so.

## Detail

- **Detail Recovery** brings back detail of a soft lens, of an enlarged picture or of texture alone, with a limit for rings and for noise. Method Classic is a filter; Neural is a small network that has seen what lenses and enlarging do to sharp pictures.
- **Motion Deblur** takes back blur along the movement. It is slow; a copy of the recording that has it is made by command and lies in `Deblurred`:

```sh
pounce call media_transcode '{"op":"start","ids":["media:1"],"deblur":50}' -p film.pounce
```

- **Shaky recordings** are steadied by Stabilise (menu Clip), not by an effect; its settings are in the Inspector under Stabilisation. Largest zoom is kept: where the shake, with the rows that are straightened, is more than that crop holds, the frame follows the camera a little there; zoom and roll are not cut back from moment to moment, so the picture does not breathe. A recording of a camera on a gimbal (DJI Osmo Pocket, the drones) is steadied by Position alone, as the gimbal holds its rotation; choose Position, rotation, size to steady those too. A rolling shutter is measured only where the whole picture agrees on it: a walk past things near and far is left as it was shot; give the readout in ms when you know it. A run of photos (a time-lapse) is not measured for a rolling shutter, as it moves between its pictures. Stabilise by recorded motion takes the turns that the camera recorded (Sony, DJI, GoPro, Insta360, or a `.gcsv` file beside the recording) with its lens and rolling shutter; a file without them says so. Rolling shutter of a recording that was turned a quarter is straightened with recorded motion only.
- **Lenses**: Straighten lines finds the distortion from lines in the picture, also a wave (barrel in the middle, less or pincushion at the corners), and sets Lens Distortion and Edge Distortion (Inspector, Lens). Save lens profile keeps both under the camera, lens and focal length that the file names, Apply lens profile uses them; of one lens the profile that was saved last is used. Where a file names a zoom and not its focal length, Pounce says so: look whether lines are straight. A profile also keeps the size and the frame rate it was made at: a camera can record a smaller part of its sensor in some (the Nikon Z f in 3840 x 2160 at 50 and 60). Of the Z f Pounce fits the profile to that part; of other cameras it says that the profile may not fit. No profiles come with Pounce.
- **Motion blur**: Motion Blur in the Inspector of a clip is that of its animated movement; the effect Motion Vector Blur blurs what moves in the footage itself.
- **Reframe** (menu Clip) makes keyframes that keep the subject in a frame of another shape.

## Covering faces, plates and screens

1. Select clips and run Cover faces, plates and screens (menu Clip). Pounce looks at every frame that a clip shows, also what its transitions show beyond its ends and what is inside of compound and multicam clips, and lists what it found: each person, each plate, each screen that shows something, with a picture for every time that it is seen. Perhaps a face is what was seen in one picture only; it is covered unless you leave it visible.
2. Press a row to leave it visible. The row above the pictures of one person leaves all of them visible that you have looked at. Look at each: Pounce tells people apart by their faces, and people who look alike can be taken for one. Who may be the same person has a row of their own, which says so, and is covered until you press it. What may be a screen, a sheet of paper, a poster or a sign stands as Perhaps a screen and stays visible until you press it.
3. Above the buttons stands what nobody looked at: clips whose media are offline, titles and adjustment clips, and people of whom no face was found (from behind, in a helmet). Press a line to go there.
4. Cover makes nodes with windows that follow what is covered. They are ordinary nodes, in one step of undo, and belong to the clip, not to its grade: clips that share a version of a grade have covers of their own, and another version, a pasted grade, a reset or switching the grade off leaves them. A grade that you copy to another clip takes none along. To uncover somebody, delete the node. A clip that was trimmed, retimed, copied, given a transition or changed inside since the list was made is not covered by that list: Pounce says so, and you find again.
5. After Cover Pounce looks at every finished picture and lists who is still seen and was not left visible, and what it could not judge. Press a row to go there. You can go on working meanwhile: a message says how it ended, and a clip in which somebody may be seen has a mark until you have looked there. If you move, zoom or lengthen a covered clip afterwards, a message says that its covers stayed or that it shows more; Check again looks at the pictures as they are now. If you change something while Pounce is still looking, it says so and looks again by itself. Undo a change and its mark goes too.
6. Look at every picture before you deliver. The same check runs by command; only a pass without pictures that were not judged is one:

```sh
pounce call privacy '{"op":"check","clips":["track:V1"],"kinds":["faces","plates","screens"]}' -p film.pounce
```

Once Cover was pressed every clip of the list knows which of its pictures were looked at, for faces, for plates and for screens, also one in which nobody was found. (A list in which nobody at all was found is not kept: find again after a change.) When it shows others later (longer, slipped, another angle, another recording in its place), Pounce says so at once, and a render does not start before you cover it again or check its finished pictures. The same goes for clips inside compound clips, and for covers whose nodes are switched off. Files of single clips get handles only where somebody looked. Clips that an earlier version of Pounce covered are named before a render: look at every picture, or cover them again.

A picture that is saved without grades (frame_save with bypass_grades) has no covers either.

Detectors miss things: faces from the side or blurred ones, faces that the edge of the picture cuts, faces smaller than 3 % of the height of the picture (32 points of 1080, 65 of 2160), unusual plates, plates narrower than about 46 points of the recording (1.2 % of the width in 4K, 2.4 % in HD), screens at a flat angle or smaller than 8 % of the picture, faint writing, letters under about four points. Look at wide shots yourself. They also take lit signs and framed pictures for screens. The list says what was found, not what is there. Looking for small faces takes time: a long timeline in 4K takes longer than it lasts; the progress is shown, and you can cancel.

## Plug-ins

Effects, transitions and generators of others, or of your own. A plug-in is a folder, or a single `.metal` file; [PLUGIN_FORMAT.md](../PLUGIN_FORMAT.md) says how one is written.

1. **Install a plug-in** (menu Pounce, Plug-ins, or Settings, Plug-ins) copies it into the library. **Follow a plug-in** leaves it where it is: what is changed there is seen within about a second, and while it has a mistake the last version without one is used.
2. **Review it.** Open it under Settings, Plug-ins: its description, its parameters and its kernels are shown. Press It is good. Before that it stands in the lists, cannot be chosen and is not drawn: Pounce has read its kernels and counted what they take, and nothing of them has reached the compiler. They are compiled when you press it, in a process of its own that is ended after 15 seconds or at 1 GB of memory; then the plug-in is refused, which its row says. A change of one character makes it a new one; for a plug-in that is followed, It is good, as it changes also holds for later changes.
3. Use it like the others: in the Browser, the menus of effects and the nodes, with rows, keyframes, presets and commands. Effects also go on grade nodes and into compositions.

- When an agent uses a plug-in that nobody has reviewed on this Mac, you are asked by its name.
- An update takes the place of an older version with the same first number (1.2.0 for 1.0.0). With another first number it stands beside it, and projects keep the one they were made with. Pounce refuses an older version in place of a newer one, and an update without a parameter that was there.
- A **sealed** plug-in shows no kernels. Its password is typed once on each Mac: Settings, Plug-ins, Open it.
- A project whose plug-in is not on this Mac opens, says so, keeps the values, and shows the picture without it; the check before a render names it. Packages and archives hold no plug-ins: install them on the other Mac.
- **DCTL files** of DaVinci Resolve are installed the same way. A file with `transform` of a pixel's colours (or of its three pictures) becomes an effect of the category Colour, named as the file; its controls (sliders, value boxes, check boxes, combo boxes) become its parameters. It works on the numbers of the working space, as a DCTL does on those of the timeline. What has no place here is said with the line: LUTs of the file, transitions, structures, macros with arguments, `#include`, loops without a known end.
- A plug-in works with its pictures and values alone. It reaches no files and no network. A heavy one can slow down playing and rendering.

```sh
pounce call fx '{"op":"new","to":"Mine.pounceplug","kind":"effect","name":"Mine"}'
pounce call fx '{"op":"install","path":"Mine.pounceplug","follow":true}'
pounce call fx '{"op":"add","target":"clip:8","type":"plug:own.mine"}' -p film.pounce
pounce call fx '{"op":"seal","path":"Mine.pounceplug","to":"Mine sealed.pounceplug","password":"a long word"}'
```

`new` makes a folder to begin with, `seal` a copy whose kernels are encrypted. A single `.metal` file can be added in one step: `fx` with `add`, `type` `shader` and `path`.

### OpenFX plug-ins

Image effects in the OpenFX format (versions 1.4 and 1.5) from `/Library/OFX/Plugins` and from folders you add under Settings, Plug-ins. A plug-in is a program of another maker: add only folders you trust, because whatever is in them may run. Only you can add a folder, agents and scripts cannot. Look for plug-ins (or `openfx` with `list`) looks at what is new in the folders; then the plug-ins are in the list of effects as `ofx:` and their name.

- Each effect runs in a process of its own. Pictures are handed over in shared memory; a plug-in that renders with Metal gets them as Metal buffers.
- A plug-in is an effect, a transition or a generator, as it says itself, and some are several of these: transitions are put on cuts and generators on tracks as those of Pounce are, with the type `ofx:` and the name.
- Its parameters are rows of the inspector like any other: keyframes, undo, commands. Its buttons are under them (or `openfx` with `press`). What a plug-in changes when you change a parameter is part of the same step of undo.
- An effect that takes a second picture has the row *Second Picture*: an item of the pool, shown frame by frame beside the clip and where the clip lies. Effects of tracks, groups and timelines have no second picture.
- While the effect is chosen, what the plug-in draws over the picture is shown in the viewer, and the pointer in the picture is the plug-in's; what it changes is one step of undo. Overlays that draw with OpenGL are not shown.
- A plug-in that asks for a colour space (OpenFX 1.5) gets its pictures in it, and Pounce converts what comes back.
- Pictures are handed over in 32 or 16 bit float; a plug-in that works on whole numbers gets 16 or 8 bit: what is brighter than 1 is cut off there.
- When a plug-in crashes or stands still for 20 seconds, the viewer shows the picture without its effect, the effect says why in the Inspector, and the plug-in is blocked until it changes or you allow it again (`openfx` with `allow`). Nothing is delivered without the effect: the check before a render names the plug-in, a render fails and names it, and a still is not saved.
- Not offered: plug-ins that need a third picture, that work without RGBA, and those for painting or retiming only. The list says why.
- Plug-ins of other makers have not been tried yet; the examples of the OpenFX project have.

```sh
pounce call openfx '{"op":"list"}'
pounce call fx '{"op":"add","target":"clip:8","type":"ofx:com.example.blur"}' -p film.pounce
```

## Networks

Neural NR of a node and Detail Recovery use small networks that come with Pounce and run on this Mac. Settings, Networks lists them, with what each is for, its licence and its size.

- **Install a network** takes a package (`.pouncenet`) that somebody gives you, or a Core ML model for Style Transfer (`.mlmodel`). One that was changed, or has no licence, is refused. The check mark uses it in the project that is open.
- A project that asks for a network this Mac does not have is shown with Pounce's own; the viewer and the render say so. A job with Stop if something is missing (Advanced) is not rendered then.
- Nothing is downloaded. To carry one to another Mac: `pounce call model '{"op": "write", "id": "…", "path": "…"}'`.

## Known

- Until the depth of a clip is guessed (recordings with depth of their own need no guess), the previews of effects that go by it show the clip as it is, and a render does not begin and names the clips.
- Tint, invert, posterize and edge detect may have another brightness in HDR than in SDR in some places, such as behind a LUT.
- Camera Shake may overshoot beside small bright lights.

Next: [Compositions](compositions.md).
