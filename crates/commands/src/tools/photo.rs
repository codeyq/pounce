//! `photo`: photographs in albums, developed by the same nodes as film, at the size of their files, and written with what is to be known of them.
//!
//! An album is a timeline of photographs (`Sequence::album`): one clip each, so that grades, versions, stills, the lightbox and undo are those of films.
use super::*;
use pn_engine::query::{Around, Query};
use pn_media::{ImageFormat, Said};
use pn_model::edit as ed;
use pn_model::schemas::{self, cv};
use pn_render::{Plan, Quality, RenderOpts};
use super::vision::pairs;
use std::path::PathBuf;

pub mod blur;
pub mod border;
pub mod collage;
pub mod effects;
pub mod hdr;
pub mod like;
pub mod parts;
pub mod repair;
mod sets;
mod tiles;
mod gallery;
pub mod negative;
pub mod document;
mod cutout;
// library
pub mod copy;
pub mod cull;
mod info;
pub mod follow;
pub mod moved;
mod names;
pub mod out;
pub mod pairs;
pub mod past;
mod take_in;
pub(super) mod later;
pub mod looks;
pub mod profile;
pub mod point;
pub mod settings;
pub(super) mod turned;
mod cast;
mod tone;
pub mod upright;
pub mod values;
pub mod white;
mod join;
pub mod print;
pub mod proof;
pub mod queued;
mod sharp;
mod place;
// merge
mod clean;
mod enlarge;
pub mod merge;

/// How the steps of a command that comes in parts are called that are one step.
pub const PASS: &str = "pass:photos ";
const FORMATS: &[&str] = &["jpeg", "png", "png8", "tiff", "tiff8", "heic", "avif", "exr"];
/// Shapes of a crop. The ones that stand upright are those of a photograph that does.
const SHAPES: &[(&str, f64)] = &[("1:1", 1.0), ("5:4", 1.25), ("4:3", 4.0 / 3.0), ("7:5", 1.4), ("3:2", 1.5), ("16:10", 1.6), ("16:9", 16.0 / 9.0), ("2:1", 2.0), ("2.39:1", 2.39)];

pub(super) fn tools() -> Vec<ToolDef> {
    vec![D { name: "photo", title: "Photos", zh: "照片", core: false, ro: false, destr: false, idem: false, ops: &["album", "list", "get", "group", "auto", "tone", "point", "edit", "mask", "repair", "tag", "export",
            "paste", "reset", "duplicate", "sidecar_read", "sidecar_write", "export_look", "export_presets", "export_save", "export_remove", "incoming", "merge", "denoise", "enlarge", "sharpest", "join", "leave", "ingest", "proof", "print", "collage", "tiles", "gallery", "negative", "document", "cutout", "take_over", "follow", "history", "go_back", "locate"],
        desc: concat!("Photographs. op=album(name | album, ids, take_out?, size?) makes an album of photos (media:7), adds to one, or takes photos out of it; a photo has one edit, the same in all albums, and keeps it when it is taken out of them; camera RAW and the picture that its camera wrote beside it are one photo, unless apart is true; camera RAW begins as its camera showed it, for an agent behind the answer (developing), unless plain is true; an album is a timeline in which every photo is a clip: grade, grade_node, still, frame_sheet(op=lightbox, timeline) work on it as on film, at the size of the file ; list(album?, text?, limit?) photos of an album, or of the pool, by the search of the pool (rating:>=3 label:orange cam:zf keyword) ; get(ids) ; group(album | ids, alike?, even?) finds photos that belong together (one after the other, of one camera, of the same thing in the same light: bursts) and makes a grade group of each, dry_run says which ; auto(album | ids) makes camera RAW look like the picture that the camera made of it (exposure, tones and hues, as curves of a node of its own) and takes out red and blue edges that the lens left, a group by one of its photos ; tone(album | ids, alone?) finds exposure, highlights, shadows, whites, blacks and color_boost for each photo, for a group once, by one of its photos ; point(ids, xy, hue?, saturation?, luminance?, range?, alone?) changes one colour and what is like it: a node with the key of that colour ; with node (get tells them) one that is there: xy? picks it again, off?, remove_it? ; edit(ids, values, alone?) of photos of an album (clip:12, or media:7 where an album has it): crop [x, y, width, height] in shares of the photo, aspect (1:1, 4:3, 3:2, 16:9, ..., original: the largest crop of that shape in the middle of what is there; with compose: true where it lies best on what is in the photo as it is seen: no face cut in two, people inside, the main one on a line of thirds or in the middle; a crop that would be all of the photo (aspect original of one that is not cropped) is four fifths as wide and high, if something stands out and no face is cut so), straighten (degrees clockwise, -45 to 45, the crop stays inside), flip_h, flip_v, turn (0, 90, 180, 270 clockwise, of the file), raw_* (development of camera RAW), upright (auto, level, vertical, horizontal, full, off, or lines [[x1, y1, x2, y2], ...] that stand or lie in the world), vertical, horizontal (perspective in degrees), distortion (-100 to 100; the crop stays inside), edge_distortion (-100 to 100: what bends the corners more than the middle, beside distortion; of the other sign a wave), white_balance (as_shot, auto, [x, y] of a place of the first photo that has no colour; of camera RAW also daylight, cloudy, shade, tungsten, fluorescent, flash), hdr (0 to 200: how much of its light above white an HDR display gets; 0 for one whose file has a gain map takes it away), lens_blur (0 to 100: what is nearer and farther than what stands out is out of focus), lens_blur_focus ([x, y] of what is sharp, or auto), lens_blur_blades (0 round, 5 to 9), dehaze, clarity, texture, vignette, aberration_red, aberration_blue (-100 to 100), grain, black_and_white, sharpening, sharpening_radius (pixels, 0.5 to 10), sharpening_masking (0 to 100: edges only), purple_fringe, green_fringe (0 to 100), red_hue, red_saturation, red_luminance and the same of orange, yellow, green, aqua, blue, purple, magenta (-100 to 100), grading_balance (-100 to 100: which tones log_shadow and log_high colour), look (a look of lut(op=list), a LUT file, or an empty text), look_amount (0 to 200), profile (of camera RAW: camera, as it showed it; neutral; file, the one that a DNG holds; or the path of a .dcp), profile_amount (0 to 200), contrast and saturation (-100 to 100), and every parameter of a node (exposure, temp, tint, shadows, highlights, ...) of the first corrector (temp and tint of camera RAW: so much warmer and more magenta than it was shot, as raw_temperature and raw_tint); a number can be {add: 5}: so much more than each of them has; of photos in a group raw_*, effects and parameters of a node change the whole group, unless alone is true (crops, turns and perspective are of one photo) ; tag(ids, rating?, color? (label), flags?, add?, remove?, notes?) ; export(ids | album, folder, format jpeg|png|tiff|heic|exr, within {long|short|width|height|percent|megapixels}, quality?, space?, name?: {name} {n} {date} {rating} {camera}, metadata all|camera|none, location?, artist?, copyright?, overwrite?, again?: replaces what was made of these photos and nothing else) writes each at the size of its file or smaller, with its rating and keywords: a job of the render queue that the call waits for (render op=add photos=… queues it without waiting); while somebody plays or records the job waits (held), and after 10 s of that the call answers with the job, which goes on by itself.",
            " list: order album|taken|name|rating|camera|lens|iso|size, reverse, folded (of each group only the photo with most stars; behind says how many stand behind it); the search also asks edited:yes group:yes album:paris ; paste(ids, from?: clip:12, a still (still:3) or a saved grade (its path), else the photo that edit op=copy copied, what?: light, color, detail, effects, lens, masks (these are the default), frame (crop, straightened, mirrored, perspective), repair, all; alone?) puts its settings onto photos and their groups ; reset(ids, what?, alone?) takes them back ; duplicate(ids) second copies, right behind them, in no group: photos of their own, of the same file, which are developed by themselves ; tag also takes title, artist and copyright, which exports say of the photo ; sidecar_write(ids | album, folder?) writes rating, label, keywords and these into an XMP file beside each photo, as other programs read it, sidecar_read(ids | album) takes over what such a file says (photos that come into an album bring it along) ; export also takes sharpen off|screen|paper with sharpness (0..100), watermark (a text or the path of a picture) with watermark_position, _size and _opacity as in renders, a border (strip or strip_dark: below the photo; white, black, blur (the photo itself, out of focus), instant: all around it) with the camera, the lens and how it was taken, border_shape for both together (4:5, 1:1: alone a white border without words) and border_words for other words ({camera} {lens} {focal} {aperture} {shutter} {iso} {date} {time} {title} {artist} {name}; | begins the next line, in a strip: left|below it|right|below it), and presets (full, web, small, border, print, or one's own): what the call says goes before what a preset says, several presets have a folder each ; negative(ids | album, film?: colour (default)|bw, base?: [x, y] a place of film without picture (default: the brightest of the scan), off?) turns scans of negatives into the scene: a first node of each photo (Negative), measured by what each scan shows; again measures again, off takes it away ; gallery(ids | album, folder, title?, within? ({long: 2048}, the longer side, 640 to 6144), captions?: title (default; of a photo without one nothing)|name|none, info? (camera, lens and settings below each), dark? (default true), quality?, overwrite?) writes a page for the web into folder: index.html, the photos large and small, numbered; it shows them side by side and one by one (arrows, Esc, swiping), works from a disk or any web server, fetches nothing, and its pictures say nothing of where they were taken ; cutout(ids | album, folder, overwrite?) writes what is in each photo, people or else the things that stand out of it, as a PNG that is transparent around it ; document(ids | album, folder, document?: one_inch (default), two_inch, passport, visa, us_visa, licence, avatar, background?: white (default), blue, red, grey, sheet?: also a paper of six by four inches full of them, overwrite?) makes photos for documents: the person is cut out, put upright before an even ground, with a head of the size that is asked for ; tiles(ids | album, folder, columns? 3, rows? 3, shape?: of a piece, 1:1, within?: {long: of all pieces together}, quality?, overwrite?) cuts each photo into pieces (name_1.jpg, name_2.jpg, row by row) that are one picture when they lie side by side, nine squares as a rule: the middle of the photo ; collage(ids: up to 30 photos | album, path: a jpg, png or tif, shape?, gap?, round?, background?, columns?: as a grid, within?: {long: 3000}) puts them into one picture so that as little as possible is cut off (cut_off: the most of any), in the order of ids ; export_look(ids: one photo, the arguments of export) shows how it would be written, and writes nothing ; export_presets lists them, export_save(preset, values: arguments of export, overwrite?) keeps one, export_remove(preset) ; incoming(folder: a card or any folder) says which of its photos are not here yet, by their content: media_ingest copies and imports them.",
            " ; mask(ids, part, points?, mask?, join?, values?) changes a part of photos by itself: part=sky|water|plants|buildings|mountains|ground|subject|background|people|person (at points)|near|face_skin|skin (all of it: neck and hands too)|eyes|brows|lips|teeth|hair|clothes is found in the picture, in every photo of a group; object (points of a rough stroke over a thing or around it; radius) is that thing; linear (points: where it is whole, where it ends), radial (its middle, a corner of the box around it), brush (points of a stroke; radius, soft, erase, flow: how much of it one stroke makes, to_edges: it stops at edges of the photo), color (points where it is seen; width 0 to 100: how much is like it; soft; of a mask that has one: join=add another colour, pick with remove_it one that goes, width, soft), light (tones: darkest and brightest, if wanted also how far it fades out below and above them; soft: both), in a mask that has both color and light it is where both are, and part with remove_it takes one out ; mask=node:<id>/<id> of an answer or of get adds a part to that mask, join=add|subtract|intersect ; where an answer (or get) says results 2, a press on an object can mean two things: mask=<it>, again=true takes the other one, once more the first ; name is what it is called ; values are parameters of a node (texture, clarity, dehaze, grain, sharpening too), amount 0 to 200 ; points are shares of the photo without its crop, [0, 0] its top left ; repair(ids, how, points?, radius?) takes away or repairs: how=remove (what a place or a stroke is over, made from around it), heal and clone (taken from source=[x, y], without it from where it fits), red_eye, people (who is in the background, found), dust (found, or at points: on the sensor, so in every photo of the group; name photos of one camera and day to do it in all) ; repair(ids, spot, source?|points?|radius?|off?|again? (another result)|whole? (the whole of the thing that the stroke is over)|remove_it?) changes one, get tells them.",
            " ; merge(album | ids, kind?: hdr (exposures of one view become one photo that has all the light; camera RAW), noise (a burst of one view becomes one with less noise), panorama, hdr_panorama (each view with the same exposures), focus (one view that is sharp elsewhere each time becomes sharp everywhere), star_trails (the sky, again and again from where the camera stands: stars draw their lines), long_exposure (water and clouds become soft), without_people (of three or more: who walks through is gone), projection? perspective|cylindrical|spherical, edges? crop|fill (stretched)|leave, folder?, overwrite?) makes one photo of several: they are laid on each other, what moved is taken from one of them, and the result is a DNG of linear light beside them, at the head of their group, developed like camera RAW; without kind, what belongs together is found, and dry_run says it ; denoise(ids | album, amount? 0..100 (default 85), folder?, overwrite?) takes the noise out of camera RAW by a network that learned what noise is: a DNG as merge makes one ; enlarge(ids | album, folder?, overwrite?) makes photos twice as wide and high, by a network that learned what more pixels show: a DNG as merge makes one, of a finished picture a TIFF.",
            " ; an album of list may be a smart one (bin:4, media_set op=bin_create with a query that begins with kind:still): photos of all albums that match ; sharpest(ids: several, or one of a group | album: each of its groups) says which photo is the sharpest, by how much and where that is seen (at the eyes, where somebody looks into the camera), and in which photos people have closed eyes (closed; people: whose eyes can be told) who have them open in others, nothing is changed ; join(ids, to: a photo, or group:30) puts photos into a group, where they look as the others do, leave(ids, as_seen?: they keep the look of the group) takes them out ; ingest(paths: photos of a card or a folder, to: a folder, name?, ratings?: {path: stars}, album? | new_album?: a name) copies them as media_ingest does, imports the copies with their stars and puts them into an album ; proof(ids | album, space (default srgb) | profile: the ICC profile of a printer, its name or file) says how much of each photo looks otherwise there, without photos it lists the profiles that this Mac has ; print(ids | album, path: .pdf, paper (default a4; of a book 21x21), margin, columns, rows, names?, profile? | space?, perceptual?, dpi?, sharpen?, title?, language?, overwrite?) writes pages to print: one photo on each, a contact sheet, or a book (book: the first photo on the cover with the title, the name of the album unless title says another, then one or two to a page in the order of ids or of the album, one with four stars or more alone, the title of each photo below it, and the numbers of the pages; 21 × 21 cm unless paper says another). ; take_over(ids | album) develops photos as Lightroom did (the settings in an XMP file beside each, or in a DNG or JPEG), in place of what was done to them here; take_over(path: a catalogue .lrcat, folder?: where its photos lie now, dry_run? says what is in it) brings its photos with albums, stars, flags, labels, keywords, captions, places, virtual copies, stacks and edits, what is here already stays as it is, unless again is true; take_over(path: a preset .xmp, or a folder of them) makes saved looks of them; not_taken_over names what Pounce has no setting for ; follow(folder, album? | new_album?, plain?, values?, stop?) while one photographs: photos that the program of a camera writes into a folder from now on come into an album as soon as they are whole, in the group of the photo before them where they are like it (one edit for all), else with its settings, or with those values of edit; without folder: which are followed. ; history(ids: one photo) lists what was done to it, newest first, also before the project was opened (current: how it is now) ; go_back(ids, step: an id of history, alone?) shows it as it was then, as one step that undo takes back; nothing goes from its history, and a photo that is in the same group as then takes the group along.", " ; locate(ids | album, at | track | off, offset?, minutes?) says where photos were taken: at a place ([latitude, longitude] in degrees, south and west below 0), or each where GPX tracks (of a phone, a watch, a receiver) say that one was at the moment it was taken (of an album those that have no place yet: had_a_place names the others, ids place them anew); offset: hours that the camera's clock is ahead of UTC (default: as its file says, else as this Mac's zone at that moment), minutes: points of a track further apart than that are no way between them (default 10); off takes back what was told, and what the file says counts again; get and list say place, exports with location true write it, sidecars say it, and the search finds it: place:yes, place:no, place:48.85,2.35 (within 10 km) or place:48.85,2.35,50 (km)."),
        schema: || obj(with(with(with(json!({"name": st("album: of a new one; mask: what it is called; export: names of the files, e.g. {name}_{n}."), "album": st("timeline:<id> or the name of an album; where photos are read, a smart one too (bin:<id> or its name)."), "ids": strs("media:7 or clip:12."), "take_out": boolean("album: the photos are taken out of it."), "remove": strs("tag: keywords that go."), "size": nums("album: width and height of its frame."), "apart": boolean("album, ingest: camera RAW and the picture that its camera wrote beside it are two photos (default: one, the RAW)."), "plain": boolean("album, ingest: camera RAW is as it is in its file (default: as its camera showed it)."), "within": free("export: no larger than {long: 2048}, {short}, {width, height}, {percent} or {megapixels}."), "alike": num("group: 0..1, how alike they have to be (default 0.5)."), "even": boolean("group: exposure and white balance that the camera changed within a group are evened (default true)."), "alone": boolean("edit, tone, point, paste, reset, go_back: only these photos, not their groups."), "xy": nums("point: the place of the colour, 0..1 of what is seen of the photo."), "hue": num("point: -100..100."), "saturation": num("point: -100..100."), "luminance": num("point: -100..100."), "range": num("point: how much is like it, 0..100 (default 50)."), "node": st("point: node:<photo or group>/<node>, a colour that is there."), "values": free("export_save: arguments of export. edit: crop, aspect, compose, straighten, flip_h, flip_v, turn, raw_*, parameters of a node."), "text": st("Search."), "limit": int("At most so many (default 200)."), "rating": int("-1 (rejected) to 5."), "color": st("tag: label colour."), "flags": strs("Colours."), "add": strs("tag: keywords that come."), "notes": st("tag: what is written below it."), "folder": st("export, sidecar_write: where they go; incoming: what is looked through; take_over: where the photos of a catalogue lie now; follow: what photos are written into."), "format": en(FORMATS, "export (default jpeg)."), "quality": num("export: 0..1 (default 0.92)."), "space": st("export: colour space (srgb, display-p3, adobe-rgb, ...; default that of the project)."), "metadata": en(&["all", "camera", "none"], "export (default all)."), "location": boolean("export: where it was taken goes along (default false)."), "artist": st("export, tag: who made them."), "copyright": st("export, tag."), "overwrite": boolean("export: replace files that are there."), "hdr": boolean("export: a jpeg or heic of an HDR photo has its light above white in a gain map (default true).")}), with(json!({"order": en(cull::ORDERS, "list: the order."), "reverse": boolean("list: the other way round."), "folded": boolean("list: of each group one photo."), "from": st("paste: the photo whose settings are taken, a still or the path of a saved grade."), "what": strs("paste, reset: groups of settings."), "title": st("tag; gallery: above the photos (default the name of the album); print: on the cover of a book (default the name of the album), above the photos of a sheet."), "film": en(negative::FILM, "negative: what kind of film (default colour)."), "base": nums("negative: [x, y] of a place of film without picture."), "captions": en(gallery::CAPTIONS, "gallery: below each photo (default title)."), "info": boolean("gallery: camera, lens and settings below each photo."), "dark": boolean("gallery: a dark page (default true)."),
            "presets": strs("export: presets."), "preset": st("export_save, export_remove: its name."), "sharpen": en(out::SHARPEN, "export: for what it is seen on."), "sharpness": num("export: 0..100 (default 50)."), "watermark": st("export: a text, or the path of a picture."), "watermark_position": en(pn_engine::burnin::PLACES, "export (default bottom_right)."), "watermark_size": num("export: % of the width."), "watermark_opacity": num("export: %."), "border": en(border::KINDS, "export, export_look: a border around the photo."), "border_shape": st("export, export_look: shape of photo and border together, 1:1, 4:5, 3:4, 9:16, 16:9."), "border_words": st("export, export_look: what is written on the border; none = nothing."), "shape": st("collage: 3:4 (default), 1:1, 4:5, 9:16, 16:9, long, free."), "gap": num("collage: between photos, % of the shorter side (default 1.2)."), "round": num("collage: round corners, % of the shorter side."), "background": en(document::GROUND, "collage: white (default) or black; document: what is behind (default white)."), "document": en(document::IDS, "document: what it is for."), "sheet": boolean("document: also a sheet to print.")}), json!({"part": en(parts::WHAT, "mask: what it is of."), "mask": st("mask: node:<photo or group>/<node>, the mask that is changed."), "join": en(&["add", "subtract", "intersect"], "mask: how a part meets those before it (default add)."), "points": pairs("mask, repair: [[x, y], ...] in shares of the photo."), "how": en(repair::HOW, "repair: what is done (default remove)."), "source": nums("repair: the place that it is taken from."), "spot": int("repair: one that is there."), "off": boolean("repair, point: it is off; locate: what was told of the place goes."), "again": boolean("repair: another result; mask: of an object that was pressed on, the other thing that can be meant there; export: what was made of these photos is replaced, and nothing else; take_over: also photos that are here already."), "whole": boolean("repair: the whole of the thing that a stroke is over."), "remove_it": boolean("repair, point, pick of a mask: it goes."), "to": st("join: group:30, or a photo (clip:12). ingest: the folder."), "as_seen": boolean("leave: what the group does stays."), "stop": boolean("follow: no more."), "step": int("go_back: the id of a step of history."), "paths": strs("ingest: files."), "ratings": free("ingest: {path: stars}."), "also": strs("ingest: further folders that get a copy each. mask: masks of other photos that get the part too."), "profile": st("proof, print: ICC profile of a printer: its name or its file."), "perceptual": boolean("print: colours that paper has not move the others (default: only they change)."), "path": st("print: the PDF. take_over: a catalogue of Lightroom, or presets."), "paper": st("print: a4, a3, a5, a6, letter, 10x15, 13x18, 20x30, 21x21 (cm), or its size in mm: 210x297 (default a4; of a book 21x21)."), "margin": num("print: mm (default 10)."), "columns": int("print: photos beside each other (default 1)."), "rows": int("print: photos below each other (default 1)."), "names": boolean("print: the name below each (default: of several on a page)."), "dpi": num("print: pixels to an inch (default 300)."), "new_album": st("ingest: its name, where none is named by album."), "sensitivity": num("repair how=dust: 0..1 (default 0.5)."), "tones": nums("mask part=light: darkest and brightest, 0..1; how far it fades out below and above them."), "radius": num("mask part=brush: heights of the photo (default 0.03)."), "pressure": nums("mask, brush: how hard its points were pressed, 0..1: how wide it is there."), "soft": num("mask: how soft its edge is, 0..1."), "erase": boolean("mask part=brush: takes away."), "to_edges": boolean("mask part=brush: the stroke stops at edges of the photo."), "invert": boolean("mask: everything but it."), "amount": num("mask: how much of what it changes, 0..200."), "kind": en(merge::KINDS, "merge: what they become."), "projection": en(merge::PROJECTIONS, "merge, panoramas (default by how wide it is)."), "edges": en(merge::EDGES, "merge, panoramas: the uneven border (default crop).")}))), json!({"flow": num("mask part=brush: how much of it one stroke makes, 0.01..1 (default 1)."), "width": num("mask part=color: how much is like the colours, 0..100 (default 30)."), "pick": int("mask part=color, with remove_it: the colour of the range that goes, counted from 1.")})), json!({"at": nums("locate: a place, [latitude, longitude] in degrees."), "track": strs("locate: GPX files of where one was."), "offset": num("locate: hours that the camera's clock is ahead of UTC."), "minutes": num("locate: how far apart points of a track may lie and still be one way (default 10)."), "book": boolean("print: pages of a book."), "language": st("print: of the people it is for (ja, ko, zh-CN ...): Han characters take its forms where the words have no kana or Hangul (default Chinese ones).")}))), run }.into()]
}
/// How the names of files of a format end.
/// It was made of a photo, and is as it was made: what an export of photos `again` may replace.
pub(crate) fn made_of_a_photo(f: &std::path::Path) -> bool {
    names::made(f)
}
pub(crate) fn ending(format: &str) -> &str {
    match format {
        "jpeg" => "jpg",
        "png8" => "png",
        "tiff" | "tiff8" => "tif",
        o => o,
    }
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "album" => album(app, c, a),
        "list" => list(app, a),
        "get" => get(app, a),
        "group" => sets::group(app, c, a),
        "auto" => sets::auto(app, c, a),
        "tone" => tone::run(app, c, a),
        "point" => point::run(app, a),
        "edit" => edit(app, c, a),
        "mask" => parts::mask(app, c, a),
        "repair" => repair::repair(app, c, a),
        "tag" => tag(app, a),
        "paste" => copy::paste(app, c, a),
        "reset" => copy::reset(app, c, a),
        "duplicate" => copy::double(app, a),
        "sidecar_read" => info::sidecar_read(app, a),
        "sidecar_write" => info::sidecar_write(app, a),
        "export_look" => look(app, a),
        "export_presets" => out::list(),
        "incoming" => take_in::incoming(app, c, a),
        "export_save" => out::save(a),
        "export_remove" => out::remove(a),
        "merge" => merge::merge(app, c, a),
        "denoise" => clean::denoise(app, c, a),
        "enlarge" => enlarge::enlarge(app, c, a),
        "sharpest" => sharp::sharpest(app, c, a),
        "join" => join::join(app, a),
        "leave" => join::leave(app, a),
        "ingest" => take_in::ingest(app, c, a),
        "proof" => proof::proof(app, c, a),
        "print" => print::print(app, c, a),
        "collage" => collage::collage(app, c, a),
        "tiles" => tiles::tiles(app, c, a),
        "gallery" => gallery::gallery(app, c, a),
        "negative" => negative::negative(app, a),
        "document" => document::document(app, c, a),
        "cutout" => cutout::cutout(app, c, a),
        "take_over" => moved::take_over(app, c, a),
        "follow" => follow::follow(app, c, a),
        "history" => past::history(app, a),
        "go_back" => past::go_back(app, c, a),
        "locate" => place::locate(app, c, a),
        _ => export(app, c, a),
    }
}
fn still(p: &Project, id: Id) -> Result<std::sync::Arc<MediaItem>> {
    let m = p.media.get(&id).with_context(|| format!("media:{id} is not in this project"))?;
    ensure!(m.info.is_still(), "'{}' (media:{id}) is no photo", m.name);
    Ok(m.clone())
}
fn albums(p: &Project) -> impl Iterator<Item = &SequenceRef> {
    // (a timeline that is not read yet is read when its file says that it is an album)
    p.sequences.having(&["\"album\": true"]).filter(|s| s.album)
}
pub(super) fn named(p: &Project, a: &Args) -> Result<Option<SequenceRef>> {
    let Some(v) = a.str("album") else { return Ok(None) };
    let id = v.strip_prefix("timeline:").unwrap_or(v).parse::<Id>().ok();
    let found: Vec<&SequenceRef> = albums(p).filter(|s| Some(s.id) == id || s.name == v).collect();
    match found[..] {
        [s] => Ok(Some(s.clone())),
        [] => {
            let all: Vec<String> = albums(p).map(|s| format!("'{}' (timeline:{})", s.name, s.id)).collect();
            bail!("there is no album '{v}'. {}", if all.is_empty() { "None was made yet: photo(op=album, name, ids)".into() } else { format!("Albums: {}", all.join(", ")) })
        }
        _ => bail!("{} albums are named '{v}'; name one by its id", found.len()),
    }
}
/// The name of the album (or smart album) that is named, as `list` names it.
fn album_name(p: &Project, a: &Args) -> Option<String> {
    smart(p, a).map(|b| b.name).or_else(|| named(p, a).ok().flatten().map(|s| s.name.clone()))
}
/// The smart album that is named: it finds photos in all albums.
fn smart(p: &Project, a: &Args) -> Option<Bin> {
    let v = a.str("album")?;
    let id = v.strip_prefix("bin:").and_then(|i| i.parse::<Id>().ok());
    let named = |b: &&Bin| Some(b.id) == id || b.name == v && !albums(p).any(|s| s.name == v);
    p.bins.iter().filter(|b| cull::smart(b).is_some()).find(named).cloned()
}
fn round(v: f64, n: i32) -> f64 {
    let k = 10f64.powi(n);
    (v * k).round() / k
}
/// A photo of an album: the album, the clip.
type Photo = (SequenceRef, ClipRef);
/// The photos of an album: its stills. What lies above one of them (a watermark, a title, an adjustment) is seen with it and is none by itself.
fn of_album(p: &Project, s: &Sequence) -> Vec<ClipRef> {
    let still = |c: &&ClipRef| c.kind == ClipKind::Media && p.media.get(&c.media).is_some_and(|m| m.info.is_still());
    let mut out: Vec<ClipRef> = vec![];
    for t in &s.video {
        let here: Vec<ClipRef> = t.clips.iter().filter(still).filter(|c| !out.iter().any(|o| o.start < c.end() && c.start < o.end())).cloned().collect();
        out.extend(here)
    }
    out.sort_by_key(|c| c.start);
    out
}
/// When an album shows a photo: in its middle, as the lightbox has it (a fade or a transition at its ends is none of its look).
fn moment(s: &Sequence, c: &Clip) -> Time {
    crate::tiles::middle(s, c)
}
fn photos(p: &Project, a: &Args) -> Result<Vec<Photo>> {
    // a smart album is an album too: the photos of all albums that it finds, in the order of `list`
    let smart = smart(p, a);
    let of = if smart.is_some() { None } else { named(p, a)? };
    let mut out: Vec<Photo> = vec![];
    if let (Some(b), None) = (&smart, a.get("ids")) {
        let ask = cull::Ask { text: cull::smart(b).unwrap_or_default(), ..Default::default() };
        let found = cull::photos(p, cull::In::Albums(0), &ask)?.0;
        return Ok(found.into_iter().filter_map(|f| Some((albums(p).find(|s| s.id == f.album)?.clone(), f.clip?))).collect());
    }
    if a.get("ids").is_none() {
        let s = of.context("ids or album is required")?;
        return Ok(of_album(p, &s).into_iter().map(|c| (s.clone(), c)).collect());
    }
    let all = || albums(p).filter(|s| of.as_ref().is_none_or(|o| o.id == s.id));
    for v in a.strings("ids") {
        let (kind, n) = v.split_once(':').unwrap_or(("media", v.as_str()));
        let n: Id = n.parse().ok().with_context(|| format!("ids: '{v}' is no photo (media:7, clip:12)"))?;
        let hit: Vec<Photo> = all().flat_map(|s| s.video.iter().flat_map(|t| &t.clips).map(move |c| (s.clone(), c.clone()))).filter(|(_, c)| if kind == "clip" { c.id == n } else { c.media == n }).collect();
        // (a photo is the same in every album: one of its clips stands for it)
        let Some(hit) = hit.into_iter().next() else {
            ensure!(kind != "clip", "clip:{n} is in no album");
            bail!("media:{n} is in no album: photo(op=album, name, ids) makes one")
        };
        ensure!(p.media.get(&hit.1.media).is_some_and(|m| m.info.is_still()), "{v} '{}' is no photo", hit.1.name);
        out.push(hit)
    }
    Ok(out)
}

// ------------------------------------------------------------------ albums
/// How long a photo lies in its album.
const LONG: Time = Time::SECOND;
fn album(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let there = named(&p0, a)?;
    ensure!(there.is_some() || a.str("name").is_some_and(|n| !n.trim().is_empty()), "name (of a new album) or album is required");
    let take = a.bool("take_out") == Some(true);
    if let (Some(s), true) = (&there, take) {
        let gone = photos(&p0, a)?;
        ensure!(a.get("ids").is_some(), "ids: which photos are taken out (timeline(op=delete) takes the album itself)");
        let (_, info) = app.mutate(a, "Take photos out", |p| {
            // (what lies above those behind it goes with them)
            let ids: Vec<Id> = gone.iter().map(|g| g.1.id).collect();
            ed::remove_clips(p, s.id, &ids, true, false)
        })?;
        return Ok(with(info, json!({"album": format!("timeline:{}", s.id), "removed": gone.len()})).into());
    }
    // (a photo of another album is named by its clip as well)
    let mut ids: Vec<Id> = if a.get("ids").is_some() && a.list("ids").iter().all(Value::is_string) { media(&p0, a)? } else { a.ids("ids", "media")? };
    ensure!(there.is_some() || !ids.is_empty() || a.get("ids").is_none(), "ids is an empty list");
    // the picture that a camera wrote beside its RAW is the same photo
    let mut beside = vec![];
    if a.bool("apart") != Some(true) {
        let of = pairs::beside(&p0);
        for i in &mut ids {
            if let Some(raw) = of.get(i) {
                beside.push(json!({"media": mid(*i), "is": mid(*raw)}));
                *i = *raw
            }
        }
        let mut seen = std::collections::HashSet::new();
        ids.retain(|i| seen.insert(*i))
    }
    let items: Vec<_> = ids.iter().map(|i| still(&p0, *i)).collect::<Result<_>>()?;
    let has = |s: &SequenceRef, m: Id| s.video.iter().flat_map(|t| &t.clips).any(|c| c.media == m);
    let mut seen = std::collections::HashSet::new();
    let new: Vec<_> = items.iter().filter(|m| seen.insert(m.id) && there.as_ref().is_none_or(|s| !has(s, m.id))).cloned().collect();
    // photos look the same in all albums: what lies over a photo (a vignette, perspective) goes by the frame, so an album has the one that they have elsewhere
    let named: std::collections::HashSet<Id> = items.iter().map(|m| m.id).collect();
    let in_common = |s: &SequenceRef| s.video.iter().flat_map(|t| &t.clips).filter(|c| named.is_empty() || named.contains(&c.media)).count();
    let others = albums(&p0).filter(|_| a.get("size").is_none()).map(|s| (in_common(s), s)).filter(|x| x.0 > 0).max_by_key(|x| (x.0, std::cmp::Reverse(x.1.id))).map(|x| x.1);
    let size = match others {
        Some(s) => Some((s.width, s.height)),
        None => frame(a, &items)?,
    };
    let (id, info) = app.mutate(a, if there.is_some() { "Add to album" } else { "New album" }, |p| {
        // what is in it follows the size, as everywhere
        if let (Some(s), Some((w, h)), true) = (&there, size, a.get("size").is_some()) {
            ed::resize(p, s.id, w, h)?
        }
        put_in(p, there.as_ref().map(|s| s.id), a.str("name").unwrap_or("").trim(), size, &new)
    })?;
    let p = app.project();
    // (rehearsed, there is none yet)
    let Some(s) = p.seq(id).cloned() else { return Ok(with(info, json!({"album": format!("timeline:{id}"), "photos": new.len()})).into()) };
    let clips: Vec<Value> = s.video.iter().flat_map(|t| &t.clips).filter(|c| new.iter().any(|m| m.id == c.media)).map(|c| json!({"clip": cid(c.id), "media": mid(c.media)})).collect();
    let mut o = json!({"album": format!("timeline:{id}"), "name": s.name, "size": [s.width, s.height], "photos": of_album(&p, &s).len(), "added": clips, "were_there": items.len() - new.len()});
    if !beside.is_empty() {
        o["beside_their_raw"] = json!(beside)
    }
    begin(app, c, a, id, &new.iter().map(|m| m.id).collect::<Vec<_>>(), &mut o);
    Ok(with(info, o).into())
}
/// Camera RAW that came into an album begins as its camera showed it: of an agent behind the answer, or it would wait a third of a second for each. (What was in an album before is
/// as it was developed.)
fn begin(app: &App, c: &Ctx, a: &Args, album: Id, new: &[Id], o: &mut Value) {
    if a.bool("plain") == Some(true) || app.rehearsing(a) {
        return;
    }
    let p = app.project();
    let raw = |c: &&ClipRef| new.contains(&c.media) && sets::has(c, sets::START).is_none() && p.media.get(&c.media).is_some_and(|m| m.is_raw_photo() && !m.offline);
    let photos: std::collections::HashMap<Id, Id> = p.seq(album).iter().flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).filter(raw).map(|c| (c.id, c.media)).collect();
    if photos.is_empty() {
        return;
    }
    let n = photos.len();
    if c.actor.starts_with("agent:") && !App::on_a_draft() && later::begin(app, c.actor, album, photos.clone()) {
        o["developing"] = json!({"photos": n, "note": "they begin as their cameras showed them, in the background (tasks); what shows or writes one of them waits for it"});
        return;
    }
    let mut ids: Vec<Id> = photos.into_keys().collect();
    ids.sort_unstable();
    // (the album is there, whatever becomes of this)
    match Args::new(json!({"op": "auto", "album": format!("timeline:{album}"), "ids": ids.into_iter().map(cid).collect::<Vec<_>>()})).and_then(|a| sets::auto_in(app, c, &a, p, false)) {
        Ok(x) => o["developed"] = x.json["developed"].clone(),
        Err(e) => o["not_developed"] = json!(format!("{e:#}")),
    }
}
/// Photos at the end of an album, or in one that is made for them.
fn put_in(p: &mut Project, there: Option<Id>, name: &str, size: Option<(u32, u32)>, new: &[std::sync::Arc<MediaItem>]) -> Result<Id> {
    let id = there.unwrap_or_else(|| made(p, name, size));
    info::came(p, &new.iter().map(|m| m.id).collect::<Vec<_>>())?;
    lay(p, id, new)?;
    Ok(id)
}
/// An album without photos.
fn made(p: &mut Project, name: &str, size: Option<(u32, u32)>) -> Id {
    let (id, track) = (p.new_id(), p.new_id());
    let (w, h) = size.unwrap_or((3240, 2160));
    let t = Track { id: track, kind: TrackKind::Video, name: String::new(), ..Default::default() };
    let s = Sequence { id, name: name.into(), rate: p.default_rate, width: w, height: h, album: true, video: vec![std::sync::Arc::new(t)], ..Default::default() };
    p.sequences.insert(id, std::sync::Arc::new(s));
    id
}
fn lay(p: &mut Project, id: Id, new: &[std::sync::Arc<MediaItem>]) -> Result<()> {
    for m in new {
        let at = p.seq(id).map_or(Time::ZERO, |s| s.duration());
        let spec = ed::SourceSpec { media: m.id, src_in: Some(Time::ZERO), src_out: Some(LONG), want_audio: false, ..Default::default() };
        let track = p.seq(id).and_then(|s| s.video.first()).map(|t| t.id);
        ed::place(p, id, &spec, ed::PlaceMode::Append, at, track, None, None)?;
    }
    Ok(())
}
/// The frame of an album: the shape that all of its photos have, or a square for upright and lying ones; 2160 lines.
fn frame(a: &Args, items: &[std::sync::Arc<MediaItem>]) -> Result<Option<(u32, u32)>> {
    if a.get("size").is_some() {
        let v: Vec<f64> = a.list("size").iter().filter_map(Value::as_f64).collect();
        ensure!(v.len() == 2 && v.iter().all(|x| (16.0..=16384.0).contains(x)), "size: [width, height] of the frame of the album, 16 to 16384");
        return Ok(Some((v[0] as u32, v[1] as u32)));
    }
    let shapes: Vec<(u32, u32)> = items.iter().filter_map(|m| m.info.video.first()).map(|v| (v.width, v.height)).filter(|s| s.0 > 0 && s.1 > 0).collect();
    let Some(first) = shapes.first() else { return Ok(None) };
    let of = |s: &(u32, u32)| s.0 as f64 / s.1 as f64;
    if shapes.iter().all(|s| (of(s) / of(first) - 1.0).abs() < 0.005) {
        // as its pixels have it, so that one of them is a whole number of those of the frame
        let k = (2160.0 / first.1.min(first.0) as f64).min(1.0);
        let even = |x: u32| (((x as f64 * k) / 2.0).round() as u32 * 2).max(16);
        return Ok(Some((even(first.0), even(first.1))));
    }
    Ok(Some((2160, 2160)))
}
fn about(p: &Project, m: &MediaItem) -> Value {
    let v = m.info.video.first();
    let mut o = json!({"media": mid(m.id), "name": m.name, "rating": m.rating, "label": m.label, "flags": m.flags, "keywords": m.keywords, "size": v.map(|v| json!([v.width, v.height]))});
    for (k, f) in [("date", "date"), ("camera", "camera.model"), ("lens", "lens"), ("iso", "iso"), ("shutter", "shutter"), ("aperture", "aperture"), ("focal_length", "focal_length")] {
        if let Some(x) = m.info.meta.get(f) {
            o[k] = json!(x)
        }
    }
    if let Some(x) = m.located() {
        o["place"] = json!([round(x[0], 6), round(x[1], 6)])
    }
    let of: Vec<Value> = albums(p).flat_map(|s| s.video.iter().flat_map(|t| &t.clips).filter(|c| c.media == m.id).map(move |c| json!({"album": format!("timeline:{}", s.id), "name": s.name, "clip": cid(c.id)}))).collect();
    if !of.is_empty() {
        o["in"] = json!(of)
    }
    o
}
fn list(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let most = a.i64("limit").unwrap_or(200) as usize;
    let smart = smart(&p, a);
    let of = if smart.is_some() { None } else { named(&p, a)? };
    let mut text = a.str("text").unwrap_or("").to_string();
    if let Some(q) = smart.as_ref().and_then(|b| cull::smart(b)) {
        text = format!("{q} {text}").trim().to_string()
    }
    // (a term that can match nothing is said, as the search of the pool says it)
    Query::parse(&text).unknown().into_iter().for_each(crate::value::warn);
    let ask = cull::Ask { text, order: a.str("order").unwrap_or("").into(), reverse: a.bool("reverse") == Some(true) };
    let at = match (&smart, &of) {
        (Some(_), _) => cull::In::Albums(0),
        (None, Some(s)) => cull::In::Album(s),
        (None, None) => cull::In::Pool,
    };
    let (hit, n) = cull::photos(&p, at, &ask)?;
    let hit = cull::fold(hit, &|_| a.bool("folded") == Some(true));
    let row = |f: &cull::Found| {
        let mut o = about(&p, &f.media);
        if let Some(c) = &f.clip {
            o["clip"] = json!(cid(c.id));
            if !c.enabled {
                o["rejected"] = json!(true)
            }
        }
        if f.behind > 0 {
            o["behind"] = json!(f.behind)
        }
        o
    };
    let rows: Vec<Value> = hit.iter().take(most).map(row).collect();
    let mut all: Vec<Value> = albums(&p).map(|s| json!({"album": format!("timeline:{}", s.id), "name": s.name, "photos": of_album(&p, s).len()})).collect();
    all.extend(p.bins.iter().filter_map(|b| Some(json!({"album": format!("bin:{}", b.id), "name": b.name, "looks_for": cull::smart(b)?, "photos": cull::found(&p, b)}))));
    Ok(json!({"photos": rows, "found": hit.len(), "of": n, "albums": all}).into())
}
fn get(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let rows: Vec<Value> = photos(&p, a)?
        .iter()
        .map(|(s, c)| {
            let m = p.media.get(&c.media).with_context(|| format!("media:{}", c.media))?;
            let mut o = about(&p, m);
            let l = Lies::of(s, c, m);
            o["clip"] = json!(cid(c.id));
            // (of the photo, and those that its clip in this album has of its own)
            o["flags"] = json!(p.flags_seen(c));
            o["crop"] = json!(l.crop.map(|x| round(x, 5)));
            o["straighten"] = json!(round(l.turn, 3));
            o["flip_h"] = json!(l.flip.0);
            o["flip_v"] = json!(l.flip.1);
            let lines = upright::lines(c);
            if !lines.is_empty() {
                o["upright"] = json!(lines)
            }
            o["exported_at"] = json!(l.pixels());
            o["graded"] = json!(crate::strip::graded(c));
            let above = hdr::now(c, m);
            if above > 0.0 {
                o["hdr"] = json!(round(above as f64, 1))
            }
            if let Some(b) = blur::told(&p, s, c, m) {
                o["lens_blur"] = b
            }
            let parts = parts::of_photo(&p, c);
            if !parts.is_empty() {
                o["masks"] = json!(parts)
            }
            let colours = point::told(&p, c);
            if !colours.is_empty() {
                o["colours"] = json!(colours)
            }
            let spots = repair::told(c);
            if !spots.is_empty() {
                o["repaired"] = json!(spots)
            }
            if c.group != 0 {
                o["group"] = json!({"group": format!("group:{}", c.group), "photos": s.video.iter().flat_map(|t| &t.clips).filter(|x| x.group == c.group).count()})
            }
            // what it keeps of how 0.4 showed it, so that it looks as it did then
            let kept: Vec<&str> = [(c.by_frame, "perspective, vignette and sizes of effects by the frame of the album"), (m.decode.raw.curve_out, "light above white by the tone curve of its DNG")]
                .into_iter()
                .filter_map(|(on, what)| on.then_some(what))
                .collect();
            if !kept.is_empty() {
                o["as_in_0_4"] = json!(kept)
            }
            Ok(o)
        })
        .collect::<Result<_>>()?;
    Ok(json!({"photos": rows}).into())
}

// ------------------------------------------------------------------ where a photo lies
/// How a photo lies in the frame of its album, and what of it is left.
struct Lies {
    /// Size of the photo in pixels, and of one of them in the frame (they are square, unless the photo is stretched).
    size: (f64, f64),
    scale: (f64, f64),
    frame: (f64, f64),
    /// What is left, in shares of the photo that is not turned.
    crop: [f64; 4],
    /// Degrees clockwise.
    turn: f64,
    flip: (bool, bool),
    /// Turned in space: pitch and yaw in degrees. And what is done about its lens (`distort` of a clip), with its second term (`distort_edge`).
    tilt: [f64; 2],
    bent: f64,
    edge: f64,
    /// What is turned in space is seen by a camera two of these away: the height of the photo in the frame, or of the frame where it keeps that (`Clip::by_frame`).
    camera: f64,
}
impl Lies {
    fn of(s: &Sequence, c: &Clip, m: &MediaItem) -> Lies {
        let v = m.info.video.first();
        let size = v.map_or((1.0, 1.0), |v| (v.width.max(1) as f64, v.height.max(1) as f64));
        let frame = (s.width.max(1) as f64, s.height.max(1) as f64);
        let sc = schemas::clip_video();
        let t = c.local_time(moment(s, c));
        let (w, h) = pn_render::fitted(c, t, size.0, size.1, s);
        let cut = c.video.get(sc, cv::CROP, t).map(|x| x as f64);
        let flip = (c.video.b(sc, cv::FLIP_H, t), c.video.b(sc, cv::FLIP_V, t));
        // (a crop that does not stay is of the picture before it is mirrored)
        let mirrored = !c.video.b(sc, cv::CROP_STAYS, t);
        let [l, r, u, d] = cut;
        let (l, r) = if mirrored && flip.0 { (r, l) } else { (l, r) };
        let (u, d) = if mirrored && flip.1 { (d, u) } else { (u, d) };
        let crop = [l / w, u / h, 1.0 - (l + r) / w, 1.0 - (u + d) / h];
        let tilt = [cv::PITCH, cv::YAW].map(|k| c.video.f(sc, k, t) as f64);
        Lies { size, scale: (w / size.0, h / size.1), frame, crop, turn: c.video.f(sc, cv::ROTATION, t) as f64, flip, tilt, bent: c.video.f(sc, cv::DISTORT, t) as f64, edge: c.video.f(sc, cv::DISTORT_EDGE, t) as f64, camera: if c.by_frame { frame.1 } else { h } }
    }
    /// The frame of the album in pixels of the file: as many as lie evenly about the middle of the photo, so that each pixel of the file is one of it.
    fn whole(&self) -> (u32, u32) {
        let even = |frame: f64, scale: f64, n: f64| (n + 2.0 * ((frame / scale - n) * 0.5).round()).max(if n % 2.0 == 1.0 { 1.0 } else { 2.0 }) as u32;
        (even(self.frame.0, self.scale.0, self.size.0), even(self.frame.1, self.scale.1, self.size.1))
    }
    /// What is left of it in that frame: left, top, right, bottom (what lies beyond the frame is not seen).
    fn window(&self) -> [u32; 4] {
        let (w, h) = self.whole();
        let axis = |full: u32, n: f64, at: f64, len: f64| -> (u32, u32) {
            let a = (full as f64 - n) * 0.5 + (at * n).round();
            let b = a + (len * n).round().max(1.0);
            let a = a.clamp(0.0, full as f64 - 1.0);
            (a as u32, b.clamp(a + 1.0, full as f64) as u32)
        };
        let ((x0, x1), (y0, y1)) = (axis(w, self.size.0, self.crop[0], self.crop[2]), axis(h, self.size.1, self.crop[1], self.crop[3]));
        [x0, y0, x1, y1]
    }
    /// Pixels of the file that are left.
    fn pixels(&self) -> [u32; 2] {
        let [x0, y0, x1, y1] = self.window();
        [x1 - x0, y1 - y0]
    }
    /// The photo is turned on its side by so many quarters: what was left of it is what is left, wherever it lies now.
    fn turned(&self, quarters: u16) -> [f64; 4] {
        let [x, y, w, h] = self.crop;
        // (mirrored one way it turns the other way round)
        match if self.flip.0 != self.flip.1 { (4 - quarters % 4) % 4 } else { quarters % 4 } {
            1 => [1.0 - y - h, x, h, w],
            2 => [1.0 - x - w, 1.0 - y - h, w, h],
            3 => [y, 1.0 - x - w, h, w],
            _ => [x, y, w, h],
        }
    }
    /// Writes what is left of it.
    fn set_crop(&self, c: &mut Clip, r: [f64; 4]) -> Result<()> {
        let (sc, w, h) = (schemas::clip_video(), self.size.0 * self.scale.0, self.size.1 * self.scale.1);
        let cut = [r[0] * w, (1.0 - r[0] - r[2]) * w, r[1] * h, (1.0 - r[1] - r[3]) * h].map(|x| if x < 1e-4 { 0.0 } else { x as f32 });
        c.video.set(sc, "crop", cut, None)?;
        // it lies on the frame while the photo turns below it
        c.video.set_f(sc, "crop_stays", (cut != [0.0; 4]) as u8 as f32)
    }
    /// All of a rectangle lies on the photo that is turned about its middle.
    fn holds(&self, r: [f64; 4], turn: f64) -> bool {
        let (c, s) = (turn.to_radians().cos(), turn.to_radians().sin());
        let half = (self.size.0 * 0.5, self.size.1 * 0.5);
        let lens = pn_vision::lens::Model::of(self.bent, self.edge);
        if self.tilt != [0.0; 2] || !lens.is_none() {
            // as the renderer places it: turned in space, and within that the lens
            let back = pn_render::sizing::turned(turn, self.tilt[0], self.tilt[1], self.camera).inverse();
            let far = half.0.hypot(half.1);
            // (what its lens bends is not inside when its corners are)
            let n = if lens.is_none() { 1 } else { 32 };
            let edges = (0..=n).map(|i| i as f64 / n as f64).flat_map(|t| [(t, 0.0), (t, 1.0), (0.0, t), (1.0, t)]);
            return edges.map(|(a, b)| (r[0] + a * r[2], r[1] + b * r[3])).all(|(x, y)| {
                let q = back.apply([(x - 0.5) * self.size.0 * self.scale.0, (y - 0.5) * self.size.1 * self.scale.1, 1.0]);
                if q[2] <= 1e-6 {
                    return false;
                }
                let (a, b) = (q[0] / q[2] / self.scale.0, q[1] / q[2] / self.scale.1);
                let f = lens.factor((a.hypot(b) / far).powi(2));
                f > 0.0 && (a * f).abs() <= half.0 + 1e-3 && (b * f).abs() <= half.1 + 1e-3
            });
        }
        [(r[0], r[1]), (r[0] + r[2], r[1]), (r[0], r[1] + r[3]), (r[0] + r[2], r[1] + r[3])].iter().all(|(x, y)| {
            let (u, v) = ((x - 0.5) * self.size.0, (y - 0.5) * self.size.1);
            // back to where it was before it was turned
            let (a, b) = (u * c + v * s, -u * s + v * c);
            a.abs() <= half.0 + 1e-3 && b.abs() <= half.1 + 1e-3
        })
    }
    /// The largest rectangle of a shape about a place that lies on it. `most`: no larger than that (shares of the width).
    fn largest(&self, shape: f64, turn: f64, about: (f64, f64)) -> [f64; 4] {
        let of = |w: f64| {
            let h = w * self.size.0 / shape / self.size.1;
            [about.0 - w * 0.5, about.1 - h * 0.5, w, h]
        };
        let inside = |r: [f64; 4]| r[0] >= -1e-9 && r[1] >= -1e-9 && r[0] + r[2] <= 1.0 + 1e-9 && r[1] + r[3] <= 1.0 + 1e-9 && self.holds(r, turn);
        let (mut lo, mut hi) = (0.0, 1.0);
        if inside(of(1.0)) {
            return of(1.0);
        }
        for _ in 0..40 {
            let m = (lo + hi) * 0.5;
            if inside(of(m)) { lo = m } else { hi = m }
        }
        // whole pixels, so that nothing is made up at its border
        let w = (lo * self.size.0 + 1e-6).floor().max(1.0) / self.size.0;
        of(w)
    }
}
impl Lies {
    /// Where a part of the picture of its file (shares of it, mirrored, turned and in perspective as nothing) is seen: the box around it, in the shares of
    /// the photo that a crop has. Mirrored first, then turned (`pn_render::plan::geometry`); the lens as `holds` has it.
    fn seen(&self, [x, y, w, h]: [f64; 4], turn: f64) -> [f64; 4] {
        let x = if self.flip.0 { 1.0 - x - w } else { x };
        let y = if self.flip.1 { 1.0 - y - h } else { y };
        let ahead = pn_render::sizing::turned(turn, self.tilt[0], self.tilt[1], self.camera);
        let (lens, far) = (pn_vision::lens::Model::of(self.bent, self.edge), (self.size.0 * 0.5).hypot(self.size.1 * 0.5));
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for (u, v) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
            let p = ((u - 0.5) * self.size.0, (v - 0.5) * self.size.1);
            // (the point that the lens takes there, of both its terms: `holds` goes the other way)
            let a = lens.corrected([p.0 / far, p.1 / far]).map_or(p, |a| (a[0] * far, a[1] * far));
            let q = ahead.apply([a.0 * self.scale.0, a.1 * self.scale.1, 1.0]);
            let z = q[2].max(1e-6);
            let at = [q[0] / z / (self.size.0 * self.scale.0) + 0.5, q[1] / z / (self.size.1 * self.scale.1) + 0.5];
            (0..2).for_each(|i| (lo[i], hi[i]) = (lo[i].min(at[i]), hi[i].max(at[i])))
        }
        [lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1]]
    }
    /// The largest rectangle of a shape wherever it lies: a photo that is turned in space has more room at one side.
    fn roomiest(&self, shape: f64, turn: f64) -> [f64; 4] {
        let mut best = self.largest(shape, turn, (0.5, 0.5));
        if self.tilt == [0.0; 2] {
            return best;
        }
        let mut step = 0.08;
        while step > 0.002 {
            let at = (best[0] + best[2] * 0.5, best[1] + best[3] * 0.5);
            let next = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)].iter().map(|d| self.largest(shape, turn, (at.0 + d.0 * step, at.1 + d.1 * step))).max_by(|a, b| a[2].total_cmp(&b[2]));
            match next.filter(|n| n[2] > best[2]) {
                Some(n) => best = n,
                None => step *= 0.5,
            }
        }
        best
    }
}
impl Lies {
    /// What is left of a photo that lay as `before` and is turned by an angle now: no corner is without it. It has the shape that it had, and is no larger than it was.
    fn left_of(&self, before: &Lies, angle: f64) -> [f64; 4] {
        let r = self.crop;
        let k = r[2] * self.size.0 / (r[3] * self.size.1);
        let whole = (r[2] - 1.0).abs() < 1e-6 && (r[3] - 1.0).abs() < 1e-6;
        let full = whole || (before.roomiest(self.size.0 / self.size.1, before.turn)[2] - r[2]).abs() < 2.0 / self.size.0;
        match full {
            true => self.roomiest(self.size.0 / self.size.1, angle),
            false if self.holds(r, angle) => r,
            false => self.largest(k, angle, (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)),
        }
    }
}
/// What a crop has room for on a photo (shares of the photo that is not turned: x, y, width, height).
pub struct Room(Lies);
/// The room of a photo, as it lies now.
pub fn room(s: &Sequence, c: &Clip, m: &MediaItem) -> Room {
    Room(Lies::of(s, c, m))
}
impl Room {
    pub fn crop(&self) -> [f64; 4] {
        self.0.crop
    }
    /// Degrees clockwise that it is turned by.
    pub fn turn(&self) -> f64 {
        self.0.turn
    }
    /// Pixels of the photo.
    pub fn size(&self) -> [f64; 2] {
        [self.0.size.0, self.0.size.1]
    }
    fn holds(&self, r: [f64; 4], turn: f64) -> bool {
        r[0] >= -1e-9 && r[1] >= -1e-9 && r[0] + r[2] <= 1.0 + 1e-9 && r[1] + r[3] <= 1.0 + 1e-9 && self.0.holds(r, turn)
    }
    /// From one crop towards another one as far as the photo goes. What is only moved slides along the border.
    pub fn towards(&self, from: [f64; 4], to: [f64; 4]) -> [f64; 4] {
        let moved = (from[2] - to[2]).abs() < 1e-9 && (from[3] - to[3]).abs() < 1e-9;
        let parts: &[[usize; 4]] = if moved { &[[1, 0, 1, 0], [0, 1, 0, 1]] } else { &[[1, 1, 1, 1]] };
        parts.iter().fold(from, |now, part| {
            let at = |k: f64| -> [f64; 4] { std::array::from_fn(|i| if part[i] == 1 { now[i] + (to[i] - from[i]) * k } else { now[i] }) };
            if self.holds(at(1.0), self.0.turn) {
                return at(1.0);
            }
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..40 {
                let m = (lo + hi) * 0.5;
                if self.holds(at(m), self.0.turn) { lo = m } else { hi = m }
            }
            at(lo)
        })
    }
    /// What is left of a crop of a photo that was turned by `was` degrees when it is turned by `turn`: of the same shape, and it goes along with what is seen in it.
    /// (It stays where it is where more of it is left so: the photo has another border there.)
    pub fn turned(&self, r: [f64; 4], was: f64, turn: f64) -> [f64; 4] {
        let (w, h) = self.0.size;
        let k = r[2] * w / (r[3] * h);
        let (sin, cos) = (turn - was).to_radians().sin_cos();
        let (x, y) = ((r[0] + r[2] * 0.5 - 0.5) * w, (r[1] + r[3] * 0.5 - 0.5) * h);
        let about = |at: (f64, f64)| {
            let same = [at.0 - r[2] * 0.5, at.1 - r[3] * 0.5, r[2], r[3]];
            if self.holds(same, turn) { same } else { self.0.largest(k, turn, at) }
        };
        let (along, here) = (about(((x * cos - y * sin) / w + 0.5, (x * sin + y * cos) / h + 0.5)), about((r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)));
        if here[2] > along[2] { here } else { along }
    }
}
/// A shape by its name: for a photo that stands upright it stands upright, unless it is said which way ("9:16").
fn shape(v: &str, l: &Lies) -> Result<f64> {
    let own = l.size.0 / l.size.1;
    if v == "original" {
        return Ok(own);
    }
    let (a, b) = v.split_once([':', '/', 'x']).with_context(|| format!("aspect: '{v}' is no shape: original, {}", SHAPES.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")))?;
    let n = |x: &str| x.trim().parse::<f64>().ok().filter(|x| *x > 0.0 && *x < 100.0);
    let (a, b) = (n(a).with_context(|| format!("aspect: '{v}' is no shape"))?, n(b).with_context(|| format!("aspect: '{v}' is no shape"))?);
    let k = a / b;
    Ok(if own < 1.0 && k > 1.0 && SHAPES.iter().any(|s| s.0 == v) { 1.0 / k } else { k })
}
/// What is shown of the codes that the nodes of a photo work in. None: there is no such picture.
pub fn shown(p: &ProjectRef, s: &SequenceRef, c: &Clip) -> Option<like::Display> {
    // (a picture without a grade is shown as it is stored: the nodes that it gets work in another space)
    if c.grade.as_ref().is_none_or(|g| g.output == 0) {
        let mut q = Project::clone(p);
        if ed::mutate_grade(&mut q, s.id, c.id, |_| Ok(())).is_ok() {
            let q: ProjectRef = std::sync::Arc::new(q);
            let s = q.seq(s.id)?.clone();
            return of_nodes(&q, &s, s.clip(c.id)?);
        }
    }
    of_nodes(p, s, c)
}
fn of_nodes(p: &ProjectRef, s: &SequenceRef, c: &Clip) -> Option<like::Display> {
    let plan = Plan::build(p, s, s.rate.snap_down(moment(s, c)), &RenderOpts { only: Some(c.id), ..RenderOpts::new(64, 64) });
    let l = plan.items.iter().find_map(|i| match i {
        pn_render::Item::Layer(l) if l.clip.id == c.id => Some(l),
        _ => None,
    })?;
    let st = plan.stages(l);
    let drt = match st.out {
        pn_render::OutStage::Drt => plan.rendering_of(l, st.node.gamut),
        _ => pn_render::Rendering { drt: pn_color::Drt::None, ..plan.rendering() }.params(st.node.gamut, plan.out),
    };
    Some(like::Display { space: st.node, drt })
}
/// Where in the frame of its album a photo is seen, without what is cropped: left, top, width, height in shares of the frame.
pub fn part(s: &Sequence, c: &Clip, m: &MediaItem) -> [f32; 4] {
    let l = Lies::of(s, c, m);
    let ((w, h), [x0, y0, x1, y1]) = (l.whole(), l.window());
    [x0 as f32 / w as f32, y0 as f32 / h as f32, (x1 - x0) as f32 / w as f32, (y1 - y0) as f32 / h as f32]
}
/// What is left of a photo, as left, top, right, bottom in shares of the picture its camera made of it; None where more than a crop was done to it (straightened,
/// mirrored, turned, in perspective, of its lens): that picture with this cut out is the photo then.
pub fn kept(s: &Sequence, c: &Clip, m: &MediaItem) -> Option<[f32; 4]> {
    let l = Lies::of(s, c, m);
    let plain = m.decode.turn == 0 && l.turn == 0.0 && l.flip == (false, false) && l.tilt == [0.0; 2] && l.bent == 0.0 && l.edge == 0.0;
    let [x, y, w, h] = l.crop.map(|v| v.clamp(0.0, 1.0) as f32);
    (plain && w > 0.0 && h > 0.0).then_some([x, y, (x + w).min(1.0), (y + h).min(1.0)])
}
/// How much of a photo that is not cropped Compose keeps, in width and in height.
const TIGHTER: f64 = 0.8;
/// The frame of its album in pixels of the photo: each of them is one of it.
pub fn whole(s: &Sequence, c: &Clip, m: &MediaItem) -> (u32, u32) {
    Lies::of(s, c, m).whole()
}
/// Values that a photo can have, each within its bounds.
fn checked(v: &serde_json::Map<String, Value>) -> Result<()> {
    let nodes = schemas::node();
    let geometry = settings::OF_ONE;
    let own: Vec<String> = values::all().collect();
    for k in v.keys() {
        // (how its file is read is of the Media page, and can be set here too)
        ensure!(settings::of_value(k).is_some() || decode::is_raw(k), "values: a photo has no '{k}'. Did you mean {}?", nearest(k, geometry.iter().copied().chain(["hdr", "lens_blur", "lens_blur_focus", "lens_blur_blades", "white_balance", "look", "look_amount", "profile", "profile_amount"]).chain(effects::ALL.iter().map(|e| e.0)).chain(own.iter().map(String::as_str)).chain(nodes.defs.iter().map(|d| d.id))).join(", "));
    }
    v.iter().filter(|(k, _)| !geometry.contains(&k.as_str())).try_for_each(|(k, x)| values::within(k, x))
}
fn edit(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let list = photos(&p0, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    let v = a.get("values").and_then(Value::as_object).context("values is required: {exposure: 0.5, crop: [0, 0, 1, 1]}")?;
    ensure!(!v.is_empty(), "values is empty");
    checked(v)?;
    let own = white::developed(&p0, &list, v)?;
    let v = own.as_ref().unwrap_or(v);
    let geometry = settings::OF_ONE;
    let number = |k: &str| values::By::of(k, v.get(k));
    let turn = number("straighten")?;
    if let Some(t) = turn.and_then(values::By::said) {
        ensure!((-45.0..=45.0).contains(&t), "straighten {t} is outside of -45..45 degrees; turn (0, 90, 180, 270) turns a photo on its side");
    }
    let side = number("turn")?;
    if let Some(t) = side {
        ensure!(t.said().is_none_or(|t| [0.0, 90.0, 180.0, 270.0].contains(&t)) && t.added().is_none_or(|t| t % 90.0 == 0.0), "turn {}: 0, 90, 180 or 270 degrees clockwise", v["turn"])
    }
    let mut elsewhere: Vec<(Id, Id)> = vec![];
    let tilt = [number("vertical")?, number("horizontal")?];
    ensure!(tilt.iter().flatten().filter_map(|t| t.said()).all(|t| (-45.0..=45.0).contains(&t)), "vertical and horizontal are degrees from -45 to 45");
    let bent = number("distortion")?;
    ensure!(bent.and_then(values::By::said).is_none_or(|b| (-100.0..=100.0).contains(&b)), "distortion is from -100 (lines bend inwards) to 100");
    let edge = number("edge_distortion")?;
    ensure!(edge.and_then(values::By::said).is_none_or(|b| (-100.0..=100.0).contains(&b)), "edge_distortion is from -100 to 100");
    let straight = v.get("upright").map(|u| upright::of(app, &p0, &list, u)).transpose()?;
    // (what is in each photo, where the crop of an aspect is to be placed by it)
    let compose = match v.get("compose") {
        None => false,
        Some(x) => x.as_bool().context("compose: true places the crop of an aspect by what is in the photo")?,
    };
    ensure!(!compose || v.get("aspect").is_some(), "compose places the crop of an aspect: name the aspect too (3:2, 4:5, 1:1, 9:16, original)");
    let seen: Vec<Vec<pn_vision::reframe::Interest>> = if compose {
        let mut v = vec![];
        for (_, c) in &list {
            let m = p0.media.get(&c.media).with_context(|| format!("media:{}", c.media))?;
            let pic = repair::picture(m)?;
            v.push(pn_vision::reframe::standing(&pic, pn_vision::reframe::look(&pic)?))
        }
        v
    } else {
        vec![]
    };
    let looks: Vec<(&String, &Value)> = v.iter().filter(|(k, _)| !geometry.contains(&k.as_str()) && !decode::is_raw(k) && !effects::is(k) && !looks::is(k) && !profile::is(k) && !hdr::is(k) && !blur::is(k) && k.as_str() != "white_balance").collect();
    let beside: Vec<(&String, &Value)> = v.iter().filter(|(k, _)| effects::is(k)).collect();
    // photos that are developed together
    let mates = if a.bool("alone") == Some(true) || v.keys().all(|k| geometry.contains(&k.as_str()) && !settings::LENS.contains(&k.as_str())) { vec![] } else { sets::mates(&p0, &list) };
    let together = |c: &Clip| c.group != 0 && a.bool("alone") != Some(true);
    let whites = white::find(app, &p0, &list, a.bool("alone") == Some(true), v.get("white_balance"))?;
    let (_, info) = app.mutate(a, "Develop", |p| {
        elsewhere.clear();
        // (a temperature that is named beside it has the last word)
        whites.iter().try_for_each(|w| white::put(p, w))?;
        profile::put(p, &list, a.bool("alone") == Some(true), v)?;
        looks::put(p, &list, a.bool("alone") == Some(true), v)?;
        hdr::put(p, &list, a.bool("alone") == Some(true), v)?;
        blur::put(p, &list, a.bool("alone") == Some(true), v)?;
        // the file itself lies on its side: wherever it is seen. What is left of it is the same part of it, in every album that has it
        if let Some(t) = side {
            elsewhere.extend(on_its_side(p, &list, t)?.into_iter().filter(|x| !list.iter().any(|l| (l.0.id, l.1.id) == *x)))
        }
        // (of photos that are named together those have it that can: a JPEG among camera RAW has nothing to develop)
        let some_raw = list.iter().any(|x| p.media.get(&x.1.media).is_some_and(|m| m.is_raw_photo()));
        let mut of_sets: Vec<(Id, &String, Value)> = vec![];
        for (i, (s, c0)) in list.iter().enumerate() {
            let came = p.groups.iter().find(|g| c0.group != 0 && g.id == c0.group).and_then(|g| g.white).filter(|w| (2000.0..=50_000.0).contains(&w[0]) && w[1].abs() <= 150.0);
            for (k, x) in v.iter().filter(|(k, _)| decode::is_raw(k)) {
                let m = p.media_mut(c0.media)?;
                if some_raw && !m.is_raw_photo() {
                    continue;
                }
                crate::applies::check_media(m, k)?;
                let x = white::more(m, k, x, came)?;
                decode::set_json(m, k, &x)?;
                of_sets.push((c0.group, k, x))
            }
            let m = p.media.get(&c0.media).cloned().with_context(|| format!("media:{}", c0.media))?;
            let sc = schemas::clip_video();
            let of = p.seq(s.id).cloned().context("album")?;
            let c = p.clip_mut(s.id, c0.id)?;
            let mut was = Lies::of(&of, c, &m);
            let before = Lies::of(&of, c, &m);
            let set = straight.as_ref().and_then(|s| s[i]);
            let angle = turn.map(|t| t.from(was.turn, 45.0)).or(set.map(|s| s[0])).unwrap_or(was.turn);
            (0..2).for_each(|k| was.tilt[k] = tilt[k].map(|t| t.from(was.tilt[k], 45.0)).or(set.map(|s| s[k + 1])).unwrap_or(was.tilt[k]));
            was.bent = bent.map_or(was.bent, |b| b.from(was.bent * 100.0, 100.0) / 100.0);
            was.edge = edge.map_or(was.edge, |b| b.from(was.edge * 100.0, 100.0) / 100.0);
            let moved = was.tilt != before.tilt || was.bent != before.bent || was.edge != before.edge || angle != before.turn;
            let whole = |r: [f64; 4]| (r[2] - 1.0).abs() < 1e-6 && (r[3] - 1.0).abs() < 1e-6;
            let mut crop = None;
            if let Some(x) = v.get("crop").and_then(|x| x.get("add")) {
                // as far as this photo has room for it
                let d: Vec<f64> = x.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
                ensure!(d.len() == 4, "crop: {{\"add\": [x, y, width, height]}} in shares of the photo");
                let mut to: [f64; 4] = std::array::from_fn(|k| was.crop[k] + d[k]);
                (2..4).for_each(|k| to[k] = to[k].max(0.02));
                crop = Some(Room(Lies::of(&of, c, &m)).towards(was.crop, to))
            } else if let Some(x) = v.get("crop") {
                let r: Vec<f64> = x.as_array().context("crop: [x, y, width, height] in shares of the photo")?.iter().filter_map(Value::as_f64).collect();
                let r: [f64; 4] = r.try_into().map_err(|_| anyhow!("crop: [x, y, width, height] in shares of the photo"))?;
                ensure!(r[2] > 0.0 && r[3] > 0.0 && r[0] >= -1e-9 && r[1] >= -1e-9 && r[0] + r[2] <= 1.0 + 1e-6 && r[1] + r[3] <= 1.0 + 1e-6, "crop {x} reaches beyond the photo: x, y, width and height are shares of it from its top left");
                ensure!(was.holds(r, angle), "crop {x}: a corner of it is not on '{}', which is turned by {angle} degrees; aspect finds the largest that is", m.name);
                crop = Some(r)
            }
            if let Some(x) = v.get("aspect") {
                ensure!(crop.is_none(), "crop or aspect, not both");
                let k = shape(x.as_str().context("aspect: a shape like 3:2, or original")?, &was)?;
                let about = if whole(was.crop) { (0.5, 0.5) } else { (was.crop[0] + was.crop[2] * 0.5, was.crop[1] + was.crop[3] * 0.5) };
                let about = if was.holds([about.0, about.1, 0.0, 0.0], angle) { about } else { (0.5, 0.5) };
                crop = Some(match seen.get(i) {
                    // as large as it can be, where it lies best on what is in the photo as it is seen (mirrored, straightened)
                    Some(seen) => {
                        let seen: Vec<pn_vision::reframe::Interest> = seen.iter().map(|x| {
                            let b = was.seen([x.bounds.x, x.bounds.y, x.bounds.w, x.bounds.h].map(f64::from), angle).map(|v| v as f32);
                            pn_vision::reframe::Interest { bounds: pn_vision::geom::Box2::new(b[0], b[1], b[2], b[3]), ..*x }
                        }).collect();
                        let seen = &seen;
                        let full = was.roomiest(k, angle);
                        // (a crop that is all of the photo has no room to go anywhere: then it is four fifths as wide and high, where something stands out)
                        let size = if full[2] > 0.999 && full[3] > 0.999 { [full[2] * TIGHTER, full[3] * TIGHTER] } else { [full[2], full[3]] };
                        if size[0] < full[2] { pn_vision::reframe::nearer(seen, full, size, |r| was.holds(r, angle)) } else { pn_vision::reframe::composed(seen, size, |r| was.holds(r, angle)).unwrap_or(full) }
                    }
                    None if whole(was.crop) => was.roomiest(k, angle),
                    None => was.largest(k, angle, about),
                })
            } else if crop.is_none() && (turn.is_some() || side.is_some() || moved) {
                crop = Some(was.left_of(&before, angle))
            }
            if let Some(r) = crop {
                was.set_crop(c, r)?
            }
            if let Some(u) = v.get("upright") {
                upright::keep(c, u)
            }
            if moved || turn.is_some() {
                c.video.set_f(sc, "rotation", angle as f32)?;
                c.video.set_f(sc, "pitch", was.tilt[0] as f32)?;
                c.video.set_f(sc, "yaw", was.tilt[1] as f32)?;
                c.video.set_f(sc, "distort", was.bent as f32)?;
                // (the second term where it is said: a photo that is only turned is not given one)
                if edge.is_some() {
                    c.video.set_f(sc, "distort_edge", was.edge as f32)?
                }
            }
            for k in ["flip_h", "flip_v"] {
                if let Some(x) = v.get(k) {
                    c.video.set_json(sc, k, x, None)?
                }
            }
            if !looks.is_empty() && !together(c0) {
                ed::mutate_grade(p, s.id, c0.id, |g| {
                    let n = g.nodes.iter_mut().find(|n| n.kind == NodeType::Corrector).context("the grade has no corrector")?;
                    for (k, x) in &looks {
                        values::set(n, k, x)?
                    }
                    Ok(())
                })?;
            }
        }
        let mut seen = std::collections::HashSet::new();
        for (s, c0) in list.iter().filter(|x| together(&x.1) && !looks.is_empty() && seen.insert(x.1.group)) {
            sets::set_shared(p, s.id, c0.group, &looks)?
        }
        let mut seen = std::collections::HashSet::new();
        // (how something is done that one of them has not is nothing to it, as long as another one has it)
        let can = |c: &Clip| match p.groups.iter().find(|g| together(c) && g.id == c.group) {
            Some(g) => effects::can(&g.fx, &beside),
            None => effects::can(&c.fx, &beside),
        };
        let none = !list.iter().any(|x| can(&x.1));
        for (s, c0) in list.iter().filter(|_| !beside.is_empty()) {
            let ids: Vec<Id> = beside.iter().map(|_| p.new_id()).collect();
            if !together(c0) {
                effects::change(&mut p.clip_mut(s.id, c0.id)?.fx, &ids, &beside, none)?
            } else if seen.insert(c0.group) {
                let g = p.groups.iter_mut().find(|g| g.id == c0.group).with_context(|| format!("no group:{}", c0.group))?;
                effects::change(&mut g.fx, &ids, &beside, none)?
            }
        }
        // (a JPEG beside its RAW has nothing to develop)
        // (the photos of a set were taken with one lens)
        for (s, c0) in mates.iter().filter(|_| bent.is_some() || edge.is_some()) {
            let m = p.media.get(&c0.media).cloned().with_context(|| format!("media:{}", c0.media))?;
            let of = p.seq(s.id).cloned().context("album")?;
            let c = p.clip_mut(s.id, c0.id)?;
            let before = Lies::of(&of, c, &m);
            let mut now = Lies::of(&of, c, &m);
            now.bent = bent.map_or(now.bent, |b| b.from(now.bent * 100.0, 100.0) / 100.0);
            now.edge = edge.map_or(now.edge, |b| b.from(now.edge * 100.0, 100.0) / 100.0);
            now.set_crop(c, now.left_of(&before, now.turn))?;
            if bent.is_some() {
                c.video.set_f(schemas::clip_video(), "distort", now.bent as f32)?
            }
            if edge.is_some() {
                c.video.set_f(schemas::clip_video(), "distort_edge", now.edge as f32)?
            }
        }
        for c in mates.iter().map(|x| &x.1) {
            // (as the one of its set that was named)
            for (_, k, x) in of_sets.iter().filter(|x| x.0 == c.group) {
                let m = p.media_mut(c.media)?;
                if m.is_raw_photo() {
                    decode::set_json(m, k, x)?
                }
            }
        }
        Ok(())
    })?;
    if !app.rehearsing(a) {
        app.white_autos.after(app, v, &whites, &list.iter().chain(&mates).collect::<Vec<_>>())
    }
    // (while somebody pulls a slider the page finds it for the photo that is looked at)
    let near = v.keys().any(|k| blur::is(k)) && app.engine.doc.gesture_base().is_none();
    if (side.is_some() || near) && !app.rehearsing(a) {
        parts::find(app, c, &list.iter().chain(&mates).map(|x| (x.0.id, x.1.id)).chain(elsewhere.iter().copied()).collect::<Vec<_>>())
    }
    let p = app.project();
    let row = |s: Id, c: Id| {
        let s = p.seq(s)?;
        let c = s.clip(c)?;
        let l = Lies::of(s, c, p.media.get(&c.media)?);
        Some(json!({"clip": cid(c.id), "media": mid(c.media), "crop": l.crop.map(|x| round(x, 5)), "straighten": round(l.turn, 3), "exported_at": l.pixels()}))
    };
    let mut o = json!({"photos": list.iter().filter_map(|(s, c)| row(s.id, c.id)).collect::<Vec<_>>()});
    if !mates.is_empty() {
        o["changed_with_their_group"] = json!(mates.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>())
    }
    // what these numbers are, where the node keeps others (G-52a); a factor of earlier versions is told
    v.iter().for_each(|(k, x)| crate::value::factor_like(schemas::node(), k, x));
    let said: serde_json::Map<String, Value> = v.keys().filter_map(|k| Some((k.clone(), json!(pn_model::spoken::says("node", schemas::node().def(k)?)?)))).collect();
    if !said.is_empty() {
        o["numbers"] = json!(said)
    }
    if own.is_some() {
        let now = |x: &Photo| Some((cid(x.1.id), white::now(p.media.get(&x.1.media)?)));
        o["developed_for"] = json!(list.iter().filter_map(now).map(|(c, [k, t])| json!({"clip": c, "kelvin": k, "tint": t})).collect::<Vec<_>>())
    }
    if !whites.is_empty() {
        o["white_balance"] = json!(whites.iter().map(white::said).collect::<Vec<_>>())
    }
    let others: Vec<Value> = elsewhere.iter().filter_map(|(s, c)| row(*s, *c)).collect();
    if !others.is_empty() {
        o["turned_in_other_albums"] = json!(others)
    }
    // (Compose of a photo in which nothing stands out leaves it as it is, and says so)
    let plain: Vec<String> = list.iter().zip(&seen).filter(|(_, x)| x.is_empty()).map(|((_, c), _)| cid(c.id)).collect();
    if !plain.is_empty() {
        o["nothing_stands_out"] = json!(plain)
    }
    Ok(with(info, o).into())
}
/// The files of photos lie on their side (degrees clockwise; so much more: as it is seen), wherever they are seen. Returns where that is: album and clip.
fn on_its_side(p: &mut Project, list: &[Photo], by: values::By) -> Result<Vec<(Id, Id)>> {
    let mut was: Vec<std::sync::Arc<MediaItem>> = vec![];
    for (_, c) in list {
        let m = p.media.get(&c.media).cloned().with_context(|| format!("media:{}", c.media))?;
        // (the file is turned below its mirror: there right is left)
        let on = |k: usize| c.video.b(schemas::clip_video(), k, Time::ZERO);
        let more = by.added().map(|d| if on(cv::FLIP_H) != on(cv::FLIP_V) { -d } else { d });
        let degrees = more.map_or_else(|| by.said().unwrap_or(0.0), |d| (m.decode.turn as f64 + d).rem_euclid(360.0)) as u16;
        if m.decode.turn != degrees && !was.iter().any(|w| w.id == m.id) {
            p.media_mut(m.id)?.set_turn(degrees);
            was.push(m)
        }
    }
    turned::went(p, &was)
}
/// Media that are meant, photos of albums or of the pool.
fn media(p: &Project, a: &Args) -> Result<Vec<Id>> {
    let mut out: Vec<Id> = vec![];
    if a.get("ids").is_none() {
        out = photos(p, a)?.iter().map(|x| x.1.media).collect();
    }
    for v in a.strings("ids") {
        let id = match v.split_once(':') {
            Some(("clip", n)) => {
                let n: Id = n.parse().ok().with_context(|| format!("ids: '{v}'"))?;
                p.sequences.having_id(n).find_map(|s| s.clip(n)).map(|c| c.media).with_context(|| format!("{v} is not in this project"))?
            }
            _ => v.trim_start_matches("media:").parse().ok().with_context(|| format!("ids: '{v}' is no photo (media:7, clip:12)"))?,
        };
        still(p, id)?;
        if !out.contains(&id) {
            out.push(id)
        }
    }
    ensure!(!out.is_empty(), "ids (or album) is required");
    Ok(out)
}
fn tag(app: &App, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let ids = media(&p0, a)?;
    let mut v = serde_json::Map::new();
    // (a word that is no colour gets the colours, not the words of the parser; red is a word that people bring with them)
    if let Some(x) = a.get("color") {
        serde_json::from_value::<pn_model::LabelColor>(x.clone()).map_err(|_| anyhow!("color: {x} is no colour of a label (none, orange, apricot, yellow, lime, olive, green, teal, navy, blue, purple, violet, pink, tan, beige, brown, chocolate); a red label of Lightroom comes in as orange"))?;
    }
    // (label is the name of the undo step)
    for (k, to) in [("rating", "rating"), ("color", "label"), ("notes", "notes")] {
        if let Some(x) = a.get(k) {
            v.insert(to.into(), x.clone());
        }
    }
    let (add, remove) = (a.strings("add"), a.strings("remove"));
    let says: Vec<(&str, &str)> = info::FIELDS.iter().filter_map(|k| Some((*k, a.str(k)?))).collect();
    // (flags=[] clears them; a word that is no colour gets the colours, not the words of the parser)
    let flags: Option<Vec<pn_model::LabelColor>> = a.get("flags").map(|f| serde_json::from_value(f.clone()).map_err(|_| anyhow!("flags: {f} is no list of the colours of labels (orange, apricot, yellow, lime, olive, green, teal, navy, blue, purple, violet, pink, tan, beige, brown, chocolate); a red label of Lightroom comes in as orange"))).transpose()?;
    ensure!(!v.is_empty() || flags.is_some() || !add.is_empty() || !remove.is_empty() || !says.is_empty(), "nothing to write: rating, color, flags, notes, title, artist, copyright, add or remove (keywords)");
    let (_, info) = app.mutate(a, "Tag photos", |p| {
        for id in &ids {
            let m = p.media_mut(*id)?;
            for (k, x) in &v {
                super::media::set_one(m, k, x)?
            }
            says.iter().for_each(|(k, x)| super::objects::set_field(m, k, x));
            if let Some(f) = &flags {
                m.flags = pn_model::flags_of(f.iter().copied())
            }
            m.keywords.retain(|k| !remove.contains(k));
            for k in add.iter().map(|k| k.trim()).filter(|k| !k.is_empty()) {
                if !m.keywords.iter().any(|x| x == k) {
                    m.keywords.push(k.into())
                }
            }
        }
        Ok(())
    })?;
    let p = app.project();
    let rows: Vec<Value> = ids.iter().filter_map(|i| p.media.get(i)).map(|m| json!({"media": mid(m.id), "rating": m.rating, "label": m.label, "flags": m.flags, "keywords": m.keywords})).collect();
    Ok(with(info, json!({"photos": rows})).into())
}

// ------------------------------------------------------------------ export
/// What a photo is made smaller to; never larger than it is.
fn sized(a: &Args, w: u32, h: u32) -> Result<(u32, u32)> {
    let Some(v) = a.get("within") else { return Ok((w, h)) };
    let o = v.as_object().context("within: {long: 2048}, {short}, {width, height}, {percent} or {megapixels}")?;
    let n = |k: &str| -> Result<Option<f64>> { o.get(k).map(|x| x.as_f64().filter(|x| *x > 0.0).with_context(|| format!("within.{k}: {x}"))).transpose() };
    if let Some(k) = o.keys().find(|k| !["long", "short", "width", "height", "percent", "megapixels"].contains(&k.as_str())) {
        bail!("within has no '{k}': long, short, width, height, percent, megapixels")
    }
    let (fw, fh) = (w as f64, h as f64);
    let mut k = f64::MAX;
    let mut take = |x: Option<f64>, of: f64| if let Some(x) = x { k = k.min(x / of) };
    take(n("long")?, fw.max(fh));
    take(n("short")?, fw.min(fh));
    take(n("width")?, fw);
    take(n("height")?, fh);
    take(n("percent")?, 100.0);
    if let Some(m) = n("megapixels")? {
        k = k.min((m * 1e6 / (fw * fh)).sqrt())
    }
    ensure!(k < f64::MAX, "within is empty: long, short, width, height, percent or megapixels");
    let k = k.min(1.0);
    Ok((((fw * k).round() as u32).max(1), ((fh * k).round() as u32).max(1)))
}
/// A photo that is made smaller by the mean of what each pixel covers, in light, while its rows come.
struct Smaller {
    w: usize,
    h: usize,
    /// How much of each pixel of a row (of each row) lies in one that is made.
    xs: Vec<Vec<(usize, f32)>>,
    ys: Vec<Vec<(usize, f32)>>,
    from: usize,
    /// Its light, as far as it came.
    px: Vec<[f32; 4]>,
    space: String,
}
impl Smaller {
    fn new(of: [u32; 2], to: [u32; 2], space: &str) -> Smaller {
        let cover = |n: u32, of: u32| -> Vec<Vec<(usize, f32)>> {
            let k = of as f64 / n as f64;
            (0..n)
                .map(|x| {
                    let (a, b) = (x as f64 * k, (x + 1) as f64 * k);
                    (a.floor() as usize..(b.ceil() as usize).min(of as usize)).map(|j| (j, (((j + 1) as f64).min(b) - (j as f64).max(a)) as f32 / k as f32)).filter(|c| c.1 > 0.0).collect()
                })
                .collect()
        };
        let [w, h] = to;
        Smaller { w: w as usize, h: h as usize, xs: cover(w, of[0]), ys: cover(h, of[1]), from: of[0] as usize, px: vec![[0.0; 4]; w as usize * h as usize], space: space.into() }
    }
    /// Rows from this one on, behind those before them.
    fn put(&mut self, from: usize, px: &[[f32; 4]]) {
        use rayon::prelude::*;
        let (w, end) = (self.w, from + px.len() / self.from);
        let (tf, xs) = (pn_color::space(&self.space).tf, &self.xs);
        // as narrow as they are going to be
        let mut narrow = vec![[0f32; 4]; w * (end - from)];
        narrow.par_chunks_mut(w).zip(px.par_chunks(self.from)).for_each(|(out, row)| {
            let light: Vec<[f32; 4]> = row.iter().map(|p| [tf.decode(p[0] as f64) as f32, tf.decode(p[1] as f64) as f32, tf.decode(p[2] as f64) as f32, p[3]]).collect();
            for (o, c) in out.iter_mut().zip(xs) {
                for (j, k) in c {
                    (0..4).for_each(|c| o[c] += light[*j][c] * k)
                }
            }
        });
        // and what they are of the rows that they lie in
        let first = self.ys.partition_point(|r| r.last().is_some_and(|r| r.0 < from));
        let last = self.ys.partition_point(|r| r.first().is_some_and(|r| r.0 < end));
        self.px[first * w..last.max(first) * w].par_chunks_mut(w).zip(&self.ys[first..last.max(first)]).for_each(|(out, rows)| {
            for (j, k) in rows.iter().filter(|r| (from..end).contains(&r.0)) {
                for (o, p) in out.iter_mut().zip(&narrow[(j - from) * w..]) {
                    (0..4).for_each(|c| o[c] += p[c] * k)
                }
            }
        })
    }
    fn done(mut self) -> pn_media::Image {
        use rayon::prelude::*;
        let tf = pn_color::space(&self.space).tf;
        self.px.par_iter_mut().for_each(|o| (0..3).for_each(|c| o[c] = tf.encode(o[c] as f64) as f32));
        pn_media::Image { w: self.w as u32, h: self.h as u32, px: self.px, color_space: self.space }
    }
}
/// A picture of an album that its photo is cut out of can be made.
fn fits(l: &Lies, name: &str) -> Result<()> {
    let (w, h) = l.whole();
    ensure!(w <= 16384 && h <= 16384, "'{name}' needs a frame of {w}x{h} pixels in this album, more than the 16384 a picture can have on a side: give the album a frame of its shape (photo op=album, album, size)");
    Ok(())
}
/// How a photo is drawn as it is seen in its album, at the size of its file: with what lies over it and with the effects of its track and of the album. And the part of
/// that picture that is the photo: left, top, width, height.
fn drawing(p: &Project, s: &SequenceRef, c: &Clip, m: &MediaItem, space: Option<&str>) -> Result<(Plan, [u32; 4])> {
    drawing_at(p, s, c, m, space, 1.0)
}
/// The same, so much smaller.
fn drawing_at(p: &Project, s: &SequenceRef, c: &Clip, m: &MediaItem, space: Option<&str>, scale: f64) -> Result<(Plan, [u32; 4])> {
    let l = Lies::of(s, c, m);
    fits(&l, &m.name)?;
    let (w, h) = l.whole();
    let t = moment(s, c);
    // the album with a frame in which each pixel of the file is one: nothing is sampled again unless something asks for it
    let mut p = p.clone();
    let natural = s.scaling_of(c, c.local_time(t)) == 3;
    ed::resize(&mut p, s.id, w, h)?;
    let k = p.clip_mut(s.id, c.id)?;
    if natural {
        // (it has its own size already; its frame is a pixel larger or smaller at the most)
        k.video = c.video.clone()
    }
    // what is cut off is cut off between pixels: the renderer would soften an edge that lies inside of one
    let [x0, y0, x1, y1] = l.window().map(|x| x as usize);
    let (ox, oy) = ((w as f64 - l.size.0) * 0.5, (h as f64 - l.size.1) * 0.5);
    let cut = [x0 as f64 - ox, ox + l.size.0 - x1 as f64, y0 as f64 - oy, oy + l.size.1 - y1 as f64].map(|x| x.max(0.0) as f32);
    if l.crop != [0.0, 0.0, 1.0, 1.0] {
        k.video.set(schemas::clip_video(), "crop", cut, None)?;
        k.video.set_f(schemas::clip_video(), "crop_stays", 1.0)?
    }
    let of = |n: u32| ((n as f64 * scale).round() as u32).max(1);
    let o = RenderOpts { quality: Quality::High, exact: scale == 1.0, output: space.map(str::to_string), beyond: true /* only exr takes a camera's log */, ..RenderOpts::new(of(w), of(h)) };
    let p = std::sync::Arc::new(p);
    let [x0, y0, x1, y1] = l.window();
    let (from, to) = (|n: u32| (n as f64 * scale).ceil() as u32, |n: u32| (n as f64 * scale).floor() as u32);
    let ([x0, y0], [x1, y1]) = ([from(x0), from(y0)], [to(x1).max(from(x0) + 1), to(y1).max(from(y0) + 1)]);
    Ok((Plan::build(&p, p.seq(s.id).context("album")?, t, &o), [x0, y0, x1 - x0, y1 - y0]))
}
/// The memory that a photo needs on its way into a file until its rows are there, as it was measured (tests/photo_memory.rs): what camera RAW is developed in, however large it is, and the
/// photo; and what its effects, and the steps of a grade that look around themselves, work in, as large as the frame that it lies in (one photo at a time is drawn in such: `render_rows`).
/// One that cannot be drawn row by row is there as a whole.
fn parts_of(p: &Project, s: &Sequence, c: &Clip, m: &MediaItem) -> (u64, u64) {
    let l = Lies::of(s, c, m);
    let (w, h) = l.whole();
    let set = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    let nodes = || c.grade.iter().chain(set.iter().flat_map(|g| g.pre.iter().chain(&g.post))).chain(&s.grade).flat_map(|g| &g.nodes);
    let around = |id: &str| matches!(id, "mid_detail" | "keep_ends" | "tone_seen" | "slice_even") || schemas::node().def(id).is_some_and(|d| matches!(d.group, "detail" | "nr"));
    let steps = nodes().filter(|n| n.kind == NodeType::Fx || n.params.iter().any(|x| around(&x.id))).count() as u64;
    let mid = nodes().any(|n| n.params.iter().any(|x| &*x.id == "mid_detail"));
    let fx = || c.fx.iter().chain(set.iter().flat_map(|g| &g.fx)).chain(&s.fx).filter(|e| e.enabled);
    let sharp = fx().any(|e| e.kind == "unsharp_mask");
    let whole = s.grade.is_some() || !s.sizing.is_empty() || !s.fx.is_empty();
    let deep = 16 * fx().next().is_some() as u64 + 12 * sharp as u64 + 36 * (steps > 0) as u64 + 12 * steps + 44 * mid as u64;
    let developed = if m.is_raw_photo() { 1500 << 20 } else { 200 << 20 };
    let (own, frame) = (developed + (l.size.0 * l.size.1) as u64 * 20, w as u64 * h as u64);
    // (those that are drawn whole, and small ones, do not wait for one another)
    if whole { (own + frame * (deep + 32), 0) } else if frame <= pn_render::LARGE { (own + frame * deep, 0) } else { (own, frame * deep) }
}
/// The same, all of it.
pub fn bytes(p: &Project, s: &Sequence, c: &Clip, m: &MediaItem) -> u64 {
    let (own, drawn) = parts_of(p, s, c, m);
    own + drawn
}
/// What is found out about each photo of many, in their order: several at a time, and nothing is changed by then.
pub(super) fn all_of<T: Send>(c: &Ctx, n: usize, what: &str, find: &(dyn Fn(usize) -> Result<T> + Sync)) -> Result<Vec<T>> {
    let mut v = vec![];
    // (more of them wait for one another: photos are developed four at a time)
    pn_engine::photos::in_turn(n, 4, find, c.cancelled, |i, found| {
        (c.progress)(i as f64 / n as f64, what);
        let r = found();
        ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
        v.push(r?);
        Ok(())
    })?;
    Ok(v)
}
/// Photos that are written at a time at the most (each develops, is drawn and encoded at once with the others).
pub const AT_ONCE: usize = 4;
/// `photo op=export`: a job of the render queue, waited for (`queued`).
fn export(app: &App, ctx: &Ctx, a: &Args) -> Result<Out> {
    if a.get("presets").is_some() {
        return out::several(app, ctx, a);
    }
    queued::export(app, ctx, a)
}
/// How a photo would be written, as a picture: with its border, its watermark and its sharpness.
fn look(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let list = photos(&p, a)?;
    let (s, c) = list.first().context("there is no photo in it")?;
    let mut v = a.map().clone();
    let preset = match a.str("preset") {
        Some(n) => Some(out::presets().into_iter().find(|p| p.id == n || p.name == n).with_context(|| format!("there is no preset '{n}'"))?),
        None => None,
    };
    preset.iter().flat_map(|p| p.values.iter()).for_each(|(k, x)| drop(v.entry(k.clone()).or_insert(x.clone())));
    let long = v.get("within").and_then(|w| w["long"].as_f64()).unwrap_or(1280.0).clamp(64.0, 2048.0);
    v.insert("within".into(), json!({"long": long}));
    let i = looked(app, &p, s, c, &Args::new(Value::Object(v))?)?;
    Ok(Out { json: json!({"clip": cid(c.id), "media": mid(c.media), "size": [i.w, i.h]}), images: vec![super::view::pack(&i, a, c.name.clone())?] })
}
/// The picture that `export` would write of a photo with these arguments, in sRGB: drawn small, so that it is there at once.
fn looked(app: &App, p: &ProjectRef, s: &SequenceRef, c: &Clip, a: &Args) -> Result<pn_media::Image> {
    out::check(a)?;
    let m = p.media.get(&c.media).context("media")?;
    let [x0, y0, x1, y1] = Lies::of(s, c, m).window();
    let (fw, fh) = (x1 - x0, y1 - y0);
    let around = border::of(a)?;
    let size = around.as_ref().map_or((fw, fh), |b| b.size(m, fw, fh));
    let size = sized(a, size.0, size.1)?;
    let lay = around.as_ref().map(|b| b.lay(m, fw, fh, size));
    let (w, h) = lay.as_ref().map_or(size, |l| l.photo);
    // (somewhat larger than it is going to be)
    let (plan, part) = drawing_at(p, s, c, m, Some("srgb"), (1.5 * w.max(h) as f64 / fw.max(fh) as f64).min(1.0))?;
    let mut small = Smaller::new([part[2], part[3]], [w, h], "srgb");
    let lacks = app.engine.picture_rows(&plan, pn_gpu::fmt::RGBA32F, part, &mut |from, px| small.put(from, px))?.1;
    Unread::none(&m.name, lacks.first().map(|l| l.text.as_str()))?;
    let mut i = small.done();
    out::finish(app, p, &mut i, s, c, a)?;
    if let Some((b, l)) = around.as_ref().zip(lay) {
        i = border::Around::of(app, p, b, l, "srgb", s.rate, Some(&i))?.whole(&i)
    }
    Ok(i)
}
/// The same for the window: a photo by its clip, with the values of an export, no side longer than `long`.
pub fn look_of(app: &App, clip: Id, mut values: serde_json::Map<String, Value>, long: u32) -> Result<pn_media::Image> {
    let p = app.project();
    let (s, c) = albums(&p).find_map(|s| Some((s, s.clip(clip)?))).with_context(|| format!("clip:{clip} is in no album"))?;
    values.insert("within".into(), json!({"long": long}));
    looked(app, &p, s, c, &Args::new(Value::Object(values))?)
}
/// The file of a photo is there and cannot be read: of this photo, and no reason not to write another one.
#[derive(Debug)]
struct Unread(String);
impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Unread {}
impl Unread {
    /// An error where its picture lacks something.
    fn none(name: &str, lacks: Option<&str>) -> Result<()> {
        lacks.map_or(Ok(()), |why| Err(Unread(format!("'{name}' cannot be read: {why}")).into()))
    }
}
/// Of the writer of a job of photos (never of a call): the files that it wrote itself before, which it writes again.
pub(in crate::tools) const WRITTEN: &str = "written_by_job";
/// Writes photos into a folder: the work of a job of photos. `ready`: only what would keep it from being written is asked, and which photos and files it writes is said.
pub(in crate::tools) fn write(app: &App, ctx: &Ctx, a: &Args, ready: bool) -> Result<Out> {
    out::check(a)?;
    let p = app.project();
    let (list, off): (Vec<Photo>, Vec<Photo>) = photos(&p, a)?.into_iter().partition(|(s, c)| c.enabled && { let solo = s.video.iter().any(|t| t.solo); s.video.iter().any(|t| !t.muted && (t.solo || !solo) && t.clips.iter().any(|x| x.id == c.id)) });
    // what is switched off there is not seen, and not written
    ensure!(a.get("ids").is_none() || off.is_empty(), "{} '{}' is switched off in its album: nothing is seen of it", cid(off[0].1.id), off[0].1.name);
    ensure!(!list.is_empty(), "{}", if off.is_empty() { "there is no photo in it" } else { "every photo of it is switched off" });
    // a photo whose file is gone is named, and the others are written; each has the number that it would have with all of them there
    let there = |c: &Clip| p.media.get(&c.media).is_some_and(|m| !m.offline && std::path::Path::new(&m.path).is_file());
    let all: Vec<Id> = list.iter().map(|x| x.1.id).collect();
    let (list, missing): (Vec<(usize, Photo)>, Vec<(usize, Photo)>) = list.into_iter().enumerate().partition(|x| there(&x.1.1));
    let missing: Vec<Value> = missing.iter().map(|(_, (_, c))| json!({"clip": cid(c.id), "name": p.media.get(&c.media).map_or(c.name.as_str(), |m| m.name.as_str())})).collect();
    if list.is_empty() {
        let m = all.iter().find_map(|i| albums(&p).find_map(|s| s.clip(*i))).and_then(|c| p.media.get(&c.media)).context("media")?;
        ensure!(!m.offline, "'{}' is offline; relink it with media_relink", m.name);
        bail!("'{}' is not where it was ({}); relink it with media_relink", m.name, m.path)
    }
    let (numbers, list): (Vec<usize>, Vec<Photo>) = list.into_iter().unzip();
    let folder = abs_path(a.need("folder")?);
    ensure!(!folder.is_file(), "folder: {} is a file; a folder is needed", folder.display());
    let format = a.str("format").unwrap_or("jpeg");
    let ext = ending(format);
    let f = match format {
        "jpeg" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png16,
        "png8" => ImageFormat::Png8,
        "tiff" => ImageFormat::Tiff16,
        "tiff8" => ImageFormat::Tiff8,
        "heic" => ImageFormat::Heic,
        // (it is made of floats and of nothing else, as OpenEXR)
        "exr" | "avif" => ImageFormat::Exr,
        o => bail!("format '{o}' is none of {}", FORMATS.join(", ")),
    };
    let quality = a.f64("quality").unwrap_or(0.92);
    ensure!((0.0..=1.0).contains(&quality), "quality {quality} is outside of 0..1");
    ensure!(a.get("quality").is_none() || matches!(format, "jpeg" | "heic" | "avif"), "quality is of jpeg, heic and avif: the other formats lose nothing");
    let space = match a.str("space") {
        Some(s) => {
            let d = pn_color::find_space(s).with_context(|| format!("there is no colour space '{s}'"))?;
            ensure!(d.cat == pn_color::Category::Display || pn_color::is_hdr(d.space) || format == "exr", "space: {} is none of a display; exr takes it", d.id);
            ensure!(!pn_color::is_hdr(d.space) || !matches!(format, "jpeg" | "png8" | "tiff8"), "space: {} needs more than eight bits: heic, avif, png or tiff. A jpeg has what lies above white beside its picture", d.id);
            Some(d.id)
        }
        None => None,
    };
    let metadata = a.str("metadata").unwrap_or("all");
    let pattern = a.str("name").unwrap_or("{name}");
    ensure!(!pattern.contains(['/', '\0']), "name: {pattern} is no name of a file");
    let again = a.bool("again") == Some(true);
    let over = again || a.bool("overwrite") == Some(true);
    // what the job of these photos wrote itself, of a time that was cancelled or failed (and where its name is the one that it writes now: made of this
    // photo and not changed since, `names`)
    let own: std::collections::HashSet<PathBuf> = a.strings(WRITTEN).iter().map(PathBuf::from).collect();
    let name = |c: &Clip, n: &str| {
        let Some(m) = p.media.get(&c.media) else { return String::new() };
        let stem = m.name.rsplit_once('.').map_or(m.name.as_str(), |x| x.0);
        let meta = |k: &str| m.info.meta.get(k).cloned().unwrap_or_default();
        let s = pattern.replace("{name}", stem).replace("{n}", n).replace("{rating}", &m.rating.to_string()).replace("{camera}", &meta("camera.model")).replace("{date}", meta("date").split(['T', ' ']).next().unwrap_or("").replace(':', "-").as_str());
        s.replace(['/', ':', '\0'], "-")
    };
    let (mut names, mut free) = (vec![], names::Names::new(&p, &folder, ext, &name, over, again));
    for (n, (of, c)) in list.iter().enumerate() {
        let m = p.media.get(&c.media).with_context(|| format!("media:{}", c.media))?;
        fits(&Lies::of(of, c, m), &m.name)?;
        ensure!(!name(c, "").contains('{'), "name: '{pattern}' has a word that is not known: {{name}}, {{n}}, {{date}}, {{rating}}, {{camera}}");
        names.push(free.name(&(of.clone(), c.clone()), &format!("{:04}", numbers[n] + 1)))
    }
    for f in &names {
        ensure!(over || own.contains(f) || !f.exists(), "{} is there already; overwrite=true replaces it", f.display());
        // a photo is never written over the one that it is made of
        ensure!(!p.media.values().any(|m| std::path::Path::new(&m.path) == f), "{} is media of this project and is not written over", f.display());
    }
    // (what is written again replaces what it was)
    let mut put = a.raw().clone();
    put["overwrite"] = json!(over);
    let put = &Args::new(put)?;
    let mut again_own = a.raw().clone();
    again_own["overwrite"] = json!(true);
    let again_own = &Args::new(again_own)?;
    let put_of = |f: &PathBuf| if !over && own.contains(f) && f.exists() { again_own } else { put };
    for f in &names {
        crate::files::may_put(app, put_of(f), f)?
    }
    sized(a, 1000, 1000)?;
    if ready {
        out::ready(&p, &list[0].0, &list[0].1, a)?;
        let mut o = json!({"photos": list.len(), "clips": all, "album": list[0].0.id, "folder": folder, "format": format, "files": names});
        if !missing.is_empty() {
            o["missing"] = json!(missing)
        }
        return Ok(o.into());
    }
    // (masks that this Mac has not are found again: without them a photo would be written as if it had none)
    parts::find(app, ctx, &list.iter().map(|x| (x.0.id, x.1.id)).collect::<Vec<_>>());
    pn_base::ground::folder(&folder)?;
    struct Made {
        size: (u32, u32),
        bytes: pn_media::Bytes,
        warnings: Vec<String>,
    }
    let make = |n: usize, takes: &dyn Fn(u64)| -> Result<Made> {
        let (s, c) = &list[n];
        let m = p.media.get(&c.media).context("media")?;
        let space = hdr::written(format, space, hdr::now(c, m));
        let (plan, part) = drawing(&p, s, c, m, hdr::drawn(space))?;
        let of = if hdr::drawn(space) == space { pn_render::space_of(&plan).to_string() } else { space.unwrap_or_default().to_string() };
        let [_, _, fw, fh] = part;
        // (how large the file becomes, and the photo in it)
        let around = border::of(a)?;
        let size = around.as_ref().map_or((fw, fh), |b| b.size(m, fw, fh));
        let size = sized(a, size.0, size.1)?;
        let lay = around.as_ref().map(|b| b.lay(m, fw, fh, size));
        let (w, h) = lay.as_ref().map_or(size, |l| l.photo);
        // (rows of it at a time, where it is not needed whole: a photo of 60 MP is a gigabyte)
        let rows = |take: &mut dyn FnMut(usize, &[[f32; 4]])| -> Result<Vec<String>> {
            let mut on = |from: usize, px: &[[f32; 4]]| if hdr::drawn(space) == space { take(from, px) } else { take(from, &hdr::hlg(px)) };
            let (info, lacks) = app.engine.picture_rows(&plan, pn_gpu::fmt::RGBA32F, part, &mut on)?;
            Unread::none(&m.name, lacks.first().map(|l| l.text.as_str()))?;
            pn_engine::drawn(&info)?;
            Ok(info.warnings.iter().map(|w| w.to_string()).collect())
        };
        let whole = (w, h) == (fw, fh);
        // what lies above white goes along in a map, and whoever cannot show it has the picture without it
        let mut sdr = (matches!(f, ImageFormat::Jpeg | ImageFormat::Heic) && a.bool("hdr") != Some(false) && around.is_none() && hdr::now(c, m) > 0.0 && !hdr::ends(c) && !pn_color::is_hdr(pn_color::space(&of))).then(|| hdr::Half::new([fw, fh], [w, h], &of));
        let light = match &sdr {
            Some(_) => {
                let (plan, part) = drawing(&p, s, c, m, Some(hdr::SPACE))?;
                let mut x = hdr::Half::new([fw, fh], [w, h], hdr::SPACE);
                let lacks = app.engine.picture_rows(&plan, pn_gpu::fmt::RGBA32F, part, &mut |from, px| x.put(from, px))?.1;
                Unread::none(&m.name, lacks.first().map(|l| l.text.as_str()))?;
                Some(x)
            }
            None => None,
        };
        let file = if whole && !around.as_ref().is_some_and(|b| b.of_photo()) { pn_media::Rows::new(size.0, size.1, f)? } else { None };
        let said = if metadata == "none" || matches!(format, "exr" | "avif") {
            None
        } else {
            Some(match metadata {
                "camera" => Said { from: Some(PathBuf::from(&m.path)), place: a.bool("location") == Some(true), at: place::told(m), ..Default::default() },
                _ => Said {
                    from: Some(PathBuf::from(&m.path)),
                    place: a.bool("location") == Some(true),
                    at: place::told(m),
                    title: m.field("title").into(),
                    caption: m.notes.clone(),
                    artist: a.str("artist").unwrap_or(m.field("artist")).into(),
                    copyright: a.str("copyright").unwrap_or(m.field("copyright")).into(),
                    keywords: m.keywords.clone(),
                    rating: Some(m.rating),
                },
            })
        };
        let (bytes, mut warnings) = match file {
            Some(mut file) => {
                let mut last = out::Last::of(app, &p, (w, h), &of, s, c, a)?;
                let edge = around.as_ref().zip(lay).map(|(b, l)| border::Around::of(app, &p, b, l, &of, s.rate, None)).transpose()?;
                let warnings = rows(&mut |from, px| {
                    last.put(from, px, &mut |from, px| match &edge {
                        Some(e) => e.put(from, px, &mut |from, px| file.put(from, px)),
                        None => file.put(from, px),
                    });
                    sdr.iter_mut().for_each(|s| s.put(from, px))
                })?;
                // (from here on there are its pixels and the file that they become, which has no more of them)
                takes(2 * file.len() as u64);
                let gain = sdr.zip(light).and_then(|x| hdr::above(x.0, x.1));
                (file.encode(&of, f, quality as f32, said.as_ref(), gain.as_ref())?, warnings)
            }
            None => {
                let (mut i, warnings) = if whole {
                    let mut px = vec![[0f32; 4]; w as usize * h as usize];
                    let warnings = rows(&mut |from, rows| {
                        px[from * w as usize..][..rows.len()].copy_from_slice(rows);
                        sdr.iter_mut().for_each(|s| s.put(from, rows))
                    })?;
                    (pn_media::Image { w, h, px, color_space: of }, warnings)
                } else {
                    let mut i = Smaller::new([fw, fh], [w, h], &of);
                    let warnings = rows(&mut |from, px| {
                        i.put(from, px);
                        sdr.iter_mut().for_each(|s| s.put(from, px))
                    })?;
                    (i.done(), warnings)
                };
                // (what is left to do is done in memory: the GPU's picture makes room)
                pn_gpu::gpu().background.shrink_pool(0);
                out::finish(app, &p, &mut i, s, c, a)?;
                if let Some((b, l)) = around.as_ref().zip(lay) {
                    i = border::Around::of(app, &p, b, l, &i.color_space.clone(), s.rate, Some(&i))?.whole(&i)
                }
                let gain = sdr.zip(light).and_then(|x| hdr::above(x.0, x.1));
                let bytes = if format == "avif" { pn_media::encode_avif(&i, quality as f32)? } else { pn_media::encode_said(i, f, quality as f32, said.as_ref(), gain.as_ref())? };
                (bytes.into(), warnings)
            }
        };
        if matches!(format, "exr" | "avif") && metadata != "none" {
            warnings.push(format!("{format} holds no metadata of photographs"))
        }
        // (what there is of it is written)
        if pn_media::photo_cut(std::path::Path::new(&*m.path)) == Some(true) {
            warnings.push(format!("a part of the picture in '{}' is not there: the file is not whole", m.name))
        }
        Ok(Made { size, bytes, warnings })
    };
    // several at a time, as many as there is memory for: those that are made at a time, what one of them is drawn in, and the files that wait are counted with no more than a quarter of it
    // together, and one that is counted with more is made alone
    let weights: Vec<(u64, u64)> = list.iter().map(|(of, c)| p.media.get(&c.media).map_or((1, 0), |m| parts_of(&p, of, c, m))).collect();
    let drawn = |k: usize| weights[k.saturating_sub(AT_ONCE - 1)..=k].iter().map(|w| w.1).max().unwrap_or(0);
    let (mut rows, mut unread) = (vec![], vec![]);
    let within = pn_engine::photos::Within { most: pn_base::sys::physical_memory() / 4, making: &|k| weights[k].0.max(1), beside: &drawn, made: &|m: &Made| m.bytes.len() as u64 };
    pn_engine::photos::in_turn_within(list.len(), AT_ONCE, &within, &make, ctx.cancelled, |n, made| {
        let ((_, c), file) = (&list[n], &names[n]);
        ensure!(!(ctx.cancelled)(), "cancelled after {n} of {} photos; those are written", list.len());
        (ctx.progress)(n as f64 / list.len() as f64, &format!("developing {}", c.name));
        let r = made();
        ensure!(!(ctx.cancelled)(), "cancelled after {n} of {} photos; those are written", list.len());
        // (one that cannot be read is named, and the others are written)
        let Made { size: (w, h), bytes, warnings } = match r {
            Err(e) if list.len() > 1 && e.is::<Unread>() => {
                unread.push((e, json!({"clip": cid(c.id), "name": p.media.get(&c.media).map_or(c.name.as_str(), |m| m.name.as_str())})));
                return Ok(())
            }
            r => r?,
        };
        crate::makers::photos_of(&p, [(&*list[n].0, &*list[n].1)], || crate::files::put(app, put_of(file), file, &bytes))?;
        names::note(&p, &list[n], file);
        crate::files::remember(app, file);
        let mut o = json!({"clip": cid(c.id), "media": mid(c.media), "path": file, "size": [w, h], "bytes": bytes.len()});
        if !warnings.is_empty() {
            o["warnings"] = json!(warnings)
        }
        crate::partial::tell(&o);
        rows.push(o);
        Ok(())
    })?;
    if rows.is_empty() && !unread.is_empty() {
        return Err(unread.swap_remove(0).0)
    }
    let mut o = json!({"photos": rows, "folder": folder, "format": format});
    if !unread.is_empty() {
        o["unread"] = json!(unread.iter().map(|(e, x)| { let mut x = x.clone(); x["reason"] = json!(format!("{e:#}")); x }).collect::<Vec<_>>())
    }
    if !missing.is_empty() {
        o["missing"] = json!(missing)
    }
    if !off.is_empty() {
        o["switched_off"] = json!(off.iter().map(|x| json!({"clip": cid(x.1.id), "name": x.1.name})).collect::<Vec<_>>())
    }
    Ok(o.into())
}
