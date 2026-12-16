//! What a command of the registry is on the Photo page. A key means one thing in the whole program (I-1, G-14), and an album has no time: what is of film does nothing
//! here and says why, and where a photographer plainly meant something that has another key, it names that one. Every command is sorted here, and nowhere else.
use crate::objects::Obj;
use crate::session::{Page, Session};
use pn_ui::i18n::{Entry, tr, trf};
use pn_ui::prelude::*;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const STRINGS: &[Entry] = &[
    ("here.film", "Only for film, not for photos", "只用于影片，不用于照片"),
    ("here.meant", "Only for film. {what}: {key}", "只用于影片。{what}：{key}"),
    ("here.none", "No photos yet", "还没有照片"),
    ("here.menu", "in the menu of the photo", "在照片的菜单里"),
    ("here.reject", "Reject a photo", "弃用照片"),
    ("here.take_back", "Take the photo back", "取消弃用"),
    ("here.no_stars", "Take the stars off", "去掉星级"),
    ("here.stars", "Stars", "星级"),
    ("here.before_after", "Before and after", "前后对比"),
    ("here.beside", "Photos beside each other", "并排查看照片"),
    ("here.actual", "The photo at 100 %", "照片以 100 % 显示"),
    ("here.more", "Choose more photos", "多选照片"),
    ("here.masks", "Masks of photos", "照片的蒙版"),
    ("here.show_mask", "Show mask", "显示蒙版"),
    ("here.hide_edits", "Hide all edits", "隐藏所有调整"),
    ("here.hidden", "All edits are hidden. {key} shows them again", "已隐藏所有调整，再按 {key} 恢复显示"),
    ("here.shown", "All edits are shown", "已显示所有调整"),
    ("here.shown_for", "All edits are shown again, so that your change can be seen", "已恢复显示所有调整，才能看到改动"),
    ("here.hidden_badge", "Edits hidden", "调整已隐藏"),
    ("here.clipping", "Clipping warning", "溢出警告"),
    ("here.find", "Find the photo…", "查找照片…"),
    ("here.looks", "Import looks", "导入风格"),
];
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Here {
    /// The same on every page.
    Everywhere,
    /// Of photos, where there are none yet too: they come by it.
    Coming,
    /// Of photos: where there are none it says so.
    Photos,
    /// Of film. What is on of it is seen here too, and can be switched off.
    Off,
    /// Of film: of time, sound, tracks, nodes; or it would leave the page.
    Film,
}
#[rustfmt::skip]
const EVERYWHERE: &[&str] = &[
    "selection.all", "selection.none", "selection.up", "selection.extendPrev", "selection.extendNext", "selection.restore", "param.next", "param.prev", "object.edit",
    "way.clear", "field.again", "object.remove", "object.removeClose", "object.enable", "solo.end", "object.reset", "object.cut", "object.copy", "object.duplicate",
    "object.nudgeBack", "object.nudgeForward", "object.nudgeBackFine", "object.nudgeForwardFine", "object.nudgeBackStepped", "object.nudgeForwardStepped", "menu.subject",
    "object.why", "object.address", "annotate.stop", "selection.prev", "selection.next", "selection.first", "selection.last", "find.open", "view.fit", "view.subject",
    "view.actual", "view.zoomIn", "view.zoomOut", "view.verticalLayout", "view.maximize", "channel.rgb", "channel.red", "channel.green", "channel.blue", "channel.luma",
    "channel.alpha", "channel.saturation", "viewer.rulers", "viewer.ownGuides", "viewer.rulerPercent", "guides.clear", "viewer.guides", "viewer.falseColor",
    "viewer.peaking", "viewer.zebra", "viewer.controls", "viewer.data", "viewer.cinema", "scope.waveform", "scope.parade", "scope.vector", "scope.histogram", "scope.cie",
    "scope.window", "cache.clear", "page.media", "page.cut", "page.compose", "page.edit", "page.color", "page.audio", "page.deliver", "page.photo", "page.last", "panel.browser", "panel.inspector",
    "panel.timeline", "panel.nodes", "panel.scopes", "panel.keyframes", "panel.mixer", "panel.queue", "panel.history", "panel.loudness", "panel.meters", "panel.assemble",
    "panel.extensions", "extensions.install", "panel.assistant", "assistant.ask", "assistant.point", "assistant.new", "assistant.stop", "assistant.undo", "workspace.save",
    "page.hide", "page.showAll", "layout.reset", "window.fullscreen", "window.second", "viewer.feed", "display.calibrate", "agent.panel", "agent.replay", "agent.watch",
    "ui.larger", "ui.smaller", "pointer.keys", "pointer.menu", "app.palette", "app.settings", "app.shortcuts", "connections.show", "surface.learn", "macro.record", "macro.run1", "macro.run2",
    "macro.run3", "macro.run4", "macro.run5", "macro.run6", "macro.run7", "macro.run8", "macro.run9", "settings.preset", "settings.import", "settings.export",
    "settings.reset", "plugin.show", "plugin.install", "plugin.follow", "app.language", "app.manual", "app.guide", "app.help", "app.diagnostics", "app.log", "app.notices",
    "app.updates", "app.releasePage", "app.skipRelease", "app.about", "project.new", "project.open", "project.openBeside", "project.openReadOnly", "project.next",
    "project.revert", "project.seal", "project.merge", "project.share", "project.refresh", "project.keepFromOthers", "project.cloud", "project.save", "project.saveCopy",
    "project.settings", "project.close", "project.versions", "project.archive", "project.along", "media.asOneClip", "edit.undo", "edit.redo", "media.relink",
    "media.ingest", "media.ingestCard", "media.ingestPresets", "media.verifyCopies", "media.quality", "media.look", "media.album", "media.rate", "media.exportList",
    "media.importList", "media.watch", "lut.relink", "lut.convert", "space.import", "space.adopt", "space.keep", "ocio.config", "ocio.none", "ocio.cg", "ocio.studio",
    "media.folder", "media.eject", "media.refresh", "media.show", "job.render", "job.renderAll", "job.cancel", "job.pause", "job.resume", "job.check", "job.copyLog",
    "job.upload", "job.key", "job.otherMacs", "job.removeDone", "job.savePreset", "job.updatePreset", "job.editPreset", "job.removePreset", "job.restorePreset",
    "job.importPresets", "job.exportPreset", "history.goTo",
];
#[rustfmt::skip]
const COMING: &[&str] = &[
    "media.import", "media.photos", "lut.import", "photo.follow", "photo.tether", "photo.fromLightroom", "photo.lightroomFolder",
];
/// In the order in which the palette offers them.
#[rustfmt::skip]
const PHOTOS: &[&str] = &[
    "photo.export", "photo.group", "grade.auto", "photo.camera", "clip.removeAttributes", "object.pasteOnto", "grade.fromPrev", "viewer.compare", "viewer.lightbox",
    "viewer.map", "viewer.tiles", "photo.print", "photo.collage", "photo.tiles", "photo.gallery", "photo.document", "photo.cutout", "photo.privacy", "photo.film", "photo.merge", "photo.auto", "viewer.key", "viewer.bypass", "viewer.limits", "viewer.proof", "grade.group", "grade.ungroup",
    "grade.collapse", "photo.denoise", "photo.enlarge", "photo.mergeHdr", "photo.mergePanorama", "photo.mergeHdrPanorama", "photo.mergeFocus", "photo.mergeNoise", "photo.mergeTrails", "photo.mergeLong", "photo.mergeEmpty", "photo.negative",
    "version.new", "version.next", "version.prev", "grade.save", "object.note", "object.label", "photo.takeOver", "crop.r11", "crop.r43", "crop.r916", "crop.r185",
    "crop.r239", "crop.reset", "clip.flipH", "clip.flipV", "job.quick", "job.add", "frame.save", "object.open", "object.paste", "flag.orange", "flag.apricot", "flag.yellow", "flag.lime",
    "flag.olive", "flag.green", "flag.teal", "flag.navy", "flag.blue", "flag.purple", "flag.violet", "flag.pink", "flag.tan", "flag.beige", "flag.brown", "flag.chocolate",
    "flag.clear", "step.back", "step.forward", "step.backStepped", "step.forwardStepped", "go.back", "go.forward", "go.start", "go.end", "number.1", "number.2", "number.3",
    "number.4", "number.5", "number.6", "number.7", "number.8", "number.9", "grade.fromPrev2", "pick.color", "window.paint", "window.erase", "window.clearPaint",
    "pick.grey", "grade.chart", "grade.chartShown", "grade.saveLut", "favourite.1", "favourite.2", "favourite.3", "favourite.4", "favourite.5", "favourite.6",
    "favourite.7", "favourite.8", "favourite.9", "memory.1", "memory.2", "memory.3", "memory.4", "memory.5", "memory.6", "memory.7", "memory.8", "memory.9", "viewer.wipe",
    "viewer.gamut",
];
#[rustfmt::skip]
const OFF: &[&str] = &[
    "viewer.look", "viewer.leftEye", "viewer.rightEye", "viewer.sideBySide", "viewer.topBottom", "viewer.anaglyph", "viewer.bypassGrades", "viewer.bypassEffects",
    "viewer.bypassComps", "viewer.node", "viewer.safe", "viewer.seen", "viewer.annotations", "viewer.timecode", "toggle.proxy", "toggle.autoKey", "mask.pen",
    "capture.record", "capture.liveGrade",
];
#[rustfmt::skip]
const FILM: &[&str] = &[
    "selection.nearestEdit", "selection.nearestClip", "selection.forward", "selection.back", "selection.forwardAll", "selection.backAll", "selection.above",
    "selection.below", "selection.side", "selection.av", "param.expression", "object.solo", "object.pasteInsert", "clip.byNumber", "role.dialogue", "role.music",
    "role.sfx", "role.ambience", "role.broll", "role.titles", "role.none", "role.select", "role.solo", "marker.add", "marker.addClip", "annotate.arrow", "annotate.line",
    "annotate.ellipse", "annotate.rectangle", "annotate.stroke", "annotate.clear", "chapter.mark", "chapter.picture", "chapter.copy", "chapter.bar", "keyframe.set", "keyframe.separate",
    "keyframe.only", "keyframe.rows", "keyframe.linear", "keyframe.hold", "keyframe.easeIn", "keyframe.easeOut", "keyframe.easeBoth", "keyframe.bezier", "keyframe.spline",
    "keyframe.path", "keyframe.back", "keyframe.bounce", "keyframe.elastic", "keyframe.spring", "keyframe.reverse", "keyframe.sheet", "keyframe.loop", "keyframe.pingPong",
    "keyframe.relative", "play.toggle", "play.reverse", "play.shuttleBack", "play.stop", "play.return", "play.again", "play.shuttleForward", "play.half", "play.review",
    "play.slower", "play.faster", "step.backFine", "step.forwardFine", "mark.in", "mark.out", "mark.extent", "mark.clear", "mark.soundIn", "mark.soundOut", "play.around",
    "play.inOut", "play.loop", "play.loopEdit", "play.scrub", "go.source", "go.reveal", "go.timeline", "go.uses", "go.timecode", "go.timecodePlus", "go.timecodeMinus",
    "go.in", "go.out", "marker.next", "marker.prev", "keyframe.next", "keyframe.prev", "cut.split", "cut.splitAll", "cut.join", "trim.head", "trim.tail", "trim.headOpen",
    "trim.tailOpen", "trim.extend", "trim.extendRipple", "trim.extendOpen", "trim.backFive", "trim.forwardFive", "trim.ripple", "trim.slip", "trim.slide", "gap.close",
    "gap.closeAll", "gap.insert", "gap.mark", "gap.fill", "gap.fillSpeed", "range.pick", "range.focus", "range.split", "range.remove", "range.removeClose", "clip.swap",
    "clip.swapPrevious", "cut.scenes", "cut.scenesHeld", "transition.add", "transition.addAll", "transition.toggle", "transition.alignStart", "transition.alignCenter",
    "transition.alignEnd", "transition.short", "transition.fit", "transition.trim", "transition.replaceAll", "transition.wipe", "transition.makeDefault", "clip.link",
    "clip.speed", "clip.freeze", "clip.reverse", "clip.fitFill", "ramp.slow_in", "ramp.slow_out", "ramp.speed_up", "ramp.flash_in", "ramp.flash_out", "ramp.bullet",
    "ramp.hero", "ramp.montage", "ramp.jump_cut", "ramp.rewind", "ramp.boomerang", "pan.in", "pan.out", "pan.left", "pan.right", "pan.up", "pan.down", "pan.pushLeft", "pan.pushRight",
    "pan.linear", "pan.easeIn", "pan.easeOut", "pan.easeBoth", "pan.rects", "pan.swap", "pan.clear", "crop.stays", "pip.topLeft", "pip.topRight", "pip.bottomLeft",
    "pip.bottomRight", "pip.round", "collage.grid", "collage.row", "collage.column", "clip.compound", "clip.compoundAnyway", "clip.decompose", "clip.multicam", "multicam.group",
    "multicam.resync", "multicam.voice", "multicam.follow", "multicam.ownGrade", "multicam.flatten", "multicam.splitGaps", "multicam.fromTimeline",
    "multicam.linkOriginals", "multicam.originals", "multicam.markReplay", "multicam.replays", "multicam.gridAll", "multicam.grid2", "multicam.grid4", "multicam.grid9",
    "multicam.grid16", "multicam.grid25", "multicam.previousPage", "multicam.nextPage", "multicam.fullScreen", "media.syncSound", "media.detachSound", "clip.align",
    "take.next", "take.prev", "take.add", "take.finalise", "clip.stabilize", "clip.stabilizeRecorded", "clip.stabilizeFilm", "clip.unstabilize", "clip.splitLayers", "clip.alignEyes", "fade.in",
    "fade.out", "sound.forward", "sound.back", "sound.slipForward", "sound.slipBack", "sound.headForward", "sound.headBack", "sound.tailForward", "sound.tailBack",
    "sound.frames", "angle.1", "angle.2", "angle.3", "angle.4", "angle.5", "angle.6", "angle.7", "angle.8", "angle.9", "clip.closeUp", "track.add", "tracks.lowest",
    "tracks.compact", "tracks.byKind", "tracks.removeEmpty", "track.lock", "track.positionLock", "timeline.positionLock", "timeline.rippleMarkers", "track.sync",
    "track.autoSelect", "target.v1", "target.v2", "target.v3", "target.v4", "target.v5", "target.v6", "target.v7", "target.v8", "target.a1", "target.a2", "target.a3",
    "target.a4", "target.a5", "target.a6", "target.a7", "target.a8", "title.add", "subtitle.add", "subtitle.fromSpeech", "subtitle.fix", "subtitle.dub", "subtitle.split", "subtitle.merge",
    "subtitle.snap", "subtitle.snapSpeech", "subtitle.pull", "subtitle.push", "subtitle.link", "subtitle.unlink", "subtitle.toTitles", "subtitle.cues",
    "subtitle.fromTitles", "transcript.fillers", "transcript.pauses", "transcript.mark", "transcript.assemble", "transcript.alignScript", "place.insert", "place.nearest",
    "place.overwrite", "place.append", "place.onTop", "place.insertPicture", "place.overwritePicture", "place.appendPicture", "place.onTopPicture", "place.insertSound",
    "place.overwriteSound", "place.appendSound", "place.onTopSound", "place.timecode", "toggle.paintOverlay", "place.replace", "place.replaceSync", "place.fit",
    "place.rippleOverwrite", "still.grab", "version.share", "version.unshare", "version.default", "node.add", "node.addBefore", "node.addParallel", "node.addOutside",
    "node.addLayer", "node.arrange", "node.extract", "node.compound", "node.decompose", "node.layerAdd", "node.swap", "node.share", "node.unlink", "node.lock", "node.uses",
    "node.key", "curve.key", "window.key", "node.compare", "track.forward", "track.backward", "track.both", "track.stop", "track.features", "track.clear", "window.circle",
    "window.rectangle", "window.polygon", "window.curve", "window.gradient", "window.convert", "window.person", "window.object", "window.depth", "window.sky",
    "window.pick", "outline.ellipse", "outline.rectangle", "outline.face", "outline.follow", "outline.invert", "outline.remove", "window.remake", "printer.redUp",
    "printer.redDown", "printer.greenUp", "printer.greenDown", "printer.blueUp", "printer.blueDown", "printer.allUp", "printer.allDown", "channels.swapRG",
    "channels.swapGB", "channels.swapRB", "pick.white", "pick.black", "grade.suggested", "grade.match", "grade.ripple", "grade.rippleOffset", "grade.ripplePercent",
    "grade.appendNode", "grade.saveLutLog", "grade.saveCdl", "grade.importCdl", "grade.saveAmf", "grade.importAmf", "fx.add", "window.add", "audio.record",
    "audio.recordCue", "audio.speak", "media.generate", "audio.sayAgain", "audio.changeVoice", "audio.consents", "audio.fieldAmbix", "audio.field514", "audio.field714",
    "audio.objects", "audio.bed714", "audio.bed222", "audio.monitorMute", "audio.normalize", "audio.analyse", "audio.loudnessReset", "bus.add", "audio.arm",
    "audio.unitWindow", "tab.close", "still.next", "still.prev", "still.show", "track.display", "track.lanes", "view.quickStrip", "viewer.nodes", "viewer.beside",
    "toggle.snap", "toggle.linked", "toggle.keepSync", "toggle.skim", "toggle.gang", "viewer.synced", "toggle.automation", "play.resolution", "play.check", "play.follow", "cache.mark",
    "cache.unmark", "cache.keep", "cache.letGo", "clip.renderInPlace", "clip.revertInPlace", "track.taller", "track.shorter", "assemble.judge", "variant.vertical",
    "variant.square", "variant.shorts", "variant.update", "cover.mark", "cover.best", "cover.here", "cover.upright", "accents.add", "spectrum.add", "punch.in", "script.film", "talk.finish", "music.lofi", "music.piano", "music.upbeat", "music.travel", "music.cinematic", "music.ambient", "music.tech", "media.autoBins", "clip.reframe", "layer.alignLeft", "layer.alignCenter", "layer.alignRight", "layer.alignTop", "layer.alignMiddle",
    "layer.alignBottom", "layer.distributeX", "layer.distributeY", "clip.connect", "lens.straighten", "lens.profile", "lens.save", "mask.ellipse", "mask.rectangle",
    "layout.fastCut", "frame.live", "clip.cutOut", "clip.sticker", "clip.textBehind", "clip.depth", "clip.dolly", "clip.screen", "clip.privacy", "clip.flight", "clip.introduce", "beat.ramp", "beat.pulse", "beat.shake", "grade.beforeAfter", "pipeline.show", "timeline.open", "timecode.show", "timeline.stack", "timeline.gapless", "timeline.toSource", "media.importSwitcher",
    "media.importSequence", "bin.new", "timeline.new", "title.picture", "title.attach", "title.attachUpright", "title.attachHidden", "title.detach", "title.watermark",
    "title.removeWatermark", "title.palette", "title.fonts", "title.spelling", "title.fromTable", "title.fromClips", "title.dataUpdate", "title.dataRelease",
    "template.publish", "template.save", "template.update", "template.export", "template.import", "media.listen", "media.transcode", "media.proxies", "media.proxyAttach",
    "media.proxyRemove", "media.renewSound", "media.ltc", "media.scenes", "media.sceneSubclips", "media.sceneTimeline", "media.bestFrames", "media.openObjects",
    "media.takes", "media.pairEyes", "transcript.create", "transcript.speakers", "transcript.save", "transcript.load", "transcript.allow", "media.subclip", "media.conform",
    "media.subclipLift", "timeline.fromMedia", "timeline.byName", "timeline.byTimecode", "timeline.handles", "timeline.settings", "timeline.import", "timeline.dolbyImport",
    "timeline.dolbySave", "timeline.turnover", "timeline.shotFolder", "color.trace", "color.traceApply", "deliverable.sdr", "deliverable.hdr", "deliverable.next",
    "deliverable.reset", "deliverable.remove", "conform.conflicts", "conform.resolve", "conform.lock", "conform.folder", "conform.bin", "conform.compare", "timeline.save",
    "bin.import", "bin.save", "bin.window", "reel.name", "reel.timecode", "reel.camera", "reel.duration", "subtitle.import", "subtitle.save", "subtitle.ofFile",
    "frame.saveSheet", "still.markers",
];
const ALL: [(Here, &[&str]); 5] = [(Here::Everywhere, EVERYWHERE), (Here::Coming, COMING), (Here::Photos, PHOTOS), (Here::Off, OFF), (Here::Film, FILM)];
/// What they are called on this page: as its menus and buttons have it.
const NAMES: [(&str, &str); 14] = [
    ("media.relink", "here.find"),
    ("lut.import", "here.looks"),
    ("media.import", "albums.import"),
    ("clip.removeAttributes", "shot.some"),
    ("object.pasteOnto", "shot.paste"),
    ("grade.auto", "photo.tone"),
    ("grade.fromPrev", "shot.before"),
    ("grade.group", "shot.join"),
    ("grade.ungroup", "shot.leave"),
    ("grade.collapse", "shot.own"),
    ("viewer.tiles", "here.beside"),
    ("viewer.key", "here.show_mask"),
    ("viewer.bypass", "here.hide_edits"),
    ("viewer.limits", "here.clipping"),
];
/// What a command is on the Photo page. None: nobody has sorted it (the interface's own, or what others add).
pub fn of(id: &str) -> Option<Here> {
    static OF: OnceLock<HashMap<&'static str, Here>> = OnceLock::new();
    OF.get_or_init(|| ALL.iter().flat_map(|(h, v)| v.iter().map(|id| (*id, *h))).collect()).get(id).copied()
}
/// How much sooner than others the palette offers a command on the Photo page while nothing is typed. None: not at all.
pub fn offered(ui: &Ui, id: &str) -> Option<i32> {
    let place = |v: &[&str]| 100 + v.iter().rev().position(|x| *x == id).map_or(0, |i| i as i32);
    match of(id) {
        Some(Here::Film) => None,
        Some(Here::Off) if ui.cmds.barred(id) => None,
        Some(Here::Photos) => Some(place(PHOTOS)),
        Some(Here::Coming) => Some(place(COMING)),
        _ => Some(0),
    }
}
/// Why something of film that is no command (a transition, a title) does nothing on the page that is open.
pub fn why_not(s: &Session) -> Option<String> {
    (s.page == Page::Photo).then(|| tr("here.film").to_string())
}
/// Once per frame, behind everything else that says what can be used.
pub fn update(s: &mut Session, ui: &mut Ui) {
    let here = s.page == Page::Photo && s.open;
    if std::mem::replace(ui.state::<bool>(Id::new("photo.keys")), here) && !here {
        ALL.iter().flat_map(|a| a.1).for_each(|id| ui.cmds.bar(id, None));
        NAMES.iter().for_each(|n| ui.cmds.set_label(n.0, None))
    }
    if !here {
        return;
    }
    // film that was playing stops, whoever began it: the photo in the viewer is the one that is chosen (G-13)
    for pb in [s.playback().clone(), s.app.engine.source.clone()] {
        if pb.is_playing() {
            pb.pause()
        }
    }
    // (those of a card that is looked at are gone through and get stars before there is an album)
    let (album, card) = (s.seq().is_some(), crate::photo_card::on(ui, s));
    let (film, none) = (tr("here.film").text, tr("here.none").text);
    for id in FILM {
        let other = meant(s, ui, id);
        ui.cmds.bar(id, Some(other.as_deref().unwrap_or(film)))
    }
    for id in OFF {
        let on = ui.cmds.is_on(id);
        ui.cmds.bar(id, (!on).then_some(film))
    }
    for id in PHOTOS {
        let there = album || card && (id.starts_with("step.") || id.starts_with("number."));
        ui.cmds.bar(id, (!there).then_some(none));
        if there && !album {
            ui.cmds.enable(id, Ok(()))
        }
    }
    // whoever repairs does not mean the photo
    let keeps = crate::photo_repair::keeps_the_photo(ui, s);
    crate::verbs::object::TAKES.iter().for_each(|id| ui.cmds.bar(id, keeps));
    // what moves a value moves it; a photo has no place in time that could be moved
    let photo = (s.sub.is_empty() || crate::photo_parts::is_whole(s)) && s.sel.iter().next().is_some_and(|o| o.kind() == crate::objects::Kind::Clip);
    let whole = photo && !ui.value_has_keys() && !ui.part_has_keys();
    EVERYWHERE.iter().filter(|id| id.starts_with("object.nudge")).for_each(|id| ui.cmds.bar(id, whole.then_some(film)));
    NAMES.iter().for_each(|n| ui.cmds.set_label(n.0, Some(tr(n.1).text)))
}
/// What means the photo also while a value of it is in use.
pub const OF_THE_PHOTO: [&str; 7] = ["object.reset", "object.enable", "object.copy", "object.duplicate", "object.paste", "object.pasteInsert", "object.pasteOnto"];
/// A slider of the photo was pulled last, or a number of it typed: that value is in use. Crop, reject, copy and paste mean the photo all the same, as whoever develops one and
/// then crops it, or puts its settings on the next one, means it; the value is taken back by its dot, and its menu has the rest.
pub fn value_in_use(s: &Session) -> bool {
    let a = match s.sub.lead.as_ref().or_else(|| s.sub.iter().last()) {
        Some(Obj::Param(a)) => a,
        _ => return false,
    };
    s.page == Page::Photo && s.seq().is_some_and(|q| q.album) && !a.starts_with("job:")
}
/// What is for the mask that is lit, also while a value of it is in use.
pub fn of_mask(s: &Session, id: &str) -> bool {
    matches!(id, "object.remove" | "object.removeClose" | "object.edit") && value_in_use(s) && s.mask_is_lit()
}
/// What a verb is for. The photo in the viewer is always chosen (ui-spec 4.9a): crop, reject and copy mean it wherever what was pressed last has nothing of its own for
/// that key, or only came along with the photo.
pub fn subjects(s: &Session, id: &str) -> Vec<Obj> {
    let v = s.subjects();
    if s.page != Page::Photo || !id.starts_with("object.") || !s.seq().is_some_and(|q| q.album) {
        return v;
    }
    let photo = matches!(id, "object.reset" | "object.enable" | "object.copy");
    // (with a mask chosen it is the mask that is switched off and copied)
    let mask = s.target_node().filter(|(k, n)| s.node(*k, *n).is_some_and(pn_commands::tools::photo_parts::is_mask));
    let in_use = OF_THE_PHOTO.contains(&id) && value_in_use(s);
    if let Some((k, n)) = mask.filter(|_| in_use && matches!(id, "object.enable" | "object.copy" | "object.duplicate")) {
        return vec![Obj::Node(k, n)];
    }
    // (and it goes and is named, whichever of its sliders was pulled last)
    if let Some((k, n)) = mask.filter(|_| of_mask(s, id)) {
        return vec![Obj::Node(k, n)];
    }
    let own = match v.first() {
        Some(Obj::Param(_)) if in_use => false,
        // (an album has a name, goes and is doubled)
        Some(Obj::Timeline(_) | Obj::Bin(_) | Obj::Project | Obj::App) => !photo && !matches!(id, "object.paste" | "object.pasteInsert" | "object.pasteOnto" | "object.label"),
        // (a repair goes and is switched off, and has nothing else)
        Some(Obj::Spot(..)) => matches!(id, "object.remove" | "object.removeClose" | "object.cut" | "object.enable"),
        _ if !photo => true,
        None | Some(Obj::Lut(_) | Obj::Preset(_) | Obj::Still(_)) => false,
        // (no key takes back at once what a mask does)
        Some(Obj::Node(k, n) | Obj::Window(k, n, _)) => id != "object.reset" || !s.node(*k, *n).is_some_and(pn_commands::tools::photo_parts::is_mask),
        Some(o) => !o.kind().is_part() || !s.follows(),
    };
    let photos = if own { vec![] } else { crate::photo_grid::meant(s) };
    if photos.is_empty() { v } else { photos.iter().map(|c| Obj::Clip(c.id)).collect() }
}
/// The reason of a key that does something else in the programs of photographers: what it does there, and the key that does it here.
fn meant(s: &Session, ui: &Ui, id: &str) -> Option<String> {
    s.seq()?;
    // (its own key, whichever the person gave it; what has none may be in the menu)
    let key = |c: &str| ui.cmds.shortcut(c).map(|k| k.label()).or_else(|| crate::photo_menu::OF.contains(&c).then(|| tr("here.menu").to_string()));
    let name = |c: &str| ui.cmds.label(c).trim_end_matches('…').to_string();
    let text = |k: &'static str| tr(k).to_string();
    let one = |what: String, c: &str| Some((what, key(c)?));
    let photo = || s.target_clip();
    let (what, key) = match id {
        "mark.extent" => one(text("here.reject"), "object.enable"),
        "trim.slide" => match photo() {
            Some(c) if c.enabled && !s.f.p.flags_seen(&c).is_empty() => one(name("flag.clear"), "flag.clear"),
            c => one(text(if c.is_some_and(|c| !c.enabled) { "here.take_back" } else { "here.reject" }), "object.enable"),
        },
        // (the number of its stars takes them off)
        "range.focus" => match photo().and_then(|c| s.f.p.media.get(&c.media).map(|m| m.rating)).unwrap_or(0) {
            n @ 1..=5 => one(text("here.no_stars"), &format!("number.{n}")),
            _ => Some((text("here.stars"), format!("{} – {}", key("number.1")?, key("number.5")?))),
        },
        "place.replace" | "trim.slip" => one(text("here.before_after"), "viewer.compare"),
        "still.grab" => one(text("photo.all"), "viewer.lightbox"),
        "toggle.snap" => one(text("here.beside"), "viewer.tiles"),
        "play.toggle" => one(text("here.actual"), "view.fit"),
        "go.source" => one(name("viewer.cinema"), "viewer.cinema"),
        "clip.speed" | "go.reveal" => one(name("media.show"), "media.show"),
        "frame.saveSheet" => one(name("photo.print"), "photo.print"),
        "step.backFine" => one(text("here.more"), "selection.extendPrev"),
        "step.forwardFine" => one(text("here.more"), "selection.extendNext"),
        "place.insert" => one(name("param.prev"), "param.prev"),
        "place.overwrite" => one(name("param.next"), "param.next"),
        "object.pasteInsert" => one(name("object.pasteOnto"), "object.pasteOnto"),
        _ if ["window.", "mask."].iter().any(|p| id.starts_with(p)) => Some((text("here.masks"), format!("+ {}", tr("part.new").text))),
        _ => None,
    }?;
    Some(trf("here.meant", &[("what", &what), ("key", &key)]))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A new command is sorted above: whether it is of photos or of film is decided once, by whoever makes it.
    #[test]
    fn every_command_is_sorted() {
        let mut seen: HashMap<&str, Here> = HashMap::new();
        for (h, v) in ALL {
            for id in v {
                assert!(crate::registry::CMDS.iter().any(|d| d.id == *id), "{id}: no such command");
                assert!(seen.insert(id, h).is_none(), "{id} is sorted twice")
            }
        }
        let left: Vec<&str> = crate::registry::CMDS.iter().map(|d| d.id).filter(|id| !seen.contains_key(id)).collect();
        assert!(left.is_empty(), "is it of film (then it does nothing on the Photo page) or of photos? photo_keys.rs has to say it: {left:?}");
        for (id, key) in NAMES {
            assert!(of(id).is_some_and(|h| h != Here::Film) && crate::strings::tables().iter().any(|t| t.iter().any(|e| e.0 == key)), "{id} {key}")
        }
    }
}
