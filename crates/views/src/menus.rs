//! Menu bar, application menu, panel menu, and the menus of objects that stand in the bars. All from the registry (G-69, G-72).
use crate::layout::COMMANDS;
use crate::objects::{Kind, Obj};
use crate::registry;
use crate::session::Session;
use crate::verbs;
use pn_ui::core::grammar;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::json;

/// What goes from one grade to others.
const RIPPLE: [&str; 4] = ["grade.ripple", "grade.rippleOffset", "grade.ripplePercent", "grade.appendNode"];
pub const STRINGS: &[Entry] = &[
    ("menu.app", "Pounce", "Pounce"),
    ("menu.file", "File", "文件"),
    ("menu.edit", "Edit", "编辑"),
    ("menu.mark", "Mark", "标记"),
    ("menu.clip", "Clip", "片段"),
    ("menu.timeline", "Timeline", "时间线"),
    ("menu.color", "Colour", "调色"),
    ("menu.audio", "Audio", "音频"),
    ("menu.play", "Playback", "播放"),
    ("menu.view", "View", "显示"),
    ("menu.window", "Window", "窗口"),
    ("menu.help", "Help", "帮助"),
    ("menu.recent", "Recent", "最近"),
    ("menu.quick", "Quick render as", "快速渲染为"),
    ("menu.reel", "View as one clip", "连续素材带"),
    ("menu.shared", "Work together", "协同工作"),
    ("menu.job_presets", "Render presets", "渲染预设"),
    ("menu.settings", "Presets of settings", "设置预设"),
    ("menu.plugins", "Plug-ins", "插件"),
    ("menu.macros", "Macros", "宏"),
    ("menu.recent_commands", "Used last", "最近使用"),
    ("menu.variants", "Variants", "变体"),
    ("menu.covers", "Covers", "封面"),
    ("menu.music", "Music", "配乐"),
    ("menu.at_once", "Made automatically", "自动制作"),
    ("menu.subtitles", "Subtitles", "字幕"),
    ("menu.photos", "Photos", "照片"),
    ("menu.deliver", "Check and deliver", "检查与交付"),
    ("menu.conform", "Conform", "套底"),
    ("menu.deliverables", "Deliverables", "交付版本"),
    ("menu.tracks", "Tracks", "轨道"),
    ("menu.marks", "Marks", "入出点与标记"),
    ("menu.analyse", "Analyse", "分析"),
    ("menu.proxies", "Proxies and transcoding", "代理与转码"),
    ("menu.together", "Sync and multicam", "同步与多机位"),
    ("menu.to_timeline", "New timeline from it", "新建时间线"),
    ("menu.no_recent", "No recent projects", "没有最近的项目"),
    ("menu.import", "Import", "导入"),
    ("menu.save_as", "Save", "存储"),
    ("menu.media", "Media items", "媒体"),
    ("menu.select", "Selection", "选择"),
    ("menu.nudge", "Nudge", "微移"),
    ("menu.cutting", "Editing", "剪辑"),
    ("menu.ends", "Transitions and fades", "转场与淡变"),
    ("menu.speed", "Speed", "速度"),
    ("menu.picture", "Picture", "画面"),
    ("menu.grade", "Grade", "调色"),
    ("reason.no_timeline_here", "The timeline is not on this page", "此页没有时间线"),
    ("menu.angles", "Cut to angle", "切到机位"),
    ("menu.numbers", "By number", "按数字"),
    ("menu.targets", "Target tracks", "目标轨道"),
    ("menu.favourites", "Apply favourite", "应用收藏"),
    ("menu.memories", "Store grade as favourite", "将调色存为收藏"),
    ("menu.printer", "Printer lights", "配光"),
    ("menu.channels", "RGB mixer", "RGB 混合器"),
    ("menu.windows", "Add window", "添加窗口"),
    ("menu.outlines", "Outline of an effect", "特效轮廓"),
    ("menu.ripple", "Ripple to others", "波及其他片段"),
    ("menu.interp", "Interpolation", "插值"),
    ("menu.tracking", "Tracking", "跟踪"),
    ("menu.go", "Go", "前往"),
    ("menu.place", "Place", "放置"),
    ("menu.picture_only", "Picture only", "仅画面"),
    ("menu.sound_only", "Sound only", "仅声音"),
    ("menu.trim", "Trim", "修剪"),
    ("menu.pages", "Pages", "页面"),
    ("menu.panels", "Panels", "面板"),
    ("menu.overlays", "Overlays", "叠层"),
    ("menu.channel", "Channel", "通道"),
    ("menu.scopes", "Scopes", "示波"),
    ("menu.toggles", "Toggles", "开关"),
    ("menu.angle_grid", "Angle grid", "机位网格"),
    ("menu.services", "Services", "服务"),
    ("menu.hide", "Hide Pounce", "隐藏 Pounce"),
    ("menu.hide_others", "Hide others", "隐藏其他"),
    ("menu.show_all", "Show all", "全部显示"),
    ("menu.quit", "Quit Pounce", "退出 Pounce"),
    ("menu.minimise", "Minimise", "最小化"),
    ("menu.zoom", "Zoom", "缩放"),
    ("menu.front", "Bring all to front", "前置全部窗口"),
];
/// A command that places only the picture, or only the sound, of a source.
fn one_kind(id: &str) -> bool {
    verbs::cut::PICTURE.contains(&id) || verbs::cut::SOUND.contains(&id)
}
/// The ways of placing the picture alone and the sound alone, behind the others.
fn placing(m: Menu, has: &dyn Fn(&str) -> bool) -> Menu {
    [(verbs::cut::PICTURE, "menu.picture_only"), (verbs::cut::SOUND, "menu.sound_only")].into_iter().fold(m, |m, (ids, name)| {
        let ids: Vec<&str> = ids.into_iter().filter(|i| has(i)).collect();
        if ids.is_empty() { m } else { m.sep().section(tr(name).text).cmds(&ids) }
    })
}
fn all(prefix: &str) -> Vec<&'static str> {
    // (not what this version holds back)
    registry::CMDS.iter().map(|d| d.id).filter(|i| i.starts_with(prefix) && crate::extensions::offered_cmd(i)).collect()
}
/// Names of the recent projects, as far as they stand in menus, and whether the file is gone.
pub fn recent(s: &Session) -> Vec<(String, bool)> {
    s.app.recent.list().iter().take(8).map(|r| (r.name.clone(), s.app.recent.gone(&r.path))).collect()
}
fn recent_items(v: &[(String, bool)]) -> Menu {
    let mut m = Menu::new();
    for (i, (n, gone)) in v.iter().enumerate() {
        m = m.item(&format!("recent.{i}"), n.as_str()).unavailable(gone.then(|| tr("start.missing").text));
    }
    if v.is_empty() {
        m = m.item("recent.none", tr("menu.no_recent").text).unavailable(Some(tr("menu.no_recent").text));
    }
    m
}
/// The menu bar. `recent`: the recent projects.
pub fn bar(recent: &[(String, bool)]) -> Vec<Menu> {
    let m = |k: &'static str| Menu::titled(tr(k));
    let sub = |k: &'static str| tr(k).text;
    // (not what this version holds back)
    let list = |ids: &[&str]| Menu::new().cmds(&ids.iter().copied().filter(|i| crate::extensions::offered_cmd(i)).collect::<Vec<_>>());
    let rec = recent_items(recent);
    let app = m("menu.app")
        .cmd("app.about")
        .sep()
        .cmds(&["app.settings", "app.language", "agent.panel", "agent.watch"])
        .sub(sub("chat.name"), list(&["assistant.ask", "assistant.point", "assistant.new", "assistant.stop", "assistant.undo"]))
        .cmds(&["connections.show", "capture.record", "capture.liveGrade"])
        .sub(sub("menu.macros"), list(&["macro.record", "macro.run1", "macro.run2", "macro.run3", "macro.run4", "macro.run5", "macro.run6", "macro.run7", "macro.run8", "macro.run9"]))
        .sub(sub("menu.plugins"), list(&["plugin.show", "plugin.install", "plugin.follow"]))
        .cmds(&all("extensions."))
        .sub(sub("menu.settings"), list(&["settings.preset", "settings.import", "settings.export", "settings.reset"]))
        .sep()
        .role(MenuRole::Services, sub("menu.services"))
        .sep()
        .role(MenuRole::Hide, sub("menu.hide"))
        .role(MenuRole::HideOthers, sub("menu.hide_others"))
        .role(MenuRole::ShowAll, sub("menu.show_all"))
        .sep()
        .role(MenuRole::Quit, sub("menu.quit"));
    let file = m("menu.file")
        .cmds(&["project.new", "project.open", "project.openBeside", "project.openReadOnly"])
        .sub(sub("menu.recent"), rec)
        .cmd("project.next")
        .sep()
        .cmds(&["project.save", "project.saveCopy", "project.revert", "project.versions", "project.archive", "project.along", "project.seal", "project.settings"])
        .sub(sub("menu.shared"), list(&["project.merge", "project.share", "project.refresh", "project.keepFromOthers", "project.cloud"]))
        .sep()
        .cmds(&["media.import", "media.photos", "media.importSwitcher", "photo.follow", "photo.tether", "media.ingest", "media.ingestCard", "media.ingestPresets", "media.verifyCopies"])
        .sub(sub("menu.import"), list(&["media.importSequence", "media.asOneClip", "timeline.import", "timeline.dolbyImport", "subtitle.import", "subtitle.ofFile", "transcript.load", "bin.import", "photo.fromLightroom", "photo.lightroomFolder", "media.importList", "media.watch", "lut.import", "lut.relink", "lut.convert", "space.import", "space.adopt", "space.keep", "ocio.config", "ocio.cg", "ocio.studio", "ocio.none", "grade.importCdl", "grade.importAmf"]))
        .sub(sub("menu.save_as"), list(&["timeline.save", "timeline.dolbySave", "timeline.turnover", "timeline.shotFolder", "subtitle.save", "transcript.save", "bin.save", "media.exportList", "grade.saveLut", "grade.saveLutLog", "grade.saveCdl", "grade.saveAmf", "frame.save", "frame.saveSheet", "frame.live", "still.markers", "photo.export"]))
        .sub(sub("menu.reel"), reel_items())
        .sub(
            sub("menu.media"),
            list(&[
                "media.relink",
                "media.transcode",
                "media.proxies",
                "media.proxyAttach",
                "media.proxyRemove",
                "media.syncSound",
                "media.detachSound",
                "media.renewSound",
                "media.ltc",
                "multicam.group",
                "media.scenes",
                "media.sceneSubclips",
                "media.sceneTimeline",
                "media.quality",
                "media.bestFrames",
                "media.look",
                "media.generate",
                "media.takes",
                "media.album",
                "media.pairEyes",
                "transcript.create",
                "transcript.speakers",
                "transcript.mark",
                "transcript.assemble",
                "transcript.alignScript",
                "transcript.allow",
                "media.conform",
                "media.subclip",
                "media.subclipLift",
                "media.autoBins",
                "media.rate",
                "media.folder",
                "media.refresh",
                "media.eject",
                "title.picture",
                "media.listen",
                "media.show",
            ]),
        )
        .sep()
        .cmd("job.quick")
        .sub(sub("menu.quick"), crate::render_presets::quick_items())
        .cmds(&[
            "job.add",
            "job.render",
            "job.renderAll",
            "job.cancel",
            "job.pause",
            "job.resume",
            "job.check",
            "job.copyLog",
            "job.upload",
            "job.key",
            "job.otherMacs",
            "job.removeDone",
        ])
        .sub(sub("menu.job_presets"), list(&["job.savePreset", "job.updatePreset", "job.editPreset", "job.removePreset", "job.restorePreset", "job.importPresets", "job.exportPreset"]))
        .sep()
        .cmds(&["tab.close", "project.close"])
        .sep()
        .cmds(&["photo.collage", "photo.tiles", "photo.gallery", "photo.document", "photo.cutout", "photo.privacy", "photo.print"]);
    let edit = m("menu.edit")
        .cmds(&["edit.undo", "edit.redo", "history.goTo"])
        .sep()
        .cmds(&["object.cut", "object.copy", "object.paste", "object.pasteInsert", "object.pasteOnto", "clip.removeAttributes", "object.duplicate"])
        .sep()
        .cmds(&[
            "object.remove",
            "object.removeClose",
            "object.enable",
            "object.solo",
            "solo.end",
            "way.clear",
            "object.reset",
            "object.edit",
            "field.again",
            "object.open",
            "menu.subject",
            "object.label",
            "object.note",
        ])
        .sub(sub("menu.flags"), list(&all("flag.")))
        .sub(sub("menu.roles"), list(&all("role.")))
        .sep()
        .cmds(&["object.why", "object.address"])
        .sep()
        .sub(sub("menu.select"), list(&all("selection.")))
        .sub(
            sub("menu.nudge"),
            list(&[
                "object.nudgeBack",
                "object.nudgeForward",
                "object.nudgeBackFine",
                "object.nudgeForwardFine",
                "object.nudgeBackStepped",
                "object.nudgeForwardStepped",
            ]),
        )
        .cmds(&["clip.byNumber", "param.next", "param.prev", "param.expression", "surface.learn"])
        .sep()
        .cmds(&["find.open"]);
    let mark = m("menu.mark")
        .cmds(&["mark.in", "mark.out", "mark.soundIn", "mark.soundOut", "mark.extent", "mark.clear"])
        .sep()
        .cmds(&["marker.add", "marker.addClip", "marker.next", "marker.prev"])
        .sep()
        .cmds(&["chapter.mark", "chapter.picture", "chapter.copy", "chapter.bar"])
        .sub(sub("menu.annotate"), list(&all("annotate.")))
        .sep()
        .cmds(&["keyframe.set", "keyframe.next", "keyframe.prev", "keyframe.rows", "keyframe.only"])
        .sub(
            sub("menu.interp"),
            list(&crate::verbs::keyframe::INTERP),
        )
        .cmds(&["keyframe.loop", "keyframe.pingPong", "keyframe.relative", "keyframe.reverse", "keyframe.separate", "keyframe.sheet"])
        .sep()
        .sub(sub("menu.go"), list(&all("go.")));
    let clip = m("menu.clip")
        .cmds(&["cut.split", "cut.splitAll", "cut.join", "cut.scenes", "cut.scenesHeld"])
        .sep()
        .sub(sub("menu.trim"), list(&all("trim.")))
        .sub(sub("menu.place"), placing(list(&all("place.").into_iter().filter(|i| !one_kind(i)).collect::<Vec<_>>()), &|_| true))
        .cmds(&["transition.add", "transition.addAll", "transition.toggle", "transition.alignStart", "transition.alignCenter", "transition.alignEnd", "transition.short", "transition.fit", "transition.trim", "transition.wipe", "transition.replaceAll", "transition.makeDefault", "fade.in", "fade.out"])
        .cmds(&["title.add", "subtitle.add"])
        .sub(sub("menu.titles"), list(&["title.attach", "title.attachUpright", "title.attachHidden", "title.detach", "title.watermark", "title.removeWatermark", "title.palette", "title.fonts", "title.spelling", "title.fromTable", "title.fromClips", "title.dataUpdate", "title.dataRelease", "template.publish", "template.save", "template.update", "template.export", "template.import"]))
        .sep()
        .cmds(&["clip.speed", "clip.fitFill", "clip.freeze", "clip.introduce", "clip.reverse", "beat.ramp", "beat.pulse", "beat.shake", "clip.swap", "clip.swapPrevious", "clip.link", "clip.stabilize", "clip.stabilizeRecorded", "clip.stabilizeFilm", "clip.unstabilize", "clip.splitLayers", "clip.alignEyes", "clip.flipH", "clip.flipV", "clip.privacy", "clip.flight", "clip.reframe", "clip.closeUp", "clip.cutOut", "clip.sticker", "clip.textBehind", "clip.depth", "clip.dolly", "clip.screen", "lens.straighten", "lens.profile", "lens.save", "mask.ellipse", "mask.rectangle", "mask.pen"])
        .sub(sub("menu.ramps"), list(&all("ramp.")))
        .sub(sub("menu.pan"), list(&all("pan.")))
        .sub(sub("menu.crop"), list(&all("crop.")))
        .sub(sub("menu.align"), list(&all("layer.")))
        .cmds(&["clip.connect"])
        .sub(sub("menu.pip"), list(&[all("pip."), all("collage.")].concat()))
        .sub(sub("menu.sound"), list(&all("sound.")))
        .sep()
        .cmds(&["clip.compound", "clip.compoundAnyway", "clip.decompose", "clip.multicam", "clip.align", "clip.renderInPlace", "clip.revertInPlace"])
        .sub(sub("menu.angles"), list(&all("angle.")))
        .sub(sub("menu.numbers"), list(&all("number.")))
        .cmds(&["multicam.voice", "multicam.follow", "multicam.ownGrade", "multicam.resync", "multicam.flatten", "multicam.splitGaps", "multicam.fromTimeline", "multicam.linkOriginals", "multicam.originals", "multicam.markReplay", "multicam.replays"])
        .sub(sub("menu.angle_grid"), list(&["multicam.gridAll", "multicam.grid2", "multicam.grid4", "multicam.grid9", "multicam.grid16", "multicam.grid25", "multicam.previousPage", "multicam.nextPage", "multicam.fullScreen"]))
        .sep()
        .cmds(&["take.next", "take.prev", "take.add", "take.finalise"]);
    let timeline = m("menu.timeline")
        .cmds(&["timeline.new", "timeline.fromMedia", "timeline.byName", "timeline.byTimecode", "timeline.handles", "timeline.open", "timeline.settings", "bin.new"])
        .sep()
        .cmds(&["assemble.judge", "variant.vertical", "variant.square", "variant.shorts", "variant.update"])
        .sub(sub("menu.covers"), list(&["cover.best", "cover.here", "cover.upright", "cover.mark"]))
        .sub(sub("menu.music"), list(&all("music.")))
        .cmds(&["script.film", "talk.finish", "punch.in", "accents.add", "spectrum.add"])
        .sep()
        .cmds(&["gap.close", "gap.closeAll", "gap.insert", "gap.mark", "gap.fill", "gap.fillSpeed", "range.pick", "range.focus", "range.split", "range.remove", "range.removeClose"])
        .sep()
        .cmds(&["track.add", "tracks.lowest", "tracks.compact", "tracks.byKind", "tracks.removeEmpty", "track.lock", "track.positionLock", "timeline.positionLock", "timeline.rippleMarkers", "track.sync", "track.autoSelect", "track.display", "track.lanes", "track.taller", "track.shorter"])
        .sub(sub("menu.targets"), list(&all("target.")))
        .sep()
        .sub(sub("menu.conform"), list(&["color.trace", "color.traceApply", "conform.conflicts", "conform.resolve", "conform.lock", "conform.folder", "conform.bin", "conform.compare"]))
        .sub(sub("menu.deliverables"), list(&all("deliverable.")))
        .sep()
        .cmds(&["subtitle.fromSpeech", "subtitle.fix", "subtitle.dub", "subtitle.split", "subtitle.merge", "subtitle.snap", "subtitle.snapSpeech", "subtitle.pull", "subtitle.push", "subtitle.link", "subtitle.unlink", "subtitle.toTitles", "subtitle.fromTitles", "subtitle.cues", "transcript.fillers", "transcript.pauses", "play.follow"]);
    let color = m("menu.color")
        .cmds(&["node.add", "node.addBefore", "node.addParallel", "node.addLayer", "node.addOutside", "node.extract", "node.swap", "node.compound", "node.decompose", "node.layerAdd", "node.compare", "node.key", "curve.key", "node.arrange", "fx.add"])
        .cmds(&["node.share", "node.unlink", "node.lock", "node.uses"])
        .cmd("window.add")
        .sub(sub("menu.windows"), list(&["window.circle", "window.rectangle", "window.polygon", "window.curve", "window.gradient", "window.person", "window.object", "window.depth", "window.sky", "window.pick", "window.paint", "window.erase", "window.clearPaint", "window.remake", "window.convert", "window.key"]))
        .sub(sub("menu.outlines"), list(&["outline.ellipse", "outline.rectangle", "outline.face", "outline.follow", "outline.invert", "outline.remove"]))
        .sub(sub("menu.tracking"), list(&["track.forward", "track.backward", "track.both", "track.stop", "track.features", "track.clear"]))
        .cmds(&["pick.color", "pick.white", "pick.grey", "pick.black"])
        .sub(sub("menu.printer"), list(&all("printer.")))
        .sub(sub("menu.channels"), list(&all("channels.")))
        .sep()
        .cmds(&["grade.auto", "grade.suggested", "grade.match", "grade.chart", "grade.chartShown", "grade.fromPrev", "grade.fromPrev2", "grade.beforeAfter"])
        .sub(sub("menu.ripple"), list(&RIPPLE))
        .sub(crate::photo_merge::sub().0, crate::photo_merge::menu())
        .cmds(&["photo.group", "photo.auto", "photo.camera", "photo.negative", "photo.denoise", "photo.enlarge", "photo.film", "photo.takeOver", "grade.group", "grade.ungroup", "grade.collapse", "grade.save"])
        .sub(sub("menu.favourites"), list(&all("favourite.")))
        .sub(sub("menu.memories"), list(&all("memory.")))
        .sep()
        .cmds(&["still.grab", "still.show", "still.next", "still.prev", "version.new", "version.next", "version.prev", "version.share", "version.unshare", "version.default"])
        .sep()
        .cmd("pipeline.show");
    let audio = m("menu.audio")
        .cmds(&["audio.record", "audio.recordCue", "audio.arm", "audio.monitorMute", "audio.unitWindow"])
        .sep()
        .cmds(&["audio.normalize", "audio.analyse", "audio.loudnessReset"])
        .sep()
        .cmds(&["audio.fieldAmbix", "audio.field514", "audio.field714", "audio.objects", "audio.bed714", "audio.bed222", "media.openObjects"])
        .sep()
        .cmds(&["audio.speak", "audio.sayAgain", "audio.changeVoice", "audio.consents"])
        .sep()
        .cmd("bus.add");
    let play = m("menu.play")
        .cmds(&[
            "play.toggle",
            "play.reverse",
            "play.stop",
            "play.return",
            "play.again",
            "play.shuttleBack",
            "play.shuttleForward",
            "play.half",
            "play.review",
            "play.slower",
            "play.faster",
            "play.around",
            "play.loopEdit",
            "play.inOut",
            "play.loop",
            "play.scrub",
        ])
        .cmd("timecode.show")
        .sep()
        .cmds(&["step.back", "step.forward", "step.backStepped", "step.forwardStepped", "step.backFine", "step.forwardFine"])
        .sep()
        .cmds(&["play.resolution", "play.check", "cache.mark", "cache.unmark", "cache.keep", "cache.letGo", "cache.clear"]);
    let view = m("menu.view")
        .sub(sub("menu.pages"), list(&all("page.")))
        .sub(sub("menu.panels"), list(&all("panel.")))
        .sub(
            sub("menu.toggles"),
            list(&[
                "toggle.snap",
                "toggle.linked",
                "toggle.keepSync",
                "toggle.skim",
                "toggle.proxy",
                "toggle.automation",
                "view.quickStrip",
                "timeline.stack",
                "timeline.gapless",
                "timeline.toSource",
                "view.verticalLayout",
                "toggle.autoKey",
                "viewer.beside",
                "viewer.compare",
                "viewer.wipe",
                "viewer.tiles",
                "viewer.nodes",
                "viewer.lightbox",
                "viewer.map",
                "viewer.bypass",
                "viewer.look",
                "viewer.leftEye",
                "viewer.rightEye",
                "viewer.sideBySide",
                "viewer.topBottom",
                "viewer.anaglyph",
                "viewer.bypassGrades",
                "viewer.bypassEffects",
                "viewer.bypassComps",
                "viewer.key",
                "viewer.node",
            ]),
        )
        .sub(
            sub("menu.overlays"),
            list(&[
                "viewer.safe",
                "viewer.annotations",
                "viewer.seen",
                "bin.window",
                "viewer.synced",
                "viewer.timecode",
                "toggle.gang",
                "toggle.paintOverlay",
                "viewer.rulers",
                "viewer.ownGuides",
                "viewer.rulerPercent",
                "guides.clear",
                "viewer.guides",
                "viewer.falseColor",
                "viewer.peaking",
                "viewer.zebra",
                "viewer.gamut",
                "viewer.proof",
                "viewer.limits",
                "viewer.controls",
                "viewer.data",
            ]),
        )
        .sub(sub("menu.channel"), list(&all("channel.")))
        .sub(sub("menu.scopes"), list(&all("scope.")))
        .sep()
        .cmds(&["view.fit", "view.subject", "view.actual", "view.zoomIn", "view.zoomOut"])
        .sep()
        .cmds(&["view.maximize", "viewer.cinema", "layout.fastCut", "workspace.save", "layout.reset"])
        .sep()
        .cmds(&["ui.larger", "ui.smaller", "pointer.keys", "pointer.menu"]);
    let window = m("menu.window")
        .role(MenuRole::Minimize, sub("menu.minimise"))
        .role(MenuRole::Zoom, sub("menu.zoom"))
        .cmds(&["window.fullscreen", "window.second", "viewer.feed", "display.calibrate"])
        .sep()
        .role(MenuRole::BringAllToFront, sub("menu.front"));
    let help = m("menu.help").cmds(&["app.help", "app.manual", "app.guide", "agent.replay", "app.palette", "app.shortcuts"]).sep().cmds(&["app.updates", "app.releasePage", "app.skipRelease"]).sep().cmds(&["app.notices", "app.diagnostics", "app.log"]);
    vec![app, file, edit, mark, clip, timeline, color, audio, play, view, window, help]
}
/// Commands in a menu and its submenus.
pub fn commands(m: &Menu, out: &mut Vec<String>) {
    for i in &m.items {
        if i.cmd {
            out.push(i.id.clone());
        }
        if let Some(s) = &i.sub {
            commands(s, out);
        }
    }
}
/// Menu of the mark in the top bar (4.2).
pub fn app_menu(s: &mut Session, ui: &mut Ui, o: &Response) {
    let recent = recent(s);
    // a right press opens it like a press
    let o = &Response { pressed: o.pressed || o.right_clicked, ..*o };
    let pick = ui.menu_button(o, || {
        let rec = recent_items(&recent);
        Menu::new()
            .cmds(&["project.new", "project.open"])
            .sub(tr("menu.recent").text, rec)
            .sep()
            .cmds(&["project.save", "project.saveCopy", "project.versions", "project.archive", "project.along", "project.close"])
            .sep()
            .cmds(&["app.settings", "app.help", "app.about"])
    });
    if let Some(p) = pick {
        ui.run(&p);
    }
}
/// All panels with checks and ⌥⌘1 to ⌥⌘9.
pub fn panels_menu(_s: &mut Session, ui: &mut Ui, o: &Response) {
    ui.menu_button(o, || {
        COMMANDS.iter().filter(|p| p.offered()).fold(Menu::new(), |m, p| m.cmd(p.command())).cmd("panel.assistant").sep().cmds(&["view.maximize", "layout.reset", "window.second", "viewer.feed"])
    });
}
/// Commands of a clip: the same list in the timeline, in Shots, in the Index and wherever else one is shown (G-24).
pub fn clip_items(ui: &Ui, s: &Session, id: pn_base::Id) -> Menu {
    let c = s.clip_ref(id).cloned();
    if let Some(c) = s.photo_of(id) {
        return crate::photo_menu::items(s, c);
    }
    let lane = crate::layout::shown(ui, s.page, crate::layout::PanelId::Timeline);
    let has = crate::kinds::offered(s, &Obj::Clip(id));
    // what this clip never has is left out
    let add = |m: Menu, ids: &[&str]| ids.iter().filter(|x| has.contains(x)).fold(m, |m, x| m.cmd(x));
    let list = |ids: &[&str]| add(Menu::new(), ids);
    let family = |m: Menu, title: &'static str, prefix: &str| {
        let ids: Vec<&str> = all(prefix).into_iter().filter(|x| has.contains(x)).collect();
        if ids.is_empty() { m } else { m.sep().section(tr(title).text).cmds(&ids) }
    };
    let cutting = list(&["cut.split", "trim.head", "trim.tail", "trim.headOpen", "trim.tailOpen", "trim.extend", "trim.extendRipple", "trim.extendOpen", "play.loopEdit", "clip.byNumber", "cut.join", "cut.scenes", "cut.scenesHeld"]);
    let cutting = add(cutting.sep(), &["place.replace", "place.replaceSync", "place.rippleOverwrite", "clip.swap", "clip.swapPrevious", "gap.close"]);
    let cutting = add(cutting.sep(), &["clip.compound", "clip.compoundAnyway", "clip.decompose", "clip.align", "clip.renderInPlace", "clip.revertInPlace", "media.conform", "conform.lock", "media.subclip", "clip.removeAttributes", "marker.addClip"]);
    let cutting = add(cutting.sep(), &["take.next", "take.prev", "take.finalise"]);
    let cutting = add(cutting.sep(), &["keyframe.rows"]);
    let ends = list(&["transition.add", "fade.in", "fade.out"]);
    let words = list(&["subtitle.split", "subtitle.merge", "subtitle.snap", "subtitle.snapSpeech", "subtitle.pull", "subtitle.push", "subtitle.link", "subtitle.unlink", "subtitle.toTitles", "subtitle.fromTitles", "subtitle.cues", "subtitle.ofFile"]);
    let speed = list(&["clip.speed", "clip.fitFill", "clip.freeze", "clip.introduce", "clip.reverse", "beat.ramp", "beat.pulse", "beat.shake"]);
    let speed = family(speed, "menu.ramps", "ramp.");
    let speed = match has.contains(&"clip.speed") {
        true => speed.sep().item("tl.speed_lane", tr("tl.speed_lane").text).icon("speed").unavailable((!lane).then(|| tr("reason.no_timeline_here").text)),
        false => speed,
    };
    let sound = add(list(&["sound.back", "sound.forward", "sound.slipBack", "sound.slipForward", "sound.headBack", "sound.headForward", "sound.tailBack", "sound.tailForward", "sound.frames"]).sep(), &["audio.normalize"]);
    // (a clip that was said from a text is said again; the voice of clips is changed in Voices)
    let sound = add(sound.sep(), &["audio.sayAgain", "audio.changeVoice"]);
    let picture = list(&["clip.stabilize", "clip.stabilizeRecorded", "clip.stabilizeFilm", "clip.unstabilize", "clip.splitLayers", "clip.alignEyes", "clip.flipH", "clip.flipV", "clip.privacy", "clip.flight", "clip.reframe", "clip.closeUp", "clip.cutOut", "clip.sticker", "clip.textBehind", "clip.depth", "clip.dolly", "clip.screen", "lens.straighten", "lens.profile", "lens.save", "mask.ellipse", "mask.rectangle", "mask.pen", "fx.add"]);
    let picture = family(family(family(picture, "menu.pan", "pan."), "menu.crop", "crop."), "menu.align", "layer.");
    let together = family(list(&all("pip.")), "menu.collage", "collage.");
    let grade = list(&["grade.fromPrev", "grade.fromPrev2", "grade.auto", "grade.suggested", "grade.match", "grade.chart", "grade.chartShown", "grade.beforeAfter"]);
    let grade = if RIPPLE.iter().any(|x| has.contains(x)) { add(grade.sep().section(tr("menu.ripple").text), &RIPPLE) } else { grade };
    let grade = add(grade.sep(), &["grade.group", "grade.ungroup", "grade.collapse", "still.grab", "deliverable.reset"]);
    let grade = add(grade.sep(), &["grade.save", "grade.saveLut", "grade.saveLutLog", "grade.saveCdl", "grade.saveAmf", "grade.importCdl", "grade.importAmf"]);
    let grade = add(grade.sep(), &["pipeline.show"]);
    let mut versions = add(list(&["version.new", "version.next", "version.prev"]).sep(), &["version.share", "version.unshare", "version.default"]);
    let mut angles = Menu::new();
    if let Some(c) = &c {
        let v = pn_commands::tools::color::versions_of(&s.f.p, c);
        if v.len() > 1 || v.iter().any(|v| v.shared) {
            versions = versions.sep();
            for (k, v) in v.iter().enumerate() {
                versions = versions.item(&format!("version.{k}"), crate::gallery::version_name(&v.name, k)).checked(v.current);
                if v.shared {
                    versions = versions.icon("link");
                }
            }
        }
        if c.kind == pn_model::ClipKind::Multicam {
            for (i, t) in s.f.p.seq(c.sequence).iter().flat_map(|q| q.video.iter().enumerate()) {
                let n = if t.name.is_empty() { (i + 1).to_string() } else { format!("{} {}", i + 1, t.name) };
                angles = angles.item(&format!("tl.angle.{i}"), n).checked(c.angle as usize == i);
            }
            angles = add(angles.sep(), &["multicam.voice", "multicam.follow", "multicam.ownGrade", "multicam.resync", "multicam.flatten"]);
            angles = add(angles.sep(), &["multicam.previousPage", "multicam.nextPage", "multicam.fullScreen"]);
        }
    }
    let name = |k: &'static str| format!("{}##{k}", tr(k).text);
    let parts = [
        (name("menu.cutting"), cutting),
        (name("menu.ends"), ends),
        (name("menu.subtitles"), words),
        (name("menu.speed"), speed),
        (name("menu.picture"), picture),
        (name("menu.pip"), together),
        (name("menu.sound"), sound),
        (name("menu.grade"), grade),
        (format!("{}##versions", Kind::Version.name()), versions),
        (format!("{}##angles", tr("tl.angle").text), angles),
    ];
    let mut m = Menu::new();
    for (name, part) in parts {
        if part.items.iter().any(|i| i.kind == MenuKind::Item) {
            m = m.sub(name, part)
        }
    }
    add(m.sep(), &["clip.link", "clip.connect", "go.source", "go.reveal"])
        .sep()
        .sub(format!("{}##label", ui.cmds.label("object.label")), Menu::new().labels())
        .sub(format!("{}##flags", tr("menu.flags_roles").text), add(all("flag.").into_iter().fold(Menu::new(), |m, i| m.cmd(i)).sep(), &all("role.")))
        .cmd("object.note")
}
/// A bin as one continuous clip, in its orders.
pub fn reel_items() -> Menu {
    Menu::new().cmds(&["reel.name", "reel.timecode", "reel.camera", "reel.duration"])
}
/// Commands of a marker.
pub fn marker_items(ui: &Ui) -> Menu {
    Menu::new().sub(format!("{}##label", ui.cmds.label("object.label")), Menu::new().labels()).cmd("object.note").sep().cmds(&["chapter.mark", "chapter.picture"]).sep().cmds(&["annotate.arrow", "annotate.line", "annotate.ellipse", "annotate.rectangle", "annotate.stroke", "annotate.clear"]).sep().cmds(&["marker.next", "marker.prev"])
}
#[cfg(debug_assertions)]
thread_local! { static MADE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) } }
/// How many menus of a timeline this thread has made; counted in debug builds only, for tests of cost (it is made while it is open, not in every frame).
#[cfg(debug_assertions)]
pub fn timeline_menus() -> u64 {
    MADE.with(|n| n.get())
}
/// Commands of the timeline that is open: on its ruler, its name and wherever else it stands.
pub fn timeline_items(s: &Session, id: pn_base::Id) -> Menu {
    #[cfg(debug_assertions)]
    MADE.with(|n| n.set(n.get() + 1));
    let has = crate::kinds::offered(s, &Obj::Timeline(id));
    if has.is_empty() {
        return Menu::new();
    }
    // (an album, on the page that shows it: nothing of film)
    if s.page == crate::session::Page::Photo {
        return Menu::new().cmds(&["photo.group", "photo.auto", "photo.export", "photo.collage", "photo.tiles", "photo.gallery", "photo.document", "photo.cutout", "photo.privacy", "photo.print"]);
    }
    let sub = |k: &'static str, ids: &[&str]| (format!("{}##{k}", tr(k).text), Menu::new().cmds(ids));
    let mut m = Menu::new().cmds(&["timeline.settings", "timeline.save", "timeline.new", "tab.close", "timeline.stack", "timeline.gapless", "timeline.toSource"]).sep();
    for (name, part) in [
        sub("menu.at_once", &["script.film", "talk.finish", "punch.in", "accents.add", "spectrum.add", "chapter.bar"]),
        sub("menu.marks", &["mark.in", "mark.out", "mark.extent", "mark.clear", "marker.add", "marker.next", "marker.prev"]),
        sub("menu.tracks", &["track.add", "tracks.lowest", "tracks.compact", "tracks.byKind", "tracks.removeEmpty", "timeline.positionLock", "timeline.rippleMarkers", "track.taller", "track.shorter", "play.follow"]),
        sub("menu.subtitles", &["subtitle.fromSpeech", "subtitle.fix", "subtitle.dub", "subtitle.import", "subtitle.save", "transcript.save", "transcript.fillers", "transcript.pauses"]),
        sub("menu.variants", &["variant.vertical", "variant.square", "variant.shorts", "variant.update", "assemble.judge"]),
        sub("menu.covers", &["cover.best", "cover.here", "cover.upright", "cover.mark"]),
        sub("menu.music", &["music.lofi", "music.piano", "music.upbeat", "music.travel", "music.cinematic", "music.ambient", "music.tech"]),
        sub("menu.titles", &["title.watermark", "title.removeWatermark", "title.palette", "title.fromTable", "title.spelling"]),
        sub("menu.deliverables", &["deliverable.sdr", "deliverable.hdr", "deliverable.next", "deliverable.remove"]),
        sub("menu.conform", &["color.trace", "color.traceApply", "conform.conflicts", "conform.resolve", "conform.folder", "conform.bin", "conform.compare"]),
        sub("menu.photos", &["photo.group", "photo.auto", "photo.export", "photo.collage", "photo.tiles", "photo.gallery", "photo.document", "photo.cutout", "photo.privacy", "photo.print"]),
        sub("menu.deliver", &["job.quick", "job.add", "timeline.handles", "timeline.turnover", "timeline.shotFolder", "timeline.dolbyImport", "timeline.dolbySave", "chapter.copy", "frame.saveSheet", "frame.live", "still.markers", "cache.mark", "cache.unmark", "cache.keep", "cache.letGo", "audio.analyse", "audio.loudnessReset", "audio.fieldAmbix", "audio.field514", "audio.field714", "audio.objects"]),
    ] {
        m = m.sub(name, part)
    }
    m
}
/// Commands of a media item; `rate`, `bins`: what the browser has for it.
pub fn media_items(ui: &Ui, s: &Session, id: pn_base::Id, rate: Menu, bins: Menu) -> Menu {
    let has = crate::kinds::offered(s, &Obj::Media(id));
    let list = |ids: &[&str]| ids.iter().filter(|x| has.contains(x)).fold(Menu::new(), |m, x| m.cmd(x));
    let name = |k: &'static str| format!("{}##{k}", tr(k).text);
    Menu::new()
        .sub(format!("{}##media.rate", ui.cmds.label("media.rate")), rate)
        .sub(format!("{}##move", tr("browser.move")), bins)
        .sub(format!("{}##label", ui.cmds.label("object.label")), Menu::new().labels())
        .sub(format!("{}##flags", tr("menu.flags").text), all("flag.").into_iter().fold(Menu::new(), |m, i| m.cmd(i)))
        .sep()
        .sub(name("menu.place"), placing(list(&["place.insert", "place.overwrite", "place.append", "place.onTop"]), &|i| has.contains(&i)))
        .sub(name("menu.to_timeline"), list(&["timeline.fromMedia", "timeline.byName", "timeline.byTimecode", "media.openObjects"]))
        .cmds(&["media.conform", "media.subclip", "media.subclipLift"].into_iter().filter(|x| has.contains(x)).collect::<Vec<_>>())
        .sub(name("menu.analyse"), list(&["media.scenes", "media.sceneSubclips", "media.sceneTimeline", "media.quality", "media.bestFrames", "media.look", "media.takes", "media.album", "media.pairEyes", "transcript.create", "transcript.speakers", "transcript.save", "transcript.load", "subtitle.ofFile", "media.renewSound", "media.ltc"]))
        .sub(name("menu.proxies"), list(&["media.proxies", "media.proxyAttach", "media.proxyRemove", "media.transcode"]))
        .sub(name("menu.together"), list(&["clip.multicam", "multicam.group", "media.syncSound", "media.detachSound", "take.add"]))
        .sep()
        .cmds(&["title.picture", "media.listen", "media.relink", "media.exportList", "media.show"].into_iter().filter(|x| has.contains(x)).collect::<Vec<_>>())
}
/// What was chosen in `clip_items`, as far as it is no command.
pub fn clip_choice(s: &mut Session, ui: &mut Ui, id: pn_base::Id, choice: &str) -> bool {
    let o = Obj::Clip(id);
    if let Some(c) = s.photo_of(id).cloned()
        && crate::photo_menu::choice(s, ui, &c, choice)
    {
        ui.relayout();
        return true;
    }
    if let Some(l) = choice.strip_prefix("label.") {
        verbs::object::label(s, ui, Some(&o), l);
    } else if let Some(k) = choice.strip_prefix("version.").and_then(|k| k.parse::<usize>().ok()) {
        let label = format!("{} · {}", Kind::Version.name(), s.name(&o));
        let a = crate::gallery::version_call(s, id, k as u32, json!({"op": "select", "clips": [s.addr(&o)], "label": label}));
        s.run(ui, "grade_version", a);
    } else if let Some(n) = choice.strip_prefix("tl.angle.").and_then(|n| n.parse::<u32>().ok()) {
        let label = format!("{} {} · {}", tr("tl.angle").text, n + 1, s.name(&o));
        s.run(ui, "compound", json!({"op": "switch", "clip": s.addr(&o), "angle": n, "cut": false, "label": label}));
    } else if choice == "tl.speed_lane" {
        ui.post(crate::timeline::SpeedLane(id));
    } else {
        return false;
    }
    ui.relayout();
    true
}
/// Why a verb does not apply to what is selected.
pub fn verb_reasons(ui: &Ui) -> impl Fn(&str) -> Result<(), String> + use<> {
    let v: std::collections::HashMap<String, String> =
        grammar::VERBS.iter().filter_map(|v| ui.cmds.reason(v).map(|r| (v.to_string(), r.to_string()))).collect();
    move |id| v.get(id).map_or(Ok(()), |r| Err(r.clone()))
}
/// Menu of an object that stands in a bar (G-24): verbs with the reason when one does not apply, commands of its kind, why, address, palette.
pub fn object_menu(s: &mut Session, ui: &mut Ui, resp: &Response, o: &Obj, extra: Menu) {
    object_menu_at(s, ui, resp.id.child("menu"), resp.right_clicked, o, extra)
}
/// The same where the press is known by other means: `open` in the frame of the press.
pub fn object_menu_at(s: &mut Session, ui: &mut Ui, id: Id, open: bool, o: &Obj, extra: Menu) {
    if open {
        ui.open_context_menu(id);
    }
    if !ui.popup_open(id) {
        return;
    }
    let (kind, name, addr) = (o.kind(), s.name(o), s.addr(o));
    let fits = |v: &str| match kind {
        Kind::Project => v == "object.edit",
        Kind::Timeline => matches!(v, "object.edit" | "object.remove" | "object.removeClose" | "object.duplicate"),
        _ => true,
    };
    let not = format!("{} {}", tr("reason.not_for").text, kind.name());
    let m = crate::kinds::menu(ui, s, o, &name, &addr, &|v| if fits(v) { Ok(()) } else { Err(not.clone()) }, extra);
    if let Some(v) = ui.context_menu_at(id, || m) {
        ui.run(&v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_command_is_in_the_menu_bar_once() {
        let mut v = vec![];
        for m in bar(&[]) {
            commands(&m, &mut v);
        }
        // (but what this version holds back, which is in no menu)
        let mut missing: Vec<&str> = registry::CMDS.iter().map(|d| d.id).filter(|i| !v.iter().any(|x| x == i) && crate::extensions::offered_cmd(i)).collect();
        missing.sort();
        assert_eq!(missing, Vec::<&str>::new());
        let mut twice = v.clone();
        twice.sort();
        let n = twice.len();
        twice.dedup();
        assert_eq!(n, twice.len(), "a command stands in one place");
        for i in &v {
            assert!(registry::CMDS.iter().any(|d| d.id == i), "{i} is not a command");
        }
    }
}
