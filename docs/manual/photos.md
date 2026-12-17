# Photos

[中文](zh-CN/photos.md) · [Contents](index.md)

Photos are chosen, developed and rendered on the Photo page (`⌘6`), in the same project as the film. Nothing is written into the photo files: what you change is kept in the project, and every change can be undone.

## Albums

- Photos of the project that are in no album yet come into All photos when you open the page. **Import photos** brings more; you can also drop photos onto the page.
- A photo is the same in every album: what you change in one is changed in all. Rejected in an album it is rejected there only; rejected in the Pool it is rejected in all albums. Taken out of an album and put back, it is as you left it.
- A photo that you place in a film comes as it is on the Photo page (camera RAW that is in no album: as its camera showed it), and what you change there afterwards is seen in the film too, until you change that clip in the film: from then on it is the film's. A cropped photo fills the frame as a photo of that shape would. Where it lies in the frame and when are always the film's.
- Camera RAW and the JPEG or HEIC that the camera wrote beside it are one photo. Settings › Appearance › RAW and JPEG are two photos shows both.
- A photo whose file is damaged says so in the viewer, also where a part of it can be seen.
- A right press in the list makes a **New album**, also one of the chosen photos. Drag photos onto an album to add them. `↩` or Rename in its menu renames an album, a double press opens it; Delete in its menu deletes it, and its photos stay in the project. Albums can lie in bins.
- **Smart album**: search for something, then choose New smart album of this search. It finds photos in all albums and says how many. A press on an album goes back to it.
- Cards of cameras stand in the list too: a press shows the photos of the card before they are copied. Those that are here already are grey. Give stars, leave photos out with `D`, choose a folder and an album at the right, then press **Copy photos**. Each copy is read back and compared; the photos stay on the card.
- **Write sidecar files** and **Read sidecar files** (menu of an album) exchange stars, labels, keywords, title, note, artist and copyright with other programs, as XMP files beside the photos. A sidecar of another program is not replaced.
- Photos bring the stars, labels, keywords and notes along that stand in their own files or sidecar files.

## From Lightroom

**Import from Lightroom…** (File › Import, and the Photo page while it has no album) opens a Lightroom Classic catalog (`.lrcat`) or a preset (`.xmp`). The catalog is only read; the photos stay where they are.

- Photos come in with their albums, stars, picked and rejected, labels, keywords, titles and captions, places on the map, virtual copies, stacks and edits. Photos that are in no collection get an album of their folder.
- A red label comes in as orange: Pounce has no red label.
- If photos are not where the catalog says, a message has **Choose their folder…**. A second import brings what was missing and changes nothing else.
- Edits look alike, not the same: the scales of the settings are estimates, and the camera profiles are other ones. A message names what could not be taken over, for example healed places, perspective or the rules of smart collections.
- A preset becomes a saved look.

**Take over Lightroom edits** (menu of a photo › Versions and looks) does the same with single photos. In Lightroom, first choose Metadata › Save Metadata to Files. What was done to the photo in Pounce is replaced.

## Shoot into an album

Connect the camera and let the transfer program of its maker store the photos in a folder. Then choose **Shoot into an album…** (File menu, or the context menu of the albums) and that folder.

- Photos that are written from then on come into the open album; without one, a new album has the name of the folder. An album that takes photos in has a camera as its icon.
- While you look at the newest photo, the next one is shown as soon as it is there. While you look at another one, nothing moves. What you are in the middle of is finished first: a title that you type, an open menu or window, a slider, the crop, a brush, several chosen photos. Then the newest photo is shown.
- A photo that is like the one before it joins its group and shares its edit; any other gets the settings of the one before.
- Where the camera sends a JPEG first and the RAW afterwards, the RAW takes its place and keeps the stars, the crop, repairs, masks and effects that you gave the JPEG. If you are typing its title or have its menu open, it waits until you are done. Each photo that comes is one step of Undo.
- A photo comes when it is complete: a RAW that is copied in over a network comes when all of it is there. A photo that its program writes again (its stars, for example) stays one photo.
- While another open project is in front, its photos wait and come when you go back. If the folder goes away (the card is pulled out), Pounce says so, and photos come again when it is back.
- Choose **Shoot into an album…** again to stop; closing the project stops it too. Photos that were in the folder before are left out. A project that is open to be looked at takes no photos.

### Connect a camera

**Connect camera** (File menu) uses a camera on a USB cable from the Photo page. Screen and camera recording has to be on in the settings, and no program of the camera's maker may be using it. Set the camera to the mode for computers (Sony: PC Remote).

1. Choose what the files are called (`{name}`, `{date}`, `{time}`, `{camera}`, `{counter:4}`; empty: as the camera names them) and a look that every photo gets, then **Connect**.
2. Set shutter, aperture, ISO, exposure compensation, white balance and focus. What the camera has in its own hands is greyed out.
3. **Live view** shows in the viewer what the camera sees. The buttons beside it focus nearer, by itself, and farther.
4. **Take photo**, or the button of the camera. Photos come into the open album as above. One that cannot be written into its folder is kept and written as soon as it can be; the panel says how many are. Disconnecting the camera, or quitting Pounce, first fetches what it has taken. While another project is open, photos stay in their folder; they come into the album when the first project is open again.

Live view and focusing from here work with Sony cameras that speak Camera Control PTP 3 (2020 and later). Other cameras take photos and have the settings that they offer by the standard (PTP). None of it has been tried with a real camera yet. Only you can connect a camera, see through it and take a photo.

## Looking and choosing

The strip below (Photos) has all photos of the album. The filter in its header chooses by stars, label, camera, lens, edited or not, and has the order. Filters add up; each that is on stands beside the search, and a press takes it away. A photo that leaves the filter because you rejected it or changed its stars makes room for the next one; `⌘Z` brings it back. The search takes the same words as that of the Pool, and also `edited:yes`, `group:yes` and `album:paris`. Flags (menu of a photo › Flags) are colours, as many as you like; they are set and cleared for all chosen photos, and the strip and the grid show them at the top left of a photo.

To choose among photos of the same thing, show them beside each other (`⌥C`):

- A press on the chosen photo, or `Z`, shows all of them at 100 % at the same place. They move together. The same again shows them whole.
- A star or `D` goes on to the next photo.
- `⎋` shows the chosen photo by itself.
- Of a group the sharpest photo is marked; the mark says why. Photos in which somebody has closed eyes say so, when that person has them open in another photo of the group. Nothing is chosen for you.

### Map

**Map** (`⌥⇧M`) shows the photos of the album where they were taken; those that lie close together are one mark with their number. A press on a mark chooses its photos (`⇧` adds them, `⌘` adds them or takes them out), a double press comes nearer. Drag or scroll to move the map, pinch or `⌥`-scroll to come nearer; **Show all of them** in its menu brings all of them into view. The filter and the search of the strip count here too, and the search finds photos by place: `place:yes`, `place:no`, `place:48.85,2.35` (within 10 km) or `place:48.85,2.35,50` (within 50 km).

Photos have the place that their camera wrote: phones, drones and cameras with a receiver. Other photos get one from the map's menu (right press):

- **Put the chosen photos here** places them where you pressed.
- **Places from a track…** reads GPX files of a phone, a watch or a receiver and places each photo where you were when it was taken: the chosen photos when several are chosen, else those of the album that have no place yet. The camera's clock is taken to be in the time zone that the photo names, else in that of this Mac. If it was set to another zone (say, it was not changed on a journey), choose that zone under **Camera clock** in the same menu: the photos of the last track are placed again by it, and the next track is read by it too (a command gives it as `offset`, in hours).
- **Forget where the chosen photos are** takes back what was placed here; what the camera wrote counts again. On the mark of a photo that is not chosen, the menu has the name of that photo, and **Forget this place** is about it.

Each is one step that `⌘Z` takes back. A sidecar (XMP) carries a place that was given here; rendered photos carry the place only when a command asks for it (`location`). With **Apple Maps on the photo map** switched on in Settings, Connections, the map is Apple Maps, fetched over the internet for the part that is seen (Apple learns roughly where the photos are). It is off at first; while it is off, or without a connection, there are only lines of latitude and longitude.

### Keys

| Key | On the Photo page |
|---|---|
| `←` `→` | The photo before and the next one; with `⌘` the group before and the next one |
| `1` to `5` | Stars. The same key again takes them away |
| `6` to `9` | Label: orange, yellow, green, blue |
| `D` | Reject the photo in this album; again takes it back, also when it was rejected in the Pool or by another program |
| `⌥⇧C` | All photos of the album; pinch for their size, double press to open one |
| `⌥C` | The chosen photos, or the group, beside each other |
| `Z` | The photo at 100 %, at the pointer; drag to move it; again shows it whole |
| `C` | Compare with the photo as it came in |
| `P` | Hide all edits; again shows them |
| `H` | The mask that is chosen |
| `;` | The settings of the photo before the first chosen one, onto all chosen photos |
| `⌘C` `⌥⌘V` | Copy the settings, and paste them onto the chosen photos; you are asked which. `↩` pastes, `⎋` takes it back |
| `⌘C` `⌘V` | Copy photos, and put them into another album |
| `⌘D` | A second copy of the photo, which is developed by itself |
| `V` | A new version of the look; `⇧V` `⌥V` go through them |
| `R` | Crop by hand; again ends it, the crop stays |
| `⌥⌘R` | Back to the camera's picture: the photo as it came in |
| `⇥` | The next slider |
| `⌘E` | Render again what was rendered last; the first time it shows the settings |
| `⌥6` | While soft proof is on: colours that are lost |
| `⌘P` | Print |

Keys for film, such as playing, cutting and placing, do nothing on this page. The line at the bottom says so, and names the key for photos where there is one.

## Groups

Photos of one burst can be developed as one. **Group photos that belong together** (header of the strip) finds photos that were taken one after the other, of the same thing, in the same light. Or choose photos and take Group › Make one group from their menu. A group of photos is what a group of clips is on the Edit and Colour pages: they share one grade.

- At the top of the Inspector you choose what a change is for: the **Group** or **This photo**. It stays as you set it while you go through the photos of the group. Every photo that changes has a line below it. With This photo chosen, what the group gives stands small beside the name of a slider.
- A look from **Looks**, pasted settings and Auto go to what you chose there too.
- A crop, a repair and what is said of a photo are of the photos that are chosen, not of their groups.
- Where the camera changed its exposure within a group, that is evened first.
- The number on the first photo folds the group.
- Drag a photo onto a group and it joins it; drag it out and it leaves. What will happen is said at the pointer.
- A dot beside This photo says that it differs from its group. Press the dot and it looks like the others again.
- Take out of the group leaves the photo without the look of the group; Out of the group, as it looks now keeps it.

### Several photos at once

Choose several photos, and every control of the Inspector changes all of them. One undo takes it back for all.

- `—` means that they differ. Drag the slider and each changes by the same amount; type a number and all get it.
- A double press on a look in **Looks** gives it to all of them.
- A mask changes together with the same mask of the others: sky with sky, a person with themselves. Gradients, ellipses, strokes and ranges go together where they are copies: made with several photos chosen, or pasted.
- A new mask comes into every chosen photo that has what it is of. A stroke of the brush is of the photo under it.

## Developing

Camera RAW begins with the tones and colours of the picture that the camera stored in the file, and without the coloured edges of its lens. As in the camera does that again.

| Tab | What is in it |
|---|---|
| Light | As in the camera, Auto, exposure, contrast, highlights, shadows, whites, blacks, midtone detail, HDR, curves |
| Colour | Profile and look, each with an amount; white balance, temperature, tint, vibrance, saturation, black and white; Mixer: hue, saturation and luminance of eight colours and of those you pick; Grading: shadows, midtones, highlights and global, each with hue, saturation and luminance |
| Detail | Sharpening with radius and masking, luminance and colour noise, AI noise reduction, enlarge, texture, clarity, dehaze, lens blur, vignette, grain |
| Frame | Crop, straighten, quarter turns, mirror; perspective; lens |
| Repair | [below](#repair) |
| Info | Rating, label, keywords, note, title, artist, copyright, versions, history, and what the camera wrote. The magnifier beside a line finds the other photos with the same |

Contrast and saturation have the numbers that they have on the Colour page: 0 is as it is, −100 is none, up to 100 on the slider and 700 typed.

- **History** (Info) lists what was done to the photo, newest first, also before the project was last opened. Point at a line to see the photo as it was then, press it to go back there. Nothing goes from the list, and `⌘Z` takes the step back. A photo in a group takes its group along; with This photo lit it leaves the group where the group looks different now. The last 100 steps of each photo are kept on this Mac, not in the project file.
- The small lamps in the corners of the histogram say that shadows or highlights are clipped. Press one to see where.
- **Highlights** brings back a bright sky, **Shadows** opens what is dark; pure white and pure black stay. **Whites** and **Blacks** move the two ends.
- **White balance**: Auto, or the eyedropper on a place that should have no colour. Where nothing in the photo is surely grey, Auto leaves it as shot and says so. Camera RAW also has Daylight, Cloudy, Shade, Tungsten, Fluorescent and Flash.
- **Crop**: press `R`, the button beside the title Crop, or the title. A corner keeps the shape, a side changes it, a drag beside the crop turns the photo. No corner is ever empty. Press a shape such as 5:4 again for the upright one. `R`, the button or the title again, `↩` or `⎋` ends it; the crop stays. Crop by hand ends Compare.
- **Compose**, under the shapes of the crop, places the crop of the shape that the photo has now where it lies best on what is in it (a photo that is not cropped gets one of its own shape, four fifths as wide and high, if a person or a thing stands out in it and no face is cut so): no face is cut in two, people are inside, and the main one is on a line of thirds or in the middle, a face about a third from the top.
- **Profile** (camera RAW): As in the camera, Neutral, the profile in the file, or a `.dcp` file that you import.
- **Point colour**: press the pipette in Mixer, then a colour in the photo. Its sliders change that colour and what is like it; Range says how much that is.
- **Perspective**: Auto, Vertical, Horizontal and Full find the lines that should stand or lie; the two sliders set it by hand. With **Draw lines**, draw two to four lines along what should stand or lie.
- **HDR** shows the light above white on a display that has it: clouds, snow in the sun, lamps. Everything darker stays as it is. HDR amount says how much. HEIC photos of phones that hold such light show it by themselves. Displays without it, and print, get the photo as it is with HDR off.
- **Lens blur** puts out of focus what is nearer and farther than the subject. Focus: the subject, or the place that you press in the photo. Aperture: round, or with 5 to 9 blades. In a group each photo finds its own subject.
- **AI noise reduction** takes the noise out of camera RAW, on this Mac. It makes a new photo (`-NR.dng`) in front of the old one.
- **Negative to positive** (menu of a photo, or menu Colour) turns photos or scans of film negatives into the scene. Each one is measured by itself: the film without picture at its edge, else its brightest part, is the base; its thinnest and densest parts are black and white. It is the first node of the photo, Negative, where Film (colour or black and white) and Scene range can be changed; everything else in Developing works on the positive. Press it again to take it away.
- **Enlarge to twice the size** makes a new photo twice as wide and high. After both, the new photo is the chosen one.

## Masks

A mask limits a change to a part of the photo. Press **+ Mask** and choose:

| | |
|---|---|
| Found in the photo | Sky, landscape (water, plants, buildings, mountains, ground), subject, background, object, people (everybody or one person, facial skin, all skin, eyes, eyebrows, lips, teeth, hair with a beard, clothes), near and far |
| Drawn | Brush, gradient, ellipse |
| By value | Colour range, light range |

- The sliders now change this part, texture, clarity, dehaze, sharpening, noise reduction and grain too; Whole photo goes back to all of it. **Reset the mask's settings**, at the end of + Mask, takes back what the chosen mask changes.
- `+`, `−` and `∩` add a part to the mask, take one out, or keep only where both are. A range can only narrow a mask or be taken out of it; a mask can have one of light and one of colour, and is where both are.
- While a mask is looked for, or waits for you to press or draw in the photo, the sliders wait too; Esc cancels it.
- `⌫` removes the mask that is lit; with none lit, the photo.
- Amount, Edge and Invert are below; Paint and Erase mend what was found. While you paint, Size, Softness and Flow are there too: Flow says how much of the mask one stroke makes.
- All masks of a photo stand below Group and This photo, each with its name.
- **Landscape**: water, plants, buildings, mountains or ground. Far hills with woods count as mountains, roads and snow as ground.
- **Object**: paint roughly over a thing, draw a line around it, or press it. A press takes what is there alone: the rider without the horse, the horse without the rider. Where a press can mean two things, one ball or all that lie together, **Another result** stands below the masks, with `1/2` beside it: it takes the other one, and pressed once more the first. `[` and `]` change the size of the brush. In a group it is found in each photo.
- **Light range**: drag the ends of the band between black and white, and the small handles that make them soft, or type the numbers from 0 to 100. **Colour range**: press a colour in the photo; the pipettes choose another one or add one, a press on a swatch takes it out. Width says how much is like it, Softness how it ends. The mask is shown while you drag.
- The menu of a mask (right press) renames, duplicates, inverts, copies, resets or removes it and switches it off. **Find again** finds what an earlier version of Pounce found once more, as this one finds it; undo brings the old mask back. `↩` renames it too; a double press opens it, as a press does.
- A chosen gradient has handles in the photo: at both ends, at its middle, and one that turns it.
- In a group, what is found is found in each photo; gradients and ellipses lie at the same place of each; what is painted is of one photo. **One person** is the same one in all of them, wherever they stand: press on somebody in any photo. Where they are not in a photo the mask is empty, and the mask's chip counts it (`4/5`). Hair, clothes and parts of the face of one person go along.
- Hold `D` while you paint: it takes away.
- Masks and repairs stay where they are on the photo when it is turned, mirrored or set straight.

## Repair

Choose **Remove**, **Heal**, **Clone** or **Red eye**, press Paint over it, and press a spot or paint over a thing. `[` and `]` change the size. What was repaired stands in a list and as an outline in the photo: drag it, switch it off, delete it, or press Another result. What you just painted is chosen: `⌫` removes it, `D` switches it off. A stroke over a good part of a thing, or over the head of somebody, removes all of it. If some of it stays, **Remove all of it** takes the rest as well. Where something goes on beyond the stroke and is cut off, the list says so: paint over the rest too. Where so much is replaced that it mostly leaves traces, the list says how much of the photo it is.

**Find dust** repairs the same place in every photo of the group. With **Show spots** they stand out. **Find red eyes** and **Find people in the background** look in the chosen photos.

## One photo of several

Choose photos, or a photo of a group, and take one of these from their menu (right press › Merge, denoise, enlarge), or press Merge photos below the settings, which finds out what is meant.

| Command | What it makes |
|---|---|
| Merge to HDR | Different exposures of one view become one photo with the light of all of them. Needs camera RAW |
| Merge to panorama | Views that overlap become a wide one |
| Merge to HDR panorama | The same, of views with several exposures each |
| Merge focus | Views that are sharp in different places become one that is sharp everywhere |
| Merge to reduce noise | A burst becomes one photo with less noise |
| Merge to star trails | Many photos of the night sky, taken one after the other from where the camera stands, become one in which the stars draw lines. The sky stays as calm as the mean of all of them |
| Merge to long exposure | Water and clouds become soft, as in one long exposure; photos taken by hand are laid on each other first |
| Merge to remove people | Three or more photos of one place become one without those who walked through it |

What moved is taken from one of the photos. The new photo is a DNG beside the originals, stands at the head of their group, and is developed like camera RAW. It takes 6 bytes for each pixel: 145 MB for 24 megapixels. A group of different exposures says so on its first photo; a press merges it.

## Rendering

The button at the right end of the strip's header, and **Render photos…** in the menu of a photo, show the settings; **Render n photos…** asks for the folder and puts a job of the chosen photos, or of all that are shown, into the render queue, the same queue as films. It is rendered in its turn: the Deliver page shows it as a card with the number of photos, the folder and how far it is, and its Inspector shows what it writes, which can be changed while it waits. The queue can be shown on the Photo page too (`⌥⌘8`): its new job is all photos of the open album. `D` disables it, as any job. `⌘E` queues the last one again, into the same folder. Undo leaves the queue alone: `⌘Z` after that takes back your last change of a photo, and the job stays.

- Presets: Full size; For the web, 2048 px; Small, 1200 px; With a border, 2048 px; For printing, 16 bit. Save as preset keeps your own.
- Formats: JPEG, HEIC, AVIF, PNG, TIFF 16 and 8 bit, OpenEXR. A JPEG or HEIC of an HDR photo shows its light on HDR displays and is an ordinary picture everywhere else; HEIC, AVIF, PNG and TIFF can also be HDR PQ or HLG. Also the size (choose one, or type the long side in pixels), quality, colour space, sharpening for screens or paper, and a watermark.
- **Border**: a white or black strip below the photo, a white or black border around it, the photo itself out of focus behind it, or the edge of an instant film. Camera, lens, focal length, aperture, shutter, ISO and date are written on it as the photo has them; a small picture shows how it will look. The photo keeps all of its pixels, and the size that you choose is that of the whole. A photo with a border is written without HDR light.
  - **Aspect** makes photo and border together 1:1, 4:5, 3:4, 9:16 and so on, without cropping anything.
  - **Text** replaces what is written: `{camera}`, `{lens}`, `{focal}`, `{aperture}`, `{shutter}`, `{iso}`, `{date}`, `{time}`, `{title}`, `{artist}` and `{name}` stand for what the photo has, `|` begins the next line (on a strip: left, below it, right, below it), `none` writes nothing.
- Names take `{name}`, `{n}`, `{date}`, `{rating}` and `{camera}`.
- Metadata: all, those of the camera only, or none. Where a photo was taken is left out, unless a command asks for it (`location`).
- Rendering never replaces an original, and never the file of another photo: where two photos have one name, the second file gets a number.
- Rejected photos are not rendered, also when another program rejected them.
- A photo whose file is missing or damaged is named; the others are rendered.

An album is a timeline in which every photo is a clip: effects of the album, adjustment clips and titles over a photo are in the file too.

### Soft proof

Soft proof (menu of a photo › Print and proof) shows the photo as it will be in sRGB, Display P3 or Adobe RGB, or on the paper of a printer whose profile this Mac has. `⌥6` then marks the colours that are lost. A label above the photo says that it is on; a press on the label ends it.

### Printing

`⌘P` prints the chosen photos or all that are shown: one on a page, a contact sheet with as many columns and rows as you choose, or a **Book**. A book has the first photo on its cover with a title below it: the name of the album, smart album or view that is shown, unless you type another in **Title**. Then come one or two photos on a page in the order in which they are shown: two that lie one above the other, others side by side, and a photo with four or five stars on a page by itself. The title of a photo stands below it, on more lines where it is long, and the pages are numbered. Names in every language are printed in fonts of this Mac that have their letters; a letter that no font has (an emoji) is left out, and the finished job says which. Chinese characters take the forms of their language: Japanese ones where the words have kana or Pounce is in Japanese, Korean ones where they have Hangul or Pounce is in Korean, else Chinese ones. Words written from the right stand at the right. A book is 21 × 21 cm unless you choose another paper. Choose the paper, the margin and the profile of the printer, then **Print…** or **Save PDF…**. Rejected photos are not printed.

### Collages

**Collage…**, in the menu of a photo and in menu File, puts 2 to 30 photos into one picture: the ones that you chose, or all that are shown. They are laid out so that as little as possible is cut off, in their order. Choose the aspect (3:4, 1:1, 4:5, 9:16, 4:3, 16:9, a long picture with all of them below one another, or as the photos make it), the gap, round corners and a white or black background; the popover shows the result. Save collage… writes a JPEG, PNG or TIFF of 3000 pixels.

**Split into nine…**, beside it, cuts each chosen photo into nine square pictures (`name_1.jpg` to `name_9.jpg`, row by row) in a folder that you choose. Posted in that order they are one large picture. The middle of the photo is used: crop it first where something else matters.

**ID photo…** makes photos for passports, visas, licences and forms out of chosen portraits. The person is cut out, put upright before white, blue or red, and the head gets the size that is asked for; you see it before you save. A sheet of 6 × 4 inches for printing can come with it. The person should look into the camera, with the shoulders in the picture. Whether an office takes the photo it decides itself.

**Web gallery…** writes a folder with a page for the web: `index.html`, the photos large (2048 pixels on the longer side) and small, numbered. The page shows them side by side and, pressed, one by one (arrow keys, Esc, swiping on a phone). It works from a disk or on any web server and fetches nothing; the pictures say nothing of the camera or of where they were taken. Below each photo stands its title, if it has one.

**Save cutout…** cuts people out of each chosen photo, or the things that stand out of it where nobody is, and saves them as PNG files that are transparent around them.

**Cover faces and plates** makes faces and number plates in the chosen photos unrecognisable, and looks at the finished photos. The message names the photos in which somebody is still seen, those with people of whom no face was found (from behind, in a helmet), and those that could not be read. Look at the photos before you share them: faces from the side, faces smaller than 3 % of the height and unusual plates may be missed. One undo takes it away.

## By command

```sh
pounce call photo '{"op":"edit","ids":["media:3"],"values":{"aspect":"4:5","straighten":1.5,"exposure":0.4}}' -p set.pounce
pounce call photo '{"op":"group","album":"Wedding","dry_run":true}' -p set.pounce
pounce call photo '{"op":"mask","ids":["media:3"],"part":"sky","values":{"exposure":-0.5}}' -p set.pounce
pounce call photo '{"op":"repair","album":"Wedding","how":"dust"}' -p set.pounce
pounce call photo '{"op":"merge","album":"Wedding","dry_run":true}' -p set.pounce
pounce call photo '{"op":"locate","album":"Wedding","track":["~/walk.gpx"]}' -p set.pounce
pounce call render '{"op":"add","photos":"Wedding","path":"~/Out","preset":"web","values":{"within":{"long":3000}}}' -p set.pounce
pounce call photo '{"op":"take_over","path":"~/Pictures/Photos.lrcat","dry_run":true}' -p set.pounce
pounce call photo '{"op":"print","album":"Wedding","path":"~/Out/sheet.pdf","columns":4,"rows":5}' -p set.pounce
```

`point` changes one colour of a photo and what is like it. What is not there and what was not tried is in [Known limits](troubleshooting.md#photos).

Next: [Deliver](deliver.md).
