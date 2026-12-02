# Media

[中文](zh-CN/media.md) · [Contents](index.md)

## Importing

- `⌘I` (Import media), or drop files and folders on the window. Files stay where they are; folders become bins. What is refused is named with its reason.
- Numbered pictures are stills. Import as sequence makes one clip of them, and Stills as one clip of those that are in the Pool already. OpenEXR and DPX in numbers, and photographs taken at equal intervals, are one clip by themselves.
- Recordings that a camera wrote in several files are one item ([Formats and cameras](formats.md)).
- **Watch folder** (File, Import): what is written into this folder from now on is imported, each file once, when it has not changed for two seconds. The same command ends it.

## Copying cards

- **Copy and import** (Media page) copies a card with all its companion files, reads every copy back, compares checksums and writes a list of them (`.mhl`). Nothing is overwritten. When the result does not say that everything was read back, do not erase the card.
- **Ingest presets** (File): where to copy, the subfolder, new names, the bin, keywords, scene, colour space or LUT, and proxies. Names take words in braces such as `{date}`, `{camera}`, `{card}`, `{counter:3}`. What lies beside a recording is renamed with it. Choose the preset beside Copy to on the Media page. When a camera card is connected, Pounce says so, and Copy card with preset copies it.
- **Verify copies** (File) holds the files of a folder against its list: which ones changed, are gone, or are in no list.
- Copies on several disks at once, and rules such as another colour space for one camera, are set by command and kept in the preset. Whole paths are wanted:

```sh
pounce call media_manage '{"op":"ingest_save","name":"Two disks","values":{"to":"/Volumes/A","also":["/Volumes/B"],"rename":"{date}_{counter:3}","bin":"Rushes/{date}"}}'
pounce call media_manage '{"op":"ingest","preset":"Two disks","paths":["/Volumes/CARD"]}' -p film.pounce
```

Picking from the photo library of the system is not there.

## What is known of a recording

![The Pool as a table, and what the camera wrote](images/metadata.jpg)

- The Inspector, tab Metadata, shows what the camera wrote: camera, lens, recording format, shutter, white balance, ISO and so on, as far as the file has it.
- A recording that the camera made upright or upside down is shown as it was meant. Rotation turns it further. Stabilising, tracking, masks and faces look at the picture as it is shown; what an earlier version measured of a turned recording has to be measured again.
- **Fields of one's own** (Inspector of the project): text, number, date, choice or checkbox. They are filled in for one or several items in the Inspector, and are found (`field:mood=calm`), burned in and used in names (`{mood}`) like the others.
- **Export metadata** (File, Save) writes a list (CSV), **Import metadata** (File, Import) reads one: its rows are matched by file, name, timecode or reel, and what would change is shown before anything is written. Rows that fit nothing are named.

## Bins

![A smart bin with its rules](images/smart-bin.jpg)

- Bins hold items, timelines and other bins. A smart bin is a search that keeps itself up to date; its rules are rows in the Inspector, with and, or and not.
- **Automatic smart bins** makes bins by camera, day, colour space, rate, keyword, who speaks, what is seen, unused and offline, as far as there is something for them.
- **Open bin in window** (menu of a bin) shows a bin beside the Pool, with a view, a sorting and a filter of its own.
- **Shared bins** are seen by every project of this Mac, for example music and logos. They remember the files with what is known of them, and LUTs and presets; the files stay where they are. They are used by command:

```sh
pounce call shared_bin '{"op":"create","bin":"Music"}'
pounce call shared_bin '{"op":"add","bin":"Music","ids":["media:1"]}' -p film.pounce
pounce call shared_bin '{"op":"use","bin":"Music"}' -p other.pounce
```

## Finding

The search of the Pool takes words, and fields such as `cam:zf`, `space:nlog`, `used:0`, `rating`, `date`, `take:3`, `person:Anna`. What Pounce finds in the pictures is written there when you ask for it; everything is measured on this Mac.

| What | How |
|---|---|
| Sharpness, exposure, shake, closed eyes | Judge quality and Find best frames, in the menu of media items |
| Shot size, people, main colours | `media_analyze` with `shot_type` and `write`; the Inspector shows them |
| Slates | `media_analyze` with `slate` and `write`: scene, shot, take, roll and production, where a slate can be read at the head or the tail |
| Faces | `media_analyze` with `faces`: followed and grouped by person over all footage; with names they are found by `person:` |
| Text in the picture | `media_analyze` with `ocr` |
| Speech, music, crowd, effects, silence | `media_analyze` with `sound` and `write`; found by `sound:speech` |
| Anything in words, or by an example | `media_search` |

```sh
pounce call media_search '{"query":"people, close-up","measure":true}' -p film.pounce
pounce call media_search '{"like":"media:7@3.2"}' -p film.pounce
pounce call media_analyze '{"op":"slate","ids":["media:1"],"write":true}' -p film.pounce
pounce call media_analyze '{"op":"faces","ids":["media:1","media:2"],"names":{"1":"Anna"}}' -p film.pounce
```

`media_search` takes English and Chinese words for things, light, people, framing and camera moves, and says which words it does not know. Grouping by person is a suggestion: look at the pictures before you give names. What is detected has gaps; nothing here replaces looking.

## Scenes

Detect scenes finds the cuts and dissolves of a movie and shows them in a list, with a sensitivity; every one can be left out. Subclips of scenes makes an item of each scene, Timeline of scenes a timeline that is cut there. Split at scenes does the same to a clip on the timeline.

## Proxies and copies

- Create proxies, Attach proxies, Remove proxies; Use proxies (`⌥⌘P`) switches them on and off. Copies that the camera made are used when they hold the same frames.
- Transcode makes ProRes copies, for example of recordings of variable rate.
- `media_manage` copies or moves the media of a project into one place, with handles if you like, and links them there. `media_usage` finds what is not used and what is there twice.

Next: [Editing in depth](editing.md).
