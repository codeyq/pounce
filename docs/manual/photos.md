# Photos

[中文](zh-CN/photos.md) · [Contents](index.md)

Photos are chosen, developed and exported on the Photo page (`⌘6`), in the same project as the film. Nothing is written into the photo files: what you change is kept in the project, and every change can be undone.

## Albums

- Photos of the project that are in no album yet come into All photos when you open the page. **Import photos**, below the albums, brings more.
- A photo is the same in every album: what you change in one is changed in all. Only whether it is rejected belongs to the album. Taken out of an album and put back, it is as you left it.
- Camera RAW and the JPEG or HEIC that the camera wrote beside it are one photo. Settings › Appearance › RAW and JPEG are two photos shows both.
- A right press in the list makes a **New album**, also one of the chosen photos. Drag photos onto an album to add them. Albums can lie in bins.
- **Smart album**: search for something, then choose New smart album of this search. A press on it looks for the same in the open album.
- Cards of cameras stand in the list too: a press shows the card on the Media page, where it is copied and checked.
- **Write sidecar files** and **Read sidecar files** (menu of an album) exchange stars, labels, keywords, title, note, artist and copyright with other programs, as XMP files beside the photos. A sidecar of another program is not replaced.
- Photos bring the stars, labels, keywords and notes along that stand in their own files or sidecar files.

## Looking and choosing

The strip below (Photos) has all photos of the album. The filter in its header chooses by stars, label, camera, lens, edited or not, and has the order; the search takes the same words as that of the Pool, and also `edited:yes`, `set:yes` and `album:paris`.

### Keys

| Key | On the Photo page |
|---|---|
| `←` `→` | The photo before and the next one; with `⌘` the set before and the next one |
| `1` to `5` | Stars. The same key again takes them away |
| `6` to `9` | Label: orange, yellow, green, blue |
| `D` | Reject the photo in this album; again takes that back |
| `⌥⇧C` | All photos of the album; pinch for their size, double press to open one |
| `⌥C` | The chosen photos, or the set, beside each other |
| `C` | Compare with the photo as it came in |
| `H` | The mask that is chosen |
| `;` | The settings of the photo before |
| `⌘C` `⌥⌘V` | Copy the settings, and paste them onto the chosen photos; you are asked which |
| `⌘D` | A second copy of the photo, which is developed by itself |
| `V` | A new version of the look; `⇧V` `⌥V` go through them |
| `R` | Back to the photo as it came in |
| `⌘E` | Export again what was exported last |

## Sets

Photos of one burst can be developed as one. **Group photos that belong together** (header of the strip) finds photos that were taken one after the other, of the same thing, in the same light. Or choose photos and take Make one set from their menu.

- At the top of the Inspector you choose what a change is for: the **Set** or **This photo**. Every photo that changes has a line below it.
- A crop, a repair and what is said of a photo are always of that photo alone.
- Where the camera changed its exposure within a set, that is evened first.
- The number on the first photo folds the set.
- Take out of the set leaves the photo without the look of the set; Out of the set, as it looks now keeps it.

## Developing

Camera RAW begins with the tones and colours of the picture that the camera stored in the file, and without the coloured edges of its lens. As in the camera does that again.

| Tab | What is in it |
|---|---|
| Light | As in the camera, Auto, exposure, contrast, highlights, shadows, whites, blacks, midtone detail, curves |
| Colour | Look and its amount, white balance, temperature, tint, vibrance, saturation, black and white; Mixer: hue, saturation and luminance of eight colours; Grading: shadows, midtones, highlights, global |
| Detail | Sharpening with radius and masking, luminance and colour noise, AI noise reduction, texture, clarity, dehaze, vignette, grain |
| Frame | Crop, straighten, quarter turns, mirror; perspective; lens |
| Repair | [below](#repair) |
| Info | Stars, label, keywords, note, title, artist, copyright, and what the camera wrote. The magnifier beside a line finds the other photos with the same |

- The small lamps in the corners of the histogram say that shadows or highlights are clipped. Press one to see where.
- **White balance**: Auto, or the eyedropper on a place that should have no colour. Camera RAW also has Daylight, Cloudy, Shade, Tungsten, Fluorescent and Flash.
- **Crop**: press the title Crop. A corner keeps the shape, a side changes it, a drag beside the crop turns the photo. No corner is ever empty. `⎋` ends it.
- **Perspective**: Auto, Vertical, Horizontal and Full find the lines that should stand or lie; the two sliders set it by hand.
- **AI noise reduction** takes the noise out of camera RAW, on this Mac. It makes a new photo (`-NR.dng`) in front of the old one.

## Masks

A mask limits a change to a part of the photo. Press **+ Mask** and choose:

| | |
|---|---|
| Found in the photo | Sky, subject, background, people (everybody or one person, facial skin, eyes, eyebrows, lips, teeth), near and far |
| Drawn | Brush, gradient, ellipse |
| By value | Colour range, light range |

- The sliders now change this part; Whole photo goes back to all of it.
- `+`, `−` and `∩` add a part to the mask, take one out, or keep only where both are. A range can only narrow a mask or be taken out of it.
- Amount, Edge and Invert are below; Paint and Erase mend what was found.
- In a set, what is found is found in each photo; gradients and ellipses lie at the same place of each; what is painted is of one photo.
- Masks and repairs stay where they are on the photo when it is turned, mirrored or set straight.

## Repair

Choose **Remove**, **Heal** or **Clone**, press Paint over it, and press a spot or paint over a thing. `[` and `]` change the size. What was repaired stands in a list and as an outline in the photo: drag it, switch it off, delete it, or press Another result.

**Find dust** repairs the same place in every photo of the set. **Find red eyes** and **People in the background** look in this photo.

## One photo of several

Choose photos, or a photo of a set, and take one of these from the menu Merge (right press), or press Merge photos below the settings, which finds out what is meant.

| Command | What it makes |
|---|---|
| Merge to HDR | Different exposures of one view become one photo with the light of all of them. Needs camera RAW |
| Merge to panorama | Views that overlap become a wide one |
| Merge to HDR panorama | The same, of views with several exposures each |
| Merge focus | Views that are sharp in different places become one that is sharp everywhere |
| Merge to reduce noise | A burst becomes one photo with less noise |

What moved is taken from one of the photos. The new photo is a DNG beside the originals, stands at the head of their set, and is developed like camera RAW. It takes 6 bytes for each pixel: 145 MB for 24 megapixels. A set of different exposures says so on its first photo; a press merges it.

## Exporting

The button at the right end of the strip's header has the settings and exports the chosen photos or all that are shown.

- Presets: Full size; For the web, 2048 px; Small, 1200 px; For printing, 16 bit. Save as preset keeps your own.
- Formats: JPEG, HEIC, PNG, TIFF 16 and 8 bit, OpenEXR. Also the size, quality, colour space, sharpening for screens or paper, and a watermark.
- Names take `{name}`, `{n}`, `{date}`, `{rating}` and `{camera}`.
- Metadata: all, those of the camera only, or none. Where a photo was taken is left out, unless a command asks for it (`location`).
- An export never replaces an original, and never the export of another photo: where two photos have one name, the second file gets a number.
- Rejected photos are not exported, also when another program rejected them.

An album is a timeline in which every photo is a clip: effects of the album, adjustment clips and titles over a photo are in the export too.

## By command

```sh
pounce call photo '{"op":"edit","ids":["media:3"],"values":{"aspect":"4:5","straighten":1.5,"exposure":0.4}}' -p set.pounce
pounce call photo '{"op":"group","album":"Wedding","dry_run":true}' -p set.pounce
pounce call photo '{"op":"mask","ids":["media:3"],"part":"sky","values":{"exposure":-0.5}}' -p set.pounce
pounce call photo '{"op":"repair","album":"Wedding","how":"dust"}' -p set.pounce
pounce call photo '{"op":"merge","album":"Wedding","dry_run":true}' -p set.pounce
pounce call photo '{"op":"export","album":"Wedding","folder":"~/Out","format":"jpeg","within":{"long":3000}}' -p set.pounce
```

`point` changes one colour of a photo and what is like it. What is not there and what was not tried is in [Known limits](troubleshooting.md#photos).

Next: [Deliver](deliver.md).
