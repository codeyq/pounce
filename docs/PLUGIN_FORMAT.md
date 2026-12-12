# Plug-ins of pictures

A plug-in is a folder (or one `.metal` file). It becomes an effect (of clips, tracks, the timeline, grade nodes and compositions), a transition or a generator, with the parameters, keyframes, commands and rows of the built-in ones. `fx(op=new, to="/…/Mine.pounceplug", kind=effect)` writes one to begin with; `fx(op=install, path)` brings it into Pounce; a person reviews it there before it is drawn. With `follow=true` it stays where it is and what is changed there is seen within a second.

## The folder

```
Soft Bloom.pounceplug/
  plugin.json
  kernels.metal
```

`plugin.json`:

| Field | What |
|---|---|
| `pounce_plugin` | `1`, the format |
| `id` | lower-case words with points: `org.example.bloom` |
| `version` | three numbers: `1.0.0`. The same first number stays compatible: no parameter goes or changes its type, its unit or the order of its choices. Another first number is another plug-in beside it: projects name `plug:org.example.bloom@1` |
| `kind` | `effect`, `transition`, `generator` |
| `name`, `about` | `{"en": …, "zh": …}`; `about` may be left out |
| `author`, `license` | text |
| `category` | effects: blur, sharpen, stylize, light, film, distort, color, matte, restore, art; transitions: dissolve, wipe, motion, light, stylize; generators: color, texture, test, utility |
| `light` | effects: `scene` (default: in the light of the scene, before the picture is made for a display) or `display` (on the finished picture) |
| `alpha` | `true`: an effect that decides how much of the picture there is |
| `animates` | `true`: it moves by itself |
| `params` | list, at most 64 (below) |
| `groups` | `{"look": {"en": …, "zh": …}}` |
| `kernels` | files, default `["kernels.metal"]` |
| `passes` | list, at most 8 (below); left out: one, the function `shade` of all pictures of the plug-in |

A parameter: `id`, `name` (`{"en", "zh"}`), `type` (`float`, `int`, `bool`, `choice`, `angle`, `color`, `vec2`, `vec3`, `vec4`), `default`, `min` and `max` (numbers and vectors), `slider` (`[from, to]`), `unit` (`%`, `px@1080`, `°`, `Hz`, `s`, `stops`, `dB`), `choices` (`[{"id", "name": {"en", "zh"}}]`), `group`. Every effect has `mix` besides.

A pass: `kernel` (a function), `inputs` (names of pictures: `source` of an effect, `from` and `to` of a transition, and the names of passes before), `name` (default: that of its function), `scale` (of the frame, 1/64 to 1; the last one has 1). The picture of the last pass is the result. Passes that are sealed lie in `kernels.sealed` instead of the files.

**DCTL.** A DCTL file of DaVinci Resolve is a plug-in too: its `transform` (of the colours of a pixel, or of its three pictures) is written anew in the part of Metal below, `DEFINE_UI_PARAMS` become parameters, macros without arguments are put in. It is reviewed and bounded as any kernel; what has no place is told with its line.

**One file.** A `.metal` file is a plug-in too: its first comment may hold the same object, in braces; without one it is an effect without parameters that is called as its file.

## Kernels

Kernels are written in a part of the Metal shading language. A pass is a function that gives the pixel:

```metal
float4 shade(Pixel at, constant Params &p, Picture source) {
    float4 sum = 0.0;
    const int r = clamp(int(p.radius * at.px), 0, 32);
    for (int i = -r; i <= r; i++) { sum += source.sample(at.uv + float2(i, 0) / at.size); }
    return sum / float(2 * r + 1);
}
```

- `at.uv` (0 to 1), `at.position` (pixels), `at.size` (of the picture that is made), `at.px` (pixels of one pixel of a 1080-line frame), `at.time` and `at.frame` (of the clip), `at.progress` (of a transition as its course has it; of a generator how much of the clip is over), `at.seed`.
- `p.<parameter>`: `float`, `int` (also of a choice: which one, from 0), `bool`, `float2` to `float4`; an angle in degrees; a colour as code values of the picture, not premultiplied.
- A picture is premultiplied, in code values: `sample(uv)`, `sample_zero`, `sample_repeat`, `sample_mirror` (between its pixels), `read(int2)`, `width()`, `height()`.
- Types: `bool`, `int`, `uint`, `float` (`half` is counted as `float`), their vectors, `float2x2` to `float4x4`, arrays with a length. Functions of one's own (`thread float3 &x` for what they set), `constant` values, `const`, `constexpr`, `auto`.
- Functions: those of `metal_math` and `metal_geometric` for floats (`sin` … `smoothstep`, `dot` … `reflect`, `clamp`, `mix`, `select`, `any`, `all`, `transpose`, `determinant`), and of Pounce `luma`, `straight`, `premultiplied`, `to_linear`, `from_linear`, `to_rec709`, `from_rec709`, `white()`, `grey()` (the code of white and of mid grey), `noise2`, `noise3`, `random2`, `random3`, `rotate2`.
- A loop is written `for (int i = a; i < b; i++)`, with an end that is known from the limits of parameters, `const` values, `clamp`, `min` and `max`; at most 1024 steps.
- There are no pointers, attributes, structures, templates, `while`, preprocessor or recursion. What is not set is zero, an index stays inside of what it counts, a whole number divided by zero is zero.
- A pixel takes at most 1,000,000 operations and 2,048 readings of pictures in all passes. One operation is what an addition of two floats takes; what else there is counts as what it takes on Apple graphics processors: a division 7, `sin` 18, `pow` 22, a whole number that is divided 72 (14 by a number that is written out), a place of an array as many as lie in it by three and, where the arrays of a function have more than 256 bytes, hundreds to thousands (a sixteenth of that where the place is the same for every pixel: a number that a loop counts, a parameter), a place of a `constant` array 30 to 96. Locals cost more where a function holds more than 96 numbers at a time. `fx(op=list)` says what a plug-in takes.
- Plug-ins that together take too long for one picture are left out from there on, and that is said. What takes long is drawn in parts, so that the display has its turn in between.

- A kernel has at most 20,000 parts when every call is written out, which the compiler does: one for each operation, value and statement, and more for what is written out to more: `to_linear` and `from_linear` 150, `noise3` 50, `noise2` 15, `random2`, `random3` and `rotate2` 8; for each of their numbers `asin` and `acos` 15, `sin`, `cos`, `tan` and `atan2` 4, `atan`, `sinh`, `cosh` and `smoothstep` 2, a multiplication of whole numbers 2; for each number of a matrix 4 when it is multiplied, 3 when it is transposed, 1 when it is added; a determinant 16, 48 or 150 by its size; a column of a matrix by a number that is not written out 150, and 300 where it is set.

What is wrong is told by file, line, column and kind.

## Review

A plug-in is drawn when a person has reviewed exactly what it is on this Mac (Settings, Plug-ins; `fx(op=review)` at the terminal). Until then its kernels are read and bounded, and the compiler does not see them: installing it, following it and rehearsing that say what was found in reading. At the review they are compiled in a process of its own, which is ended after 15 seconds of processor time or at 1 GB of memory; a plug-in that is not compiled in that is not reviewed. A change of one that is followed and reviewed as it changes is compiled in the same way before it is drawn. One that differs in a sign is another one. One that is followed can be reviewed together with what is written there later. A project that names a plug-in which is not here, was not reviewed or is sealed opens, says so, keeps it, and shows the picture without it; a render finds it as an error.

## Sealing

`fx(op=seal, path, to, password)` writes a copy whose kernels are encrypted (AES-256, key by PBKDF2 with HMAC-SHA-256, 600,000 rounds, and a mark over the data). They are drawn where the password was given once (`fx(op=install, password)`, or in Settings) and shown nowhere. What the password made is kept in the library of this Mac, the password is not.
