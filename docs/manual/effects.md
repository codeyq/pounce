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
| Stylize | Mosaic, chromatic aberration, edge detect, posterize, mirror, invert, glitch, scanlines, kaleidoscope, threshold, JPEG damage, emboss, prism |
| Artistic | Pencil, watercolor, abstraction, halftone, dither |
| Light | Glow, light rays, sky gradient, diffusion filter, lens flare, atmospheric haze |
| Film | Halation, film grain, vignette, film look, old film, VHS tape |
| Time | Echo, smear, stop motion, time displacement |
| Distort | Lens distortion, corner pin, camera shake, warp (ripple, wave, pinch, twirl, fisheye, dent, vortex, ball), pin warp, curve warp |
| Colour | Tint, colour space transform, LUT, gamut compress, split tone, monochrome, colour compression |
| Matte and shape | Chroma key, luma key, shape mask, mask, matte tools, drop shadow, inner shadow, border, bevel and emboss, background fill, depth map, magnifier |
| Restore | Deband, dehaze, noise reduction, flicker removal, beauty, clarity, chromatic correction |

A composition of your own can be an effect too.

## By depth

![Haze by the depth of the clip](images/effects-depth.jpg)

Depth Map, Synthetic Focus, Atmospheric Haze, and Lens Blur with Focus Gradient set to By depth go by how near things are. Press Guess the depth in the effect first; it works on this Mac and looks at the whole clip.

The depth is a **guess from the pictures**: what moves more when the camera moves, what stands lower on the ground, what lies in haze. It orders things and measures no distances. Where nothing moves, nothing stands on a ground and there is no haze, it is little more than the place in the picture. It is made for recordings, not for titles, compositions and adjustment clips.

- **Synthetic Focus**: the focus is a point in the picture or a distance, with an aperture as an f-number and the shape of the blades. Keyframes on the point rack from one thing to the other.
- **Atmospheric Haze**: density, where it begins, height, colour, light from a side, halos, turbulence.
- **Depth Map** shows the depth, or makes a matte between two distances. In a grade, Depth window limits a node by it.

## Light

Glow, Halation and Light Rays find their threshold from the light of the clip. The number is in the Inspector and is measured again after a regrade; set it yourself and it stays. Light rays come from a point or a direction, from what is bright, from the coverage or from outlines.

## Moments

Echo shows earlier frames together (average, lighten, darken, behind), Smear draws them into each other, Stop Motion holds frames, Time Displacement takes every place of the picture from another moment. They read many frames: the first time after a jump takes longer. As nodes of a grade they do nothing and say so.

## Detail

- **Detail Recovery** brings back detail of a soft lens, of an enlarged picture or of texture alone, with a limit for rings and for noise. It is a filter and invents nothing.
- **Motion Deblur** takes back blur along the movement. It is slow; a copy of the recording that has it is made by command and lies in `Deblurred`:

```sh
pounce call media_transcode '{"op":"start","ids":["media:1"],"deblur":50}' -p film.pounce
```

- **Shaky recordings** are steadied by Stabilise (menu Clip), not by an effect; its settings are in the Inspector under Stabilisation. Rolling shutter of a recording that was turned a quarter cannot be straightened.
- **Lenses**: Straighten lines finds the distortion from lines in the picture. Save lens profile keeps it under the camera, lens and focal length that the file names, Apply lens profile uses it. No profiles come with Pounce.
- **Motion blur**: Motion Blur in the Inspector of a clip is that of its animated movement; the effect Motion Vector Blur blurs what moves in the footage itself.
- **Reframe** (menu Clip) makes keyframes that keep the subject in a frame of another shape.

## Covering faces, plates and screens

1. Select clips and run Cover faces, plates and screens (menu Clip). Pounce looks at every frame and lists what it found, with pictures: each person, each plate, each screen that shows something.
2. Press a row to leave it visible. What may be a screen, a sheet of paper, a poster or a sign stands as Perhaps a screen and stays visible until you press it.
3. Cover makes a node for each with a window that follows it. They are ordinary nodes, in one step of undo.
4. Look at every picture before you deliver. The check finds what can still be seen, and says which pictures it did not judge and why; only a pass without them is one:

```sh
pounce call privacy '{"op":"check","clips":["track:V1"],"kinds":["faces","plates","screens"]}' -p film.pounce
```

Detectors miss things: faces from the side, small or blurred ones, unusual plates, screens at a flat angle, faint writing, letters under about four points. They also take lit signs and framed pictures for screens. The list says what was found, not what is there.

## Known

- Until the depth of a clip is guessed, the previews of effects that go by it show the clip as it is, and a render does not begin and names the clips.
- Tint, invert, posterize and edge detect may have another brightness in HDR than in SDR in some places, such as behind a LUT.
- Camera Shake may overshoot beside small bright lights.

Next: [Compositions](compositions.md).
