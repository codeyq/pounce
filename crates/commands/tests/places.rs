//! Every place of the program that removes a file, gives one a name that may be taken, or writes one, with the answer to one question: can the path
//! be one that a person chose, and can something lie there that Pounce did not make? A place that is not in the list was not asked about.
//! (Tools of the workshop are left out: e2e, testgen, bench.)
use std::path::{Path, PathBuf};

const CALLS: &[&str] = &[
    "fs::rename(", "rename_new(", "rename_exclusive(", "renamex_np(", "trashItem", "recycleURLs", "remove_file(", "unmake(", "remove_exactly(", "remove_dir(", "remove_dir_all(", "unlinkat(", "hard_link(", "fs::copy(", "sys::copy_file(", "fs::write(", "File::create(", ".truncate(true)",
    "write_atomic(", "write_output(", "write_own(", "Output::create(", "Output::own(", "Output::create_at(", "rename_swap(", "Output::clone_of(", "save_image(", "write_wav(", "save_project(", "serialize::prepare(", "create_writer(",
];
/// (file, call, how often, answer)
const PLACES: &[(&str, &str, usize, &str)] = &[
    ("audio/src/au/mod.rs", "write_atomic(", 1, "own: the list of plug-ins that were looked at"),
    ("audio/src/field_mix.rs", "Output::create(", 1, "chosen (audio_process op=field_mix): files::may_put; what has the name: as the caller was told (Taken), replaced only with overwrite=true"),
    ("audio/src/vst3/mod.rs", "write_atomic(", 1, "own: the list of VST3 bundles that were scanned and plug-ins that were looked at, with what is blocked"),
    ("audio/src/offline.rs", "unmake(", 1, "own: the first of two files that this call made, when the second one cannot be finished, as long as it is that"),
    ("audio/src/offline.rs", "Output::create(", 1, "chosen; what has the name at the end: as the caller was told (Taken): a bounce gets the next number, the mix of a turnover replaces the very file that was there when it was begun, and only with overwrite=true"),
    ("base/src/diag.rs", "fs::rename(", 1, "own: the log of faults when it is long"),
    ("base/src/diag.rs", "fs::write(", 1, "own: a report of a fault, named by its moment"),
    ("base/src/diag.rs", "remove_file(", 1, "own: the oldest of the reports of faults, in their folder"),
    ("base/src/lib.rs", "fs::rename(", 1, "own: the log when it is long"),
    ("base/src/lib.rs", "remove_dir_all(", 1, "own: the home of a test, made by it"),
    ("base/src/lib.rs", "write_own(", 1, "write_atomic itself: who calls it"),
    ("base/src/output.rs", "Output::create(", 2, "parts with a name that only Pounce makes, created new, where a file may be made (ground.rs)"),
    ("base/src/output.rs", "Output::own(", 2, "the same in Pounce's own folder: the only way into its settings and its library; and several at once with one flush of the drive (write_own_together: each is sent to the drive before it takes its name, over what had it, as write_own)"),
    ("base/src/output.rs", "fs::copy(", 1, "a part with a name that only Pounce makes, free a moment ago: a clone of the file that it stands for"),
    ("base/src/output.rs", "fs::rename(", 2, "chosen: over what has the name with Taken::Replace, never over one that is read-only or locked; where a volume cannot let two names change places (a server, FAT): over the very file that was agreed about, looked at a moment before"),
    ("base/src/output.rs", "remove_file(", 6, "own parts: of this process, when the file that it has open lies there (the empty one whose name a clone takes; one that came to lie where nothing is made); of one that ended, by its whole name, this Mac and this start of it, not when it is whole and could have no name (read-only, and written down in the library); the very file that was agreed to be replaced, when the two have changed places; remove_exactly itself: who calls it"),
    ("base/src/output.rs", "rename_swap(", 2, "chosen: it changes places with the very file that was agreed about; any other one gets its name back, or one beside it"),
    ("base/src/output.rs", "rename_new(", 4, "chosen: never over anything"),
    ("base/src/output.rs", "remove_exactly(", 1, "unmake itself: who calls it"),
    ("base/src/sys.rs", "fs::rename(", 2, "over the empty file, or the empty folder, that took the name a moment ago (file systems without an exclusive rename)"),
    ("base/src/sys.rs", "remove_dir(", 1, "that empty folder, when it is still empty"),
    ("base/src/sys.rs", "remove_file(", 1, "that empty file, when it is still that one and empty"),
    ("base/src/sys.rs", "rename_exclusive(", 1, "never over anything"),
    ("base/src/sys.rs", "renamex_np(", 1, "never over anything; or two names change places: only on volumes that say that they can (FAT says that it did, and one of the two is gone)"),
    ("base/src/sys.rs", "unlinkat(", 1, "the cache: a name of Pounce's, a plain file, in a folder that is held open and known to be Pounce's (cache.rs)"),
    ("commands/src/assistants.rs", "Output::create(", 1, "settings of other programs: after the person has seen what is written, never by an agent; over the very file that was read (Taken::OnlyOrFail), a copy of it beside it under a free name"),
    ("commands/src/audit.rs", "fs::rename(", 1, "own: the log of agents' calls when it is long, in the library"),
    ("commands/src/audit.rs", "remove_file(", 1, "own: the log of agents' calls of a project that was locked with a key and whose log cannot be sealed, in the library"),
    ("commands/src/audit.rs", "write_atomic(", 1, "own: the log of agents' calls of a project that was locked with a key, sealed, in the library"),
    ("commands/src/calibration.rs", "rename_new(", 2, "own: a calibration that the person removed, into the folder Removed beside it, never over anything"),
    ("commands/src/calibration.rs", "write_own(", 2, "own: a calibration of a display with its readings, in the library, over the same one; what was read with a LUT that is another one now, in the folder Removed beside it, never over anything"),
    ("commands/src/chat/kept.rs", "write_atomic(", 1, "own: what is kept of the assistant on this Mac (what the person agreed to, its conversations by name), in its folder of the library"),
    ("commands/src/chat/mod.rs", "remove_file(", 3, "own: the settings of the assistant's server, a file that this process made for this start, by the name it gave it"),
    ("commands/src/chat/program.rs", "remove_file(", 1, "own: the same file of a Pounce that is gone, by its process number, in the assistant's folder of the library"),
    ("commands/src/chat/program.rs", "write_atomic(", 1, "own: the file that begins Claude Code's sign-in in Terminal, in the assistant's folder of the library"),
    ("commands/src/control/map.rs", "write_atomic(", 1, "own: which control does what, in the library; a file that cannot be read is not written over"),
    ("commands/src/tools/calibrate.rs", "write_own(", 2, "own: the LUT of a calibration, in the folder of LUTs for displays in the library, over the one that was made before of the same calibration; where another file has its name, the next number (Taken::Number)"),
    ("engine/src/tether/mod.rs", "write_output(", 2, "chosen (capture op=tether, by the person alone): what a camera on a cable took, at once or when it can be written; what has the name: the next number (Taken::Number), never over anything"),
    ("engine/src/tether/mod.rs", "write_own(", 1, "own: a picture of a camera that cannot be written into its folder, in the library until it can be, never over anything"),
    ("engine/src/tether/mod.rs", "remove_file(", 2, "own: that picture in the library, by the path under which it was put there, once it is whole in its folder; and the note for which folder it was"),
    ("engine/src/tether/mod.rs", "Output::clone_of(", 1, "chosen (capture op=tether, by the person alone): a picture that was kept in the library comes into its folder; what has the name: the next number (Taken::Number), never over anything"),
    ("engine/src/tether/mod.rs", "remove_dir(", 1, "own: the folder of such pictures in the library, when it is empty"),
    ("engine/src/tether/mod.rs", "write_atomic(", 1, "own: for which folder they are, beside them in the library"),
    ("engine/src/carry/here.rs", "write_atomic(", 1, "own: which files the person lets go along with films, and which somebody chose for one, in the library"),
    ("commands/src/files.rs", "Output::create(", 1, "chosen: admitted before (may_put: rights, guard), whole or not at all, replaced only with overwrite=true (put, and put_by for a file that is made piece by piece)"),
    ("commands/src/files.rs", "Output::clone_of(", 1, "chosen: what a command made aside, put where it belongs (the pieces of a turnover beside the AAF); asked as by put (may_put: rights, guard), whole or not at all, replaced only with overwrite=true"),
    ("commands/src/cloud.rs", "write_atomic(", 1, "own: which copies of a film were brought in, in the folder of what belongs to a project and not into its file"),
    ("commands/src/providers.rs", "File::create(", 1, "own: a file without anything in it, held while a list of the library is written"),
    ("commands/src/providers.rs", "fs::copy(", 1, "own: files that the person puts into the library, into a new folder of it under a name that nobody can guess"),
    ("commands/src/providers.rs", "fs::rename(", 2, "own: that folder takes its name in the library, by its id and mark; one of that name that is damaged goes aside there"),
    ("commands/src/providers.rs", "fs::write(", 2, "own: what a program is told and given, and the copy of it that runs, in the folder of one run, under a name that nobody can guess"),
    ("commands/src/providers.rs", "remove_dir_all(", 1, "own: the folder of one run of a program, which this call made, when it is over"),
    ("commands/src/providers.rs", "write_atomic(", 1, "own: a list of the library; one that cannot be read is not written over"),
    ("commands/src/hooks.rs", "Output::create(", 1, "free: the script of a hook as it was reviewed, beside itself under a name that nobody knows, for as long as it runs; it never takes a name"),
    ("commands/src/hooks.rs", "Output::own(", 1, "own: the same copy in Pounce's own folder, where nothing can be written beside the script"),
    ("commands/src/hooks.rs", "write_atomic(", 1, "own: the hooks of this Mac, in the library; a file that cannot be read is not written over"),
    ("commands/src/makers.rs", "write_atomic(", 1, "own: who wrote the workflows and scripts of this Mac, in the library"),
    ("commands/src/recent.rs", "remove_file(", 1, "own: pictures of projects that fell out of the list of recent ones, by the names in it"),
    ("commands/src/recent.rs", "write_atomic(", 2, "own: the list of recent projects and their pictures, in the library"),
    ("commands/src/review_service.rs", "write_atomic(", 1, "the comments of a review in the folder that was named for it: comments.json, which holds what both sides wrote"),
    ("commands/src/steps.rs", "remove_file(", 1, "own: undo steps in the library that were put aside and are in the history again"),
    ("commands/src/steps/kept.rs", "remove_file(", 2, "own: undo steps in the library: those that were put aside but for the newest, and all of a project that was locked with a key"),
    ("commands/src/steps/kept.rs", "rename_new(", 1, "own: undo steps in the library that cannot be read are put aside under a free name, never over anything"),
    ("commands/src/scripts/mod.rs", "remove_file(", 1, "library: a script by its name, which was read before; the answer has it whole, to put it back"),
    ("commands/src/scripts/mod.rs", "write_atomic(", 1, "own: which scripts were reviewed on this Mac"),
    ("commands/src/scripts/mod.rs", "write_own(", 1, "library: a script, over one of that name only with overwrite=true"),
    ("commands/src/steps.rs", "write_atomic(", 1, "own: undo steps in the library"),
    ("commands/src/tools/generate.rs", "Output::clone_of(", 1, "beside the project, in a folder of its own, under a name that is free; what has the name meanwhile stays (Taken::Number)"),
    ("commands/src/tools/color.rs", "unmake(", 1, "own: the picture of a still that was not kept, made by this call, as long as it is that"),
    ("commands/src/tools/amf.rs", "write_output(", 1, "library: a look of an ACES Metadata File as a LUT, where none of its name and content is; never over anything (Taken::Number)"),
    ("commands/src/tools/color.rs", "rename_new(", 4, "library folders, which may hold a person's files: aside and back, never over anything"),
    ("commands/src/tools/color.rs", "save_image(", 2, "library: names that nothing has"),
    ("commands/src/tools/color.rs", "write_output(", 1, "library: a LUT, numbered when the name is taken"),
    ("commands/src/tools/color.rs", "write_own(", 2, "library: a saved grade, or a look that came from a preset, never over anything: it asks for the next name, which is in it"),
    ("commands/src/tools/comp.rs", "write_own(", 1, "library, which may hold a person's files: over a macro of that name only with overwrite=true, else never over anything"),
    ("commands/src/tools/comp_more.rs", "write_own(", 1, "library, which may hold a person's files: over a node of that name only with overwrite=true, else never over anything"),
    ("commands/src/tools/library.rs", "write_output(", 2, "library: numbered when the name is taken"),
    ("commands/src/tools/macros.rs", "remove_exactly(", 1, "library: the file of a macro that was written under another name just now, as it was read"),
    ("commands/src/tools/macros.rs", "rename_new(", 1, "library, which may hold a person's files: aside, never over anything"),
    ("commands/src/tools/macros.rs", "write_own(", 1, "library: a new name never over anything, a known one over itself"),
    ("commands/src/tools/daw.rs", "Output::create(", 1, "chosen: admitted before (files::allowed for every file of the turnover), replaced only with overwrite=true"),
    ("commands/src/tools/daw.rs", "remove_dir_all(", 1, "own: the folder of a round of this call beside the AAF (.pounce-turnover-…, with this Mac and process in its name), which nothing had before, with the pieces that went into the AAF or were moved out of it"),
    ("commands/src/tools/interchange.rs", "Output::create(", 1, "chosen: a name that nothing has (Taken::Fail); files::allowed, files::admit for the folder"),
    ("commands/src/tools/manage.rs", "remove_dir(", 1, "chosen: folders that this call made for copies that it did not finish, only when they are empty"),
    ("commands/src/tools/manage.rs", "remove_exactly(", 1, "chosen: copies that this call made under names that nothing had, and that are not linked, as long as they are those very files and their originals lie there as before the copy"),
    ("commands/src/tools/manage.rs", "remove_file(", 1, "chosen: originals of the person whose whole copies were read back, by device, inode, length and time as before the copy; rights::needed (move), files::fixed"),
    ("commands/src/tools/manager.rs", "remove_exactly(", 1, "chosen: a project whose copy was read back, as it was read before; rights::needed (move), going. One that was damaged is kept in the trash"),
    ("commands/src/tools/manager.rs", "unmake(", 1, "chosen: the copy this call made that is not the same"),
    ("commands/src/tools/manager.rs", "rename_new(", 4, "chosen: projects of the person and the states beside them, never over anything; rights::needed (move), going"),
    ("commands/src/tools/manager.rs", "write_atomic(", 2, "own: the list of libraries, the cache of what is known"),
    ("commands/src/tools/manager.rs", "write_output(", 5, "chosen: never over anything (Taken::Fail); files::admit; the name inside of the project that was renamed just now, over the very file that was read (Taken::OnlyOrFail), never of a damaged one; rights::needed (move)"),
    ("commands/src/tools/node_presets.rs", "write_atomic(", 1, "own: presets of parts of nodes, in the library; a list that cannot be read is not written over"),
    ("commands/src/tools/packages.rs", "write_atomic(", 1, "own: where the media of a hand-off are at home, in the library"),
    ("commands/src/tools/photo/merge.rs", "remove_file(", 1, "own: a photo that this call has just written, when it cannot come into its album; what lay there before is never taken away"),
    ("commands/src/tools/photo/moved/catalogue.rs", "remove_file(", 2, "own: the copy of a catalogue that is in use, by its names, in a temporary folder that this call has made"),
    ("commands/src/tools/photo/moved/catalogue.rs", "remove_dir(", 1, "own: that folder, when nothing is in it"),
    ("commands/src/tools/photo/moved/catalogue.rs", "fs::copy(", 1, "own: the catalogue into that folder; the catalogue itself is only read"),
    ("commands/src/tools/photo/out.rs", "rename_new(", 1, "own: a preset of photo exports, to the folder of those that were removed, never over anything"),
    ("commands/src/tools/photo/out.rs", "write_own(", 1, "own: a preset of photo exports, in the library; over one of that name only with overwrite=true, else never over anything"),
    ("commands/src/tools/photo/past.rs", "write_atomic(", 1, "own: the history of the photos of a project, in the library"),
    ("commands/src/tools/photo/proof.rs", "write_atomic(", 1, "own: a table that shows paper, in the library, named after what it is made of"),
    ("commands/src/tools/plug.rs", "write_own(", 2, "chosen: two files in a folder that this call makes, never over anything; files::admit"),
    ("commands/src/tools/prefs.rs", "remove_file(", 1, "library, which may hold a person's files: the preset of settings that is named; its values are in the answer"),
    ("commands/src/tools/produce.rs", "unmake(", 1, "own: the sound that a bounce has just made, by the name that it got and as it was made, when nothing came of it"),
    ("commands/src/tools/project.rs", "save_project(", 1, "chosen: admitted before; what is replaced goes into the backups"),
    ("commands/src/tools/review.rs", "unmake(", 1, "the movie that this call rendered for the page, by the name that it got and as it was made, when the page holds it or could not be written"),
    ("commands/src/tools/review.rs", "write_atomic(", 1, "own: how the comments of a timeline were when both sides were last the same, in the library"),
    ("commands/src/tools/settings_files.rs", "write_own(", 1, "library, which may hold a person's files: over a preset of settings of that name only with overwrite=true, else never over anything"),
    ("commands/src/tools/sizing.rs", "write_atomic(", 1, "own: the presets of sizing, in the library"),
    ("commands/src/tools/spelling.rs", "write_atomic(", 1, "own: the fonts that this person likes, in the library"),
    ("commands/src/tools/snapshots.rs", "remove_file(", 1, "own: timeline backups beyond 40, in the folder of kept states"),
    ("commands/src/tools/snapshots.rs", "write_atomic(", 1, "own: a timeline backup, named by its second"),
    ("commands/src/tools/score.rs", "write_wav(", 2, "beside the project, in a folder of its own, under a name that is free: music that was made; of a rehearsal, among what goes by itself"),
    ("commands/src/tools/sounds.rs", "Output::clone_of(", 1, "beside the project, in a folder of its own: a sound that comes with Pounce; what has the name already stays (Taken::Number)"),
    ("commands/src/tools/story/cover.rs", "Output::create(", 1, "beside the project, in a folder of its own, under a name that is free; what has the name meanwhile stays (Taken::Number)"),
    ("commands/src/tools/story/eval.rs", "write_atomic(", 1, "own: recordings that tasks of the evaluation are made of, in the cache"),
    ("commands/src/tools/story/preview.rs", "remove_file(", 2, "own: a preview that was made just now and is too large, and the sound of one when it has been read, in the cache"),
    ("commands/src/tools/story/recipe.rs", "rename_new(", 1, "library, which may hold a person's files: aside, never over anything"),
    ("commands/src/tools/story/recipe.rs", "write_own(", 1, "library, which may hold a person's files: over a recipe of that id only with overwrite=true, else never over anything"),
    ("commands/src/tools/story/reviews.rs", "write_atomic(", 2, "own: what was reviewed on this Mac, in the library"),
    ("commands/src/foreign_facts.rs", "write_atomic(", 1, "own: what a project from elsewhere said when it was opened, in the library"),
    ("commands/src/tools/together_files.rs", "serialize::prepare(", 1, "named by the call: nothing is there, or overwrite=true; never another project, media or what belongs to one"),
    ("engine/src/capture.rs", "create_writer(", 1, "chosen: the folder of the recordings beside the project; what came to the name meanwhile stays, and this one gets the next number"),
    ("engine/src/capture.rs", "unmake(", 2, "chosen: files that this recording made, by the names that they got and as they were made, and that are not kept (cancelled, failed, without a sound)"),
    ("engine/src/live_in.rs", "write_output(", 1, "chosen: the folder Live beside the project, a name that nothing had a moment ago; never over anything (Taken::Fail)"),
    ("engine/src/drawn.rs", "fs::rename(", 1, "own: the same, beside its name until it is whole"),
    ("engine/src/drawn.rs", "fs::write(", 1, "own: a picture of what is drawn on a marker, for a render, in the folder of the system for what may go"),
    ("engine/src/chosen.rs", "write_atomic(", 1, "own: which folders were chosen on this Mac, in the library"),
    ("engine/src/code.rs", "write_atomic(", 2, "own: the key of this Mac and the marks of programs that were written or reviewed here, in the library"),
    ("commands/src/tools/templates.rs", "rename_new(", 1, "library, which may hold a person's files: aside, never over anything"),
    ("commands/src/tools/templates.rs", "write_atomic(", 1, "own: the list of project presets"),
    ("commands/src/tools/templates.rs", "write_own(", 2, "library: never over anything (Taken::Fail)"),
    ("commands/src/tools/title_templates.rs", "rename_new(", 2, "library, which may hold a person's files: aside and back, never over anything"),
    ("commands/src/tools/title_templates.rs", "write_own(", 1, "library, which may hold a person's files: over a template of that name only with overwrite=true or when it comes in as a newer version of it, else never over anything; what it replaces stays as an older version"),
    ("commands/src/tools/usage.rs", "write_atomic(", 2, "own: the words of one's own, shared bins, in the library"),
    ("commands/src/tools/vfx.rs", "remove_file(", 1, "own: frames behind the end of a plate that is written again (overwrite), by their whole names, which Pounce wrote and nobody changed since (files::made)"),
    ("commands/src/tools/vision/mask.rs", "remove_file(", 1, "the cache: masks that were named, by whole names of Pounce's"),
    ("commands/src/tools/vision/wipe.rs", "unmake(", 1, "the picture of a wipe that was just written, by the name that it got and as it was made, when the step that uses it is not made"),
    ("commands/src/tools/vision/wipe.rs", "write_output(", 1, "beside the project, in Wipes: never over anything (Taken::Number)"),
    ("commands/src/updates.rs", "fs::copy(", 1, "own: the library as it was before another version, into a folder that was made for it"),
    ("commands/src/updates.rs", "rename_new(", 1, "own: that folder gets its name, never over anything"),
    ("commands/src/updates.rs", "write_atomic(", 3, "own: what is known of new versions, and which version wrote last (also where what the one before left could not be kept), in the library"),
    ("commands/src/versions.rs", "fs::rename(", 1, "own: the folder of kept states of a project that moved, to a name that nothing has"),
    ("commands/src/versions.rs", "remove_file(", 2, "own: restore points by their number, beyond the newest and those of days and weeks; the steps of a project that is locked"),
    ("commands/src/versions.rs", "rename_new(", 1, "never over anything"),
    ("commands/src/versions.rs", "write_atomic(", 3, "own: what is kept about a project, in the library"),
    ("engine/src/cache/owners.rs", "fs::write(", 1, "kept pictures, also in a chosen place: the name of a project beside its list, by its uuid"),
    ("engine/src/cache/owners.rs", "remove_file(", 4, "kept pictures, also in a chosen place: lists by the uuid of a project that have their name beside them"),
    ("engine/src/cache/settings.rs", "write_atomic(", 1, "own: the settings of kept pictures"),
    ("engine/src/cache/store.rs", "Output::create(", 1, "kept pictures, also in a chosen place: a name of 32 digits in a folder of its first two"),
    ("engine/src/cache/store.rs", "fs::rename(", 1, "kept pictures, also in a chosen place: over a picture of that key"),
    ("engine/src/cache/store.rs", "remove_file(", 2, "kept pictures, also in a chosen place: by whole names (32 digits .pnpic where they belong); parts of them that are old"),
    ("engine/src/carry/bwf.rs", "Output::create(", 1, "chosen: never over anything (Taken::Fail), files::admit; of a turnover what has the name: as the caller was told (Taken), files::allowed"),
    ("engine/src/carry/folder.rs", "Output::create(", 1, "a folder that is not finished, with a name that only Pounce makes"),
    ("engine/src/carry/folder.rs", "remove_exactly(", 1, "chosen: the copy that this call made a moment ago (Taken::Fail) and that was not proven, as long as it is that very file"),
    ("engine/src/carry/folder.rs", "remove_file(", 1, "a folder that is not finished: what was measured of a recording and could not be copied whole"),
    ("engine/src/carry/folder.rs", "write_atomic(", 1, "its own list: the sums of an archive whose project was saved there"),
    ("engine/src/carry/folder.rs", "write_output(", 3, "a folder that is not finished, with a name that only Pounce makes; never over anything"),
    ("engine/src/carry/package.rs", "Output::create(", 2, "a package: as the caller was told (Taken), files::admit; the cache: a name of Pounce's that nothing has"),
    ("engine/src/carry/package.rs", "fs::rename(", 1, "chosen: what is finished to a name that nothing has (servers without an exclusive rename)"),
    ("engine/src/carry/package.rs", "remove_dir(", 2, "chosen: an empty folder that the person made for the archive, only when it is empty; folders that were made for one that failed, only when they are empty"),
    ("engine/src/carry/package.rs", "remove_dir_all(", 2, "what is not finished: of this process; of one of this Mac and this start of it that ended, by the whole name"),
    ("engine/src/carry/package.rs", "remove_file(", 1, "chosen: the .DS_Store of that empty folder"),
    ("engine/src/carry/package.rs", "rename_exclusive(", 1, "chosen: never over anything"),
    ("engine/src/carry/trim.rs", "Output::create(", 1, "chosen: never over anything (Taken::Fail); files::admit"),
    ("engine/src/carry/trim/avi.rs", "Output::create(", 1, "chosen: never over anything (Taken::Fail); files::admit"),
    ("engine/src/carry/trim/mkv.rs", "Output::create(", 1, "chosen: never over anything (Taken::Fail); files::admit"),
    ("engine/src/carry/zip.rs", "Output::create(", 2, "a package: never over anything, or with a word over the very file that was there when it was begun (Taken::Only), files::admit, rights::needed; what is taken out of one into a folder that is not finished"),
    ("engine/src/export.rs", "create_writer(", 1, "chosen: over the very file that was there when the job was started, and only when that was agreed"),
    ("engine/src/export.rs", "remove_file(", 1, "beside a render that replaced one: its report of damage, by its first line"),
    ("engine/src/export.rs", "write_atomic(", 1, "own: results of the queue, in the library"),
    ("engine/src/export.rs", "write_output(", 3, "chosen: pictures over the very files that were agreed about; a report over a report of Pounce's only, else numbered"),
    ("engine/src/export.rs", "unmake(", 1, "a copy of media that this job just made and that is of neither recording (it is asked before, so that the copy before it stays)"),
    ("engine/src/farm.rs", "write_atomic(", 2, "jobs for other Macs, in a folder of Pounce's in the one that was named (Pounce renders): names that only Pounce makes, no link on the way there"),
    ("engine/src/farm.rs", "fs::copy(", 1, "the templates of a job's graphics, into the folder of that job, which was made for it a moment ago under a unique name (Pounce renders)"),
    ("engine/src/farm.rs", "remove_file(", 3, "why a job failed, and that it was called back, by the names that Pounce gives them in the folder of that job: when somebody sends it again; own: the film that was made on this Mac in a folder of its own (a unique name in the temporary folder) and did not go to its place, by the name that it was given there; own: the copy of a film from another volume, beside its job under a unique name, when it did not go to its place"),
    ("engine/src/farm.rs", "remove_dir(", 2, "own: the folder that a film was made in on this Mac (a unique name in the temporary folder), when it is empty; own: the folder beside a job that a copy of a film from another volume went into, when it is empty"),
    ("engine/src/farm.rs", "remove_dir_all(", 1, "own: the clones of what a job reads, in the folder that its film is made in on this Mac (a unique name in the temporary folder), when the film has gone to its place or failed"),
    ("engine/src/farm.rs", "rename_new(", 1, "a film that was rendered for another Mac, into the folder that its person has named: never over anything"),
    ("engine/src/export/store.rs", "create_writer(", 1, "chosen: the film inside of the folder of a package for a store, which the render takes only empty or makes new; never over anything"),
    ("engine/src/export/store.rs", "unmake(", 2, "own: what this render made in the folder of its package, by the names that it gave and as it was made, when it is not finished"),
    ("engine/src/export/store.rs", "write_output(", 2, "chosen: subtitles and the document inside of the same folder, named after the film's number, never over anything"),
    ("engine/src/export/store.rs", "remove_dir(", 1, "own: the folder of that package where this render made it and nothing else is in it, when it is not finished"),
    ("engine/src/export/through.rs", "remove_dir_all(", 1, "own: the folder of the parts of this job, made by it with a name that only Pounce makes"),
    ("engine/src/ingest.rs", "remove_dir(", 1, "folders that a cancelled copy made, when they are empty"),
    ("engine/src/ingest.rs", "remove_file(", 4, "own parts: of this process; of one of this Mac and this start of it that ended, by the whole name"),
    ("engine/src/ingest.rs", "rename_new(", 1, "chosen: never over anything"),
    ("engine/src/ingest_presets.rs", "rename_new(", 3, "own: a preset of an ingest, to the folder of those that were removed and back, never over anything"),
    ("engine/src/ingest_presets.rs", "write_own(", 1, "own: a preset of an ingest, in the library; over one of that name only with overwrite=true, else never over anything"),
    ("engine/src/ingest.rs", "write_atomic(", 1, "a part with a name that only Pounce makes"),
    ("engine/src/job_log.rs", "write_atomic(", 1, "own: the logs of the jobs of a project, in the library beside their results"),
    ("engine/src/library.rs", "write_atomic(", 1, "own: presets"),
    ("engine/src/plug.rs", "remove_dir_all(", 1, "own: the folder that an installation has just made in the library under a name that nobody can guess, when nothing came of it"),
    ("engine/src/plug.rs", "rename_new(", 2, "library, which may hold a person's files: a plug-in aside, never over anything; a new one in its place"),
    ("engine/src/plug.rs", "write_atomic(", 10, "own: reviews, keys, what was compiled, and the files of a plug-in in a folder that this call made; chosen: a sealed copy in a folder that was not there; files::admit"),
    ("engine/src/proxies.rs", "remove_file(", 1, "the cache: optimised media, by whole names of Pounce's"),
    ("engine/src/render_presets.rs", "rename_new(", 3, "library, which may hold a person's files: aside and back, never over anything"),
    ("engine/src/render_presets.rs", "write_own(", 1, "library: presets, by a name that the command checked; over one of that name only with a word, else never over anything"),
    ("engine/src/sounds.rs", "rename_new(", 1, "own: a list that cannot be read, aside, never over anything"),
    ("engine/src/sounds.rs", "write_atomic(", 1, "own: the list of sounds"),
    ("engine/src/sounds.rs", "write_wav(", 2, "own: the sounds that come with Pounce, in the library, each once; for a rehearsal one in the temporary folder"),
    ("engine/src/spaces.rs", "rename_new(", 1, "library: a colour space that is taken away is kept aside, never over anything"),
    ("engine/src/spaces.rs", "write_own(", 1, "library: colour spaces, by an id that was checked, never over anything: one of that id is aside before"),
    ("engine/src/speakers.rs", "write_atomic(", 1, "own: the sets of loudspeakers of this Mac, in the library"),
    ("engine/src/subtitles.rs", "write_output(", 1, "chosen: over the very files that were there when the render was started, and only when that was agreed, else numbered; files::admit, rights::needed"),
    ("engine/src/takes.rs", "unmake(", 1, "chosen: a recording that this session made new and that was cancelled before it was finished, as it was made"),
    ("mcp/src/http.rs", "remove_file(", 1, "own: a token that is too short, in the library"),
    ("mcp/src/line.rs", "remove_file(", 1, "sockets only"),
    ("mcp/src/remote.rs", ".truncate(true)", 1, "own: the devices that are paired, the certificate and its key, beside their names, in the library (0600)"),
    ("mcp/src/remote.rs", "fs::rename(", 1, "own: the same, to their names"),
    ("media/src/imp/audio/mod.rs", "remove_file(", 3, "the cache: sound that is made again, by whole names of Pounce's"),
    ("media/src/imp/audio/store.rs", "fs::rename(", 1, "the cache: a name of Pounce's"),
    ("media/src/imp/audio/store.rs", "remove_file(", 4, "the cache: names of Pounce's"),
    ("media/src/imp/audio/store.rs", "write_atomic(", 2, "the cache: names of Pounce's"),
    ("media/src/imp/avf.rs", "remove_file(", 1, "the cache: a damaged file by a name of Pounce's"),
    ("media/src/imp/image.rs", "write_atomic(", 1, "save_image: who calls it (library only)"),
    ("media/src/imp/source.rs", "File::create(", 1, "the cache: a name of Pounce's"),
    ("media/src/imp/source.rs", "fs::rename(", 1, "the cache: a name of Pounce's"),
    ("media/src/imp/source.rs", "remove_file(", 1, "the cache: a part of this process"),
    ("media/src/imp/write/animation.rs", "Output::create(", 1, "chosen: as the writer was told (Taken)"),
    ("media/src/imp/write/mux.rs", "Output::create(", 1, "chosen: as the writer was told (Taken)"),
    ("media/src/imp/write/mxf.rs", "Output::create(", 1, "chosen: as the writer was told (Taken); OP-Atom also writes its sound beside it as `<name>_A<n>.mxf` under the same agreement: replaced only where the movie may be replaced, else kept under the next free number"),
    ("media/src/imp/write/package.rs", "File::create(", 1, "the cache: an HLS as one movie, of a name that only this process makes, while it is verified"),
    ("media/src/imp/write/package.rs", "Output::create(", 2, "chosen: as the writer was told (Taken); the list of an HLS whose place was taken meanwhile: under the next free number"),
    ("media/src/imp/write/package.rs", "rename_new(", 4, "chosen: the segments of an HLS to a folder of a new name, or into that of an earlier one where the movie is replaced (Taken) and its list is the one that was agreed about: those that this list names lie aside until the new list has the name, and are where they were when it does not get it. Never over anything"),
    ("media/src/imp/write/package.rs", "remove_dir(", 2, "own: the folder of an HLS that was not finished, and the one in which the earlier one lay aside, when they are empty"),
    ("media/src/imp/write/package.rs", "remove_file(", 3, "own: the MP4 that is made into another kind of movie, of a name that only Pounce makes; header, playlist and the segments that it names of an HLS whose list was replaced just now; what is in a new folder of an HLS that was not finished, by their names"),
    ("media/src/imp/write/package.rs", "write_output(", 1, "own: in the folder of an HLS that is not finished"),
    ("media/src/imp/write/passes.rs", "remove_file(", 1, "a file that was made anew a moment ago, of a name that only Pounce makes: it goes on without one"),
    ("media/src/imp/write/patch.rs", "Output::clone_of(", 1, "chosen: the movie whose pictures are replaced, as it was agreed (Taken); files::admit, rights::needed"),
    ("media/src/imp/write/sound.rs", "Output::create(", 1, "chosen: as the writer was told (Taken)"),
    ("media/src/imp/write/wav.rs", "write_atomic(", 1, "write_wav: only tests and examples call it"),
    ("media/src/lib.rs", "create_writer(", 1, "handed on"),
    ("media/src/lib.rs", "save_image(", 1, "handed on"),
    ("media/src/lib.rs", "write_wav(", 1, "handed on"),
    ("media/src/ofx/book.rs", "write_atomic(", 1, "own: what the bundles of OpenFX said and which plug-ins are blocked"),
    ("media/src/allowed.rs", "write_atomic(", 1, "own: which plug-ins of video cards the person allowed"),
    ("model/src/backups.rs", "fs::copy(", 2, "own: what a person saved, and what is kept apart, unfinished, in the hidden folder of backups"),
    ("model/src/backups.rs", "fs::rename(", 4, "own: in the hidden folder of backups: whole, one place further, and over what a person had saved before"),
    ("model/src/backups.rs", "remove_dir(", 1, "the folder of backups that a failed save made, when it is empty"),
    ("model/src/backups.rs", "remove_file(", 11, "own: the newest backup and one that is kept apart, unfinished, of a process that ended; whose the folder is, when a failed save made it; the state before an agent that is there under another name; a backup, and what was kept apart, of a save that failed or changed nothing; what was kept apart 13 weeks ago; an older one by its time in seconds, when another one of its day or week is there; which saves were an agent's"),
    ("model/src/backups.rs", "rename_new(", 4, "own: in the hidden folder of backups, to a name that nothing has"),
    ("model/src/backups.rs", "write_atomic(", 2, "own: in the hidden folder of backups: the state before an agent, which saves were an agent's"),
    ("model/src/synced.rs", "fs::rename(", 1, "own: in the hidden folder beside a film that a service keeps in step: the film as an opening found it takes its name, with its moment in it"),
    ("model/src/synced.rs", "fs::write(", 2, "own: the same, before it has its name; and in Pounce's own folder, what was written to this place from here last"),
    ("model/src/synced.rs", "remove_file(", 3, "own: in that folder, the oldest of this computer when there are more than three (states; and three that came from others) or 64 (notes); what could not take its name"),
    ("model/src/claims.rs", "fs::rename(", 5, "beside a film that is shared, in the folder of Pounce's: a claim and a turn of somebody who is gone, aside; one's own, said anew; a turn takes its name when nothing has it, or an empty folder; what the last save wrote, made a moment ago under a name that nobody can guess, in the place of what it says before"),
    ("model/src/claims.rs", "hard_link(", 2, "beside a film that is shared: a claim takes its name where nothing has it"),
    ("model/src/claims.rs", "remove_dir(", 6, "beside a film that is shared: folders of Pounce's, when they are empty (who takes over, a turn, all of it)"),
    ("model/src/claims.rs", "remove_file(", 10, "beside a film that is shared: what was made here a moment ago under a name that nobody can guess; claims that say so inside; films that were made in a turn and not finished; what the saves of those who share it wrote (saved-<16 hexadecimal digits>.pounce), when it is shared no more"),
    ("model/src/claims.rs", "rename_new(", 1, "beside a film that is shared: a claim that was taken away by mistake has its name again, never over anything"),
    ("model/src/doc.rs", "Output::own(", 1, "own: autosaves, numbered unless it is the one of this very opening of the project"),
    ("model/src/doc.rs", "remove_file(", 2, "own: the autosave of this very opening, when all of it is in the file, and an older state of it under another name"),
    ("model/src/doc.rs", "serialize::prepare(", 1, "chosen: over a file only when that was agreed, and what is there goes into the backups"),
    ("model/src/doc/shared.rs", "remove_file(", 3, "beside a film that is not shared any more, when nobody else has it open: the mark that it is, which says that it is Pounce's; in its folder, what earlier saves of those who share it wrote (saved-<16 hexadecimal digits>.pounce, files and no links), and what a save that did not take place wrote there"),
    ("model/src/fence.rs", "write_atomic(", 1, "own: what a project file has named, in the library"),
    ("model/src/line.rs", "fs::rename(", 2, "own: the same"),
    ("model/src/line.rs", "fs::write(", 3, "own: the line of a film, in its hidden folder of backups: new in a folder that was just made, and a shorter one, unfinished; what the film held while there was work on it, unfinished"),
    ("model/src/lock.rs", "fs::write(", 2, "beside the project: only over a lock as Pounce writes them, through no link; of a film that others have open as well, in their name"),
    ("model/src/lock.rs", "remove_file(", 1, "the lock of this very process"),
    ("model/src/past.rs", "remove_file(", 3, "the cache: older steps of what is open, by the path that this very process made new, in undo/"),
    ("model/src/places.rs", "write_atomic(", 1, "own: rules of this Mac"),
    ("model/src/saves.rs", "fs::rename(", 3, "own: whose a hidden folder of backups is; where a film has been, and its files, in the library"),
    ("model/src/saves.rs", "fs::write(", 4, "own: the same, unfinished; of which film a copy is, in the library"),
    ("model/src/saves.rs", "rename_new(", 1, "own: the hidden folder of backups of a film that was renamed or moved, to a name that nothing has"),
    ("model/src/serialize.rs", "Output::create(", 1, "chosen: as the caller was told (Taken); a project that may be replaced: the very file that is in the backups by then, what came since stays"),
    ("model/src/serialize.rs", "Output::create_at(", 1, "a film that several computers share: in the folder of one's own turn, a name that nobody can guess, created new"),
    ("model/src/serialize.rs", "remove_dir(", 1, "folders that a failed save made, when they are empty"),
    ("model/src/sealed.rs", "write_atomic(", 1, "own: what Pounce has kept of a project that is locked, as it is, locked"),
    ("model/src/unsaved.rs", "File::create(", 1, "own: that an opening lives, an empty file with a name of ten digits in the library"),
    ("model/src/unsaved.rs", "fs::rename(", 1, "own: the same, when it is locked"),
    ("model/src/unsaved.rs", "fs::write(", 1, "own: that all folders were looked into, an empty file in `Unsaved` in the library"),
    ("model/src/unsaved.rs", "remove_file(", 9, "own: work that was copied to the place where it is kept for a month (another volume), and a copy that was not finished; that an opening lives, when it has ended (a name of ten digits in the library, twice); what was put aside a month ago, .pounce files only; an autosave behind the newest 20 whose state is, byte for byte of its content, in the file that it belongs to or in a backup of it; in `Unsaved`, which folder of the library had journals, when there is none (or it lies elsewhere and that is written there), and what is no such name and is a day old"),
    ("model/src/unsaved.rs", "rename_new(", 2, "own: work that was saved by who took it up, or that somebody throws away, to the place where it is kept for a month, never over anything"),
    ("model/src/unsaved.rs", "sys::copy_file(", 1, "own: work that somebody throws away, to the place where it is kept for a month, on another volume: a part with a name that only Pounce makes"),
    ("model/src/unsaved.rs", "write_atomic(", 2, "own: which folder of the library has journals, in `Unsaved` there; which files were put aside, in the library"),
    ("model/src/voice_words.rs", "write_atomic(", 1, "own: what the person said about voices of real people, in the library"),
    ("mxf/src/lib.rs", "File::create(", 1, "chosen: `Writer::create`, which only tests call; a render writes through media's Output"),
    ("mxf/src/cut.rs", "hard_link(", 1, "chosen: a part of an MXF file that this call wrote (media_manage, an archive with handles), under the name that was chosen; a link never replaces what lies there"),
    ("mxf/src/cut.rs", "fs::rename(", 1, "own: the same, from the hidden name that this call gave it beside, where the volume has no hard links and nothing lies under the chosen name"),
    ("mxf/src/cut.rs", "remove_file(", 2, "own: that hidden name of this call and process, once the part has its name, or when it failed"),
    ("dcp/src/dcp.rs", "fs::write(", 6, "chosen: the folder `.dcp` of a render, which `Package::create` takes only empty or makes new; the files of the package inside of it, named by their own ids"),
    ("dcp/src/dcp.rs", "remove_dir(", 2, "own: what this package made, by the names that it gave (with its own ids), when it is not finished; folders of it and its own where nothing else is in them; what somebody else put there stays"),
    ("dcp/src/dcp.rs", "remove_file(", 1, "own: what this package made, by the names that it gave (with its own ids), when it is not finished; folders of it and its own where nothing else is in them; what somebody else put there stays"),
    ("dcp/src/place.rs", "remove_file(", 2, "own: a small file in the new folder of a package that says that it is not finished and who makes it; and what a process of this Mac that ended in the middle left in such a folder, which was empty when it began: files named by a kind and an id of theirs, and its movie `pictures.mov`; what somebody else put there stays"),
    ("dcp/src/track.rs", "File::create(", 3, "chosen: track files inside of the folder of a package (the same agreement), named by their own ids"),
    ("dcp/src/imf.rs", "File::create(", 3, "chosen: track files inside of the folder `.imf` of a render, which `Package::create` takes only empty or makes new; named by their own ids"),
    ("dcp/src/imf.rs", "fs::write(", 1, "chosen: the playlists and lists of the package inside of the same folder, named by their own ids"),
    ("dcp/src/imf.rs", "remove_dir(", 1, "own: what this package made, by the names that it gave (with its own ids), when it is not finished; its folder where it made that and nothing else is in it"),
    ("dcp/src/imf.rs", "remove_file(", 1, "own: what this package made, by the names that it gave (with its own ids), when it is not finished; its folder where it made that and nothing else is in it"),
    ("media/src/imp/write/dcp.rs", "remove_file(", 2, "own: the movie `pictures.mov` inside of a new package, whose frames are in the track file by then, or which is not finished"),
    ("pounce/src/gui.rs", "write_output(", 1, "chosen: pictures of `pounce shot`, over what is there only with --overwrite"),
    ("pounce/src/main.rs", "fs::write(", 1, "the folder for temporary files, with the number of the process"),
    ("render/src/comp/disk.rs", "write_atomic(", 1, "the cache: a name of Pounce's"),
    ("speech/src/apple.rs", "remove_file(", 1, "the cache: sound for the recogniser that this call wrote"),
    ("speech/src/apple.rs", "write_wav(", 1, "the cache: a name of Pounce's, of this process"),
    ("speech/src/apple/voices.rs", "fs::write(", 1, "own: what a voice of the system said, into the temporary file that the caller named for it (a name of Pounce's, of this process)"),
    ("speech/src/apple/voices.rs", "remove_file(", 1, "own: that temporary file, by the name that this call gave it, once it was read"),
    ("speech/src/store.rs", "write_atomic(", 1, "the cache: a name of Pounce's"),
    ("story/src/facts.rs", "write_atomic(", 1, "the cache: a name of Pounce's"),
    ("ui/src/core/headless.rs", "fs::write(", 2, "tests and examples"),
    ("ui/src/core/platform.rs", "fs::copy(", 1, "own: what the photo library lends, into the folder that was made for this pick, under a name that is free in it"),
    ("ui/src/core/platform.rs", "fs::rename(", 1, "own: the same on one disk; what is renamed is the copy that the system made for Pounce and removes itself"),
    ("ui/src/core/platform.rs", "remove_dir(", 1, "own: that folder, when it is empty"),
    ("ui/src/core/platform.rs", "remove_file(", 1, "own: the copies that were put into that folder, by their names, once they are imported"),
    ("views/src/files.rs", "save_project(", 1, "chosen in the panel of the system, which asked; the guard; what is replaced goes into the backups"),
    ("views/src/files.rs", "write_atomic(", 1, "own: settings and what the session keeps; the file of shortcuts that was chosen in the panel of the system, which asked"),
    ("views/src/files/journal.rs", "remove_file(", 3, "own: the journal of this very opening of a project, when the project is in its file or the change was taken back, and an older state of it in another place"),
    ("views/src/files/journal.rs", "write_atomic(", 1, "own: which session is on"),
    ("views/src/files/journal.rs", "write_own(", 1, "own: the journal of this very opening of a project, numbered beside those of others"),
    ("views/src/prefs.rs", "rename_new(", 1, "own: settings that cannot be read, aside, never over anything"),
    ("views/src/prefs.rs", "write_atomic(", 1, "own: the settings"),
    ("vision/src/apple/coreml.rs", "fs::rename(", 1, "own: a model that the system compiled, from its temporary folder into the library, by its checksum"),
    ("vision/src/mask.rs", "write_atomic(", 1, "the cache: a name of Pounce's"),
    ("vision/src/nets.rs", "fs::rename(", 1, "own: a package of the library, aside under a free name"),
    ("vision/src/nets.rs", "write_own(", 2, "own: a package that was read and found sound, in the library, by its id; the one that had the id, aside under a free name"),
    ("vision/src/stabilize.rs", "write_atomic(", 1, "the cache: names of Pounce's"),
    ("vision/src/stabilize/store.rs", "remove_file(", 1, "the cache: solved cameras, by whole names of Pounce's"),
    ("vision/src/style.rs", "remove_file(", 1, "own: the copy of a model that the system has compiled, by the name that this very process gave it"),
    ("vision/src/style.rs", "write_atomic(", 1, "own: a copy of a model for the system to compile, in the library, by its checksum and this process"),
    ("commands/src/panels.rs", "fs::rename(", 1, "own: the folder of an installed panel, by its name in the library of panels, from a part of this process beside it; installed by the person alone (overwrite=true where one of that name is)"),
    ("commands/src/panels.rs", "fs::write(", 1, "own: the files of a panel in a part of this process in the library of panels, copied from the folder that the person chose"),
    ("commands/src/panels.rs", "remove_dir_all(", 3, "own: a part of this process in the library of panels; the folder of a panel that is replaced (overwrite=true) or removed (panel_remove) by the person, by its name there"),
    ("commands/src/panels.rs", "write_atomic(", 1, "own: what the person has agreed to for each panel, in the library"),
    ("media/src/web/ograf.rs", "fs::rename(", 1, "own: the folder of a template in the library of graphics, named by the SHA-256 of its files, from a part of this process beside it"),
    ("media/src/web/ograf.rs", "fs::write(", 2, "own: the files of a template and the note of their SHA-256, in a part of this process in the library of graphics"),
    ("media/src/web/ograf.rs", "remove_dir_all(", 2, "own: a part of this process in the library of graphics; the folder of a template whose note does not hold the SHA-256 of its name (damaged), replaced by the same files"),
];

/// The lines of a file that are in the program: no tests, no comments.
fn code(s: &str) -> Vec<&str> {
    let mut out = vec![];
    // indentation of the test that is being left out, and whether it has begun
    let mut skip: Option<(usize, bool)> = None;
    for l in s.lines() {
        let t = l.trim_start();
        let k = l.len() - t.len();
        match skip {
            Some(_) if t.is_empty() => {}
            Some((at, begun)) => {
                let alone = !begun && k == at && !t.starts_with('#') && t.trim_end().ends_with([';', '}']);
                skip = if l.starts_with(&format!("{}}}", " ".repeat(at))) || alone { None } else { Some((at, begun || !t.starts_with(['#', '/']))) };
            }
            None if t.starts_with("#[cfg(test)]") || t.starts_with("#[cfg(all(test") => skip = Some((k, false)),
            None if !t.starts_with("//") => out.push(l),
            None => {}
        }
    }
    out
}
#[test]
fn every_place_that_removes_or_replaces_files_was_asked_about() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path().join("src")).filter(|p| p.is_dir()).collect();
    let mut seen: Vec<(String, &str, usize)> = vec![];
    while let Some(d) = dirs.pop() {
        for p in std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()) {
            let name = p.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                dirs.push(p);
                continue;
            }
            if ["e2e/", "testgen/", "bench/"].iter().any(|x| name.starts_with(x)) || !name.ends_with(".rs") || name.ends_with("/tests.rs") || name.contains("/tests/") {
                continue;
            }
            let s = std::fs::read_to_string(&p).unwrap();
            let lines = code(&s);
            for c in CALLS {
                let n: usize = lines.iter().filter(|l| !l.contains(&format!("fn {c}"))).map(|l| l.matches(c).count()).sum();
                if n > 0 {
                    seen.push((name.clone(), c, n))
                }
            }
        }
    }
    let known = |s: &(String, &str, usize)| PLACES.iter().any(|p| (p.0, p.1, p.2) == (s.0.as_str(), s.1, s.2));
    let new: Vec<_> = seen.iter().filter(|s| !known(s)).collect();
    let gone: Vec<_> = PLACES.iter().filter(|p| !seen.iter().any(|s| (s.0.as_str(), s.1, s.2) == (p.0, p.1, p.2))).map(|p| (p.0, p.1, p.2)).collect();
    assert!(new.is_empty() && gone.is_empty(), "read these and say in the list what may lie there: {new:#?}\nin the list, and not so in the program: {gone:#?}");
    assert!(PLACES.iter().all(|p| p.3.len() > 5));
}
///  6.16 is this list.
#[test]
fn the_document_has_the_same_places() {
    let doc = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/mcp-spec.md")).unwrap();
    let s = &doc[doc.find("### 6.16").unwrap()..];
    let end = [s[8..].find("\n## "), s[8..].find("\n### ")].into_iter().flatten().min();
    let s = &s[..end.map_or(s.len(), |i| i + 8)];
    let line = |p: &(&str, &str, usize, &str)| format!("| `{}` | `{}` | {} | {} |", p.0, p.1, p.2, p.3);
    let missing: Vec<String> = PLACES.iter().map(line).filter(|l| !s.contains(l)).collect();
    assert!(missing.is_empty(), "docs/research/mcp-spec.md 6.16 lacks:\n{}", missing.join("\n"));
    assert_eq!(s.lines().filter(|l| l.starts_with("| `")).count(), PLACES.len(), "a line there that is not in the list");
}
/// Folders that somebody names are made by `ground::folder`, which asks whether files may go there. These make their own: in the library, in the cache, beside a project
/// (its states), or right behind that question. A file that is new here was not asked about.
const FOLDERS: &[(&str, usize)] = &[
    ("base/src/cache.rs", 3),
    ("base/src/diag.rs", 2),
    ("base/src/ground.rs", 1),
    ("base/src/lib.rs", 3),
    ("base/src/sys.rs", 1),
    ("commands/src/assistants.rs", 1),
    ("commands/src/audit.rs", 2),
    ("commands/src/calibration.rs", 3),
    ("commands/src/chat/kept.rs", 1),
    ("commands/src/chat/program.rs", 1),
    ("commands/src/cloud.rs", 1),
    ("commands/src/control/map.rs", 1),
    ("commands/src/files.rs", 1),
    ("commands/src/foreign_facts.rs", 1),
    ("commands/src/hooks.rs", 2),
    ("commands/src/makers.rs", 1),
    ("commands/src/panels.rs", 2),
    ("commands/src/providers.rs", 4),
    ("commands/src/recent.rs", 1),
    ("commands/src/scripts/mod.rs", 2),
    ("commands/src/steps.rs", 1),
    ("commands/src/tools/amf.rs", 1),
    ("commands/src/tools/calibrate.rs", 1),
    ("commands/src/tools/color.rs", 9),
    ("commands/src/tools/comp.rs", 1),
    ("commands/src/tools/comp_more.rs", 1),
    ("commands/src/tools/daw.rs", 1),
    ("commands/src/tools/library.rs", 1),
    ("commands/src/tools/macros.rs", 2),
    ("commands/src/tools/manager.rs", 1),
    ("commands/src/tools/packages.rs", 1),
    // a temporary folder for the copy of a catalogue that is in use
    ("commands/src/tools/photo/moved/catalogue.rs", 1),
    ("commands/src/tools/photo/out.rs", 2),
    ("commands/src/tools/photo/proof.rs", 1),
    ("commands/src/tools/review.rs", 1),
    ("commands/src/tools/settings_files.rs", 1),
    ("commands/src/tools/snapshots.rs", 1),
    ("commands/src/tools/spelling.rs", 1),
    ("commands/src/tools/story/eval.rs", 1),
    ("commands/src/tools/story/preview.rs", 2),
    ("commands/src/tools/story/recipe.rs", 2),
    ("commands/src/tools/templates.rs", 3),
    ("commands/src/tools/title_templates.rs", 2),
    // (the library, for the mark of the version that has run also where what the one before left could not be kept)
    ("commands/src/updates.rs", 5),
    ("commands/src/versions.rs", 2),
    ("dcp/src/dcp.rs", 1),
    ("engine/src/cache/owners.rs", 1),
    ("engine/src/cache/store.rs", 1),
    ("engine/src/carry/package.rs", 2),
    ("engine/src/code.rs", 2),
    ("engine/src/drawn.rs", 1),
    ("engine/src/export.rs", 1),
    ("engine/src/export/through.rs", 1),
    ("engine/src/farm.rs", 2),
    ("engine/src/ingest_presets.rs", 2),
    ("engine/src/job_log.rs", 1),
    ("engine/src/plug.rs", 6),
    ("engine/src/render_presets.rs", 2),
    ("engine/src/spaces.rs", 2),
    ("engine/src/tether/mod.rs", 1),
    ("engine/src/speakers.rs", 1),
    ("mcp/src/line.rs", 1),
    ("mcp/src/remote.rs", 2),
    ("media/src/imp/audio/store.rs", 1),
    ("media/src/imp/source.rs", 1),
    ("media/src/imp/write/package.rs", 2),
    ("media/src/web/ograf.rs", 1),
    ("model/src/backups.rs", 4),
    ("model/src/claims.rs", 2),
    ("model/src/doc.rs", 1),
    ("model/src/doc/shared.rs", 3),
    ("model/src/fence.rs", 1),
    ("model/src/places.rs", 1),
    ("model/src/saves.rs", 3),
    ("model/src/serialize.rs", 2),
    ("model/src/synced.rs", 2),
    ("model/src/unsaved.rs", 4),
    ("pounce/src/gui.rs", 1),
    ("render/src/comp/disk.rs", 1),
    ("speech/src/apple.rs", 1),
    ("speech/src/store.rs", 1),
    ("story/src/facts.rs", 1),
    ("ui/src/core/platform.rs", 1),
    ("ui/src/shell/app.rs", 1),
    ("views/src/browser/colour.rs", 1),
    // (those of plug-ins of video cards, in the library)
    ("views/src/allowed.rs", 1),
    // (a passing folder, for what is printed)
    ("views/src/calibrate.rs", 1),
    ("views/src/photo_print.rs", 1),
    ("vision/src/apple/coreml.rs", 1),
    ("vision/src/mask.rs", 1),
    ("vision/src/nets.rs", 2),
    ("vision/src/stabilize.rs", 2),
    ("vision/src/stabilize/store.rs", 1),
    ("vision/src/style.rs", 1),
];
#[test]
fn folders_that_somebody_names_are_asked_about() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path().join("src")).filter(|p| p.is_dir()).collect();
    let mut seen: Vec<(String, usize)> = vec![];
    while let Some(d) = dirs.pop() {
        for p in std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()) {
            let name = p.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                dirs.push(p);
                continue;
            }
            if ["e2e/", "testgen/", "bench/"].iter().any(|x| name.starts_with(x)) || !name.ends_with(".rs") || name.ends_with("/tests.rs") || name.contains("/tests/") {
                continue;
            }
            let s = std::fs::read_to_string(&p).unwrap();
            let n: usize = code(&s).iter().map(|l| ["create_dir(", "create_dir_all(", "create_dir)", "create_dir_all)", "create_dir,", "create_dir_all,"].iter().map(|c| l.matches(c).count()).sum::<usize>()).sum();
            if n > 0 {
                seen.push((name, n))
            }
        }
    }
    seen.sort();
    let want: Vec<(String, usize)> = FOLDERS.iter().map(|f| (f.0.to_string(), f.1)).collect();
    let new: Vec<_> = seen.iter().filter(|s| !want.contains(s)).collect();
    let gone: Vec<_> = want.iter().filter(|s| !seen.contains(s)).collect();
    assert!(new.is_empty() && gone.is_empty(), "use ground::folder, or say here that it is Pounce's own: {new:#?}\nin the list, and not so in the program: {gone:#?}");
}
