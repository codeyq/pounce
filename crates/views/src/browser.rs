//! Browser panel (4.5, 4.6 ED1, C-21 to C-23, C-53): one panel with views on locations, files, the pool, presets, looks and the index. All views
//! show the one selection; everything they change is a command.
pub mod apply;
pub mod card;
pub mod catalog;
pub mod colour;
pub mod columns;
pub mod files;
pub mod find;
pub mod comments;
pub mod tracks;
pub mod versus;
pub mod index;
pub mod library;
pub mod lines;
pub mod marker_cells;
pub mod locations;
pub mod looks;
pub mod menus;
pub mod pool;
pub mod preset_files;
pub mod previews;
pub mod transcript;
pub mod sounds;
mod relink_row;

use crate::objects::Obj;
use crate::session::Session;
use pn_base::perf;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use std::cell::RefCell;
use std::path::PathBuf;

/// Which part of the browser a dock shows.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum View {
    Locations,
    Files,
    Pool,
    /// All views as tabs.
    All,
    /// Albums of photos, and looks.
    Photos,
}
/// Posted by a panel that deals with dragged Finder files itself, so that the window does not import them too.
pub struct FilesTaken;
pub fn take_files(ui: &mut Ui) {
    ui.post(FilesTaken);
}
/// Tabs of the Edit page in their order (4.6 ED1).
const TABS: [(&str, &str, &str); 9] = [
    ("pool", "panel.pool", "grid_view"),
    ("effects", "browser.effects", "fx"),
    ("transitions", "browser.transitions", "transition"),
    ("titles", "browser.titles", "title"),
    ("generators", "browser.generators", "generator"),
    ("looks", "browser.looks", "lut"),
    ("index", "browser.index", "list_view"),
    ("transcript", "browser.transcript", "subtitle"),
    ("sounds", "sounds.title", "music"),
];
/// What a tab is called.
pub fn tab_title(key: &str) -> &'static str {
    TABS.iter().find(|t| t.0 == key).map_or("", |t| tr(t.1).text)
}
/// Ask the browser to show a tab ("pool", "looks", …).
pub struct ShowTab(pub &'static str);
/// Look for something in a list of the browser: its tab, and what is typed into its field.
pub struct Find(pub &'static str, pub String);
#[derive(Default)]
pub struct Browser {
    cat: catalog::Catalog,
    pool: pool::Pool,
    /// Bins in windows of their own.
    bins: std::collections::HashMap<pn_base::Id, pool::Pool>,
    files: files::Files,
    locations: locations::Locations,
    library: library::Library,
    looks: looks::Looks,
    index: index::Index,
    transcript: transcript::Transcripts,
    sounds: sounds::Sounds,
    previews: previews::Previews,
    tab: usize,
    loaded: bool,
    /// Place chosen in the locations.
    go: Option<PathBuf>,
}
impl Browser {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, view: View) {
        let _p = perf::scope("ui.browser");
        self.cat.update(s, &ui.waker());
        match view {
            View::Locations => {
                let Browser { locations, go, .. } = self;
                let ask = s.media.ask();
                Panel::new("locations", tr("panel.locations")).tools(|ui| add_place(ui, &ask)).show(ui, area, |ui| {
                    let r = ui.area();
                    locations.ui(ui, s, r, go);
                });
                if s.media.asked() {
                    crate::verbs::media::ask_favourite(s, ui);
                }
            }
            View::Files => {
                let go = self.go.take();
                self.files.ui(ui, s, &self.cat, area, go);
            }
            View::Pool => {
                let cell = RefCell::new(std::mem::take(&mut self.pool.tools));
                let p = s.media.importing.as_ref().map(|t| t.fraction().unwrap_or(0.0));
                let narrow = area.w < 640.0;
                let Browser { pool, cat, .. } = self;
                let field = RefCell::new(pool.field);
                let title = tr("panel.pool");
                Panel::new("pool", title).progress(p).tools(|ui| pool::Pool::controls(ui, &cell, &field, narrow)).show(ui, area, |ui| {
                    pool.tools = cell.take();
                    pool.field = field.take();
                    let r = ui.area();
                    pool.ui(ui, s, cat, r, true);
                });
                library::find_command(ui, area, self.pool.field);
            }
            View::All => self.all(ui, s, area),
            View::Photos => {
                const KEPT: &str = "browser/photos";
                let items = [Choice::new("albums", tr("photo.albums").text).icon("gallery"), Choice::new("looks", tr("browser.looks").text).icon("lut")];
                let was = (ui.persist.get(KEPT) == Some("looks")) as usize;
                let mut tab = was;
                let Browser { looks, previews, .. } = self;
                let mut card = None;
                Panel::new("browser", tr("photo.albums")).tabs(&items, &mut tab).show(ui, area, |ui| {
                    let r = ui.area();
                    match was {
                        0 => card = ui.scope("albums", |ui| crate::photo_albums::ui(ui, s, r)),
                        _ => ui.scope("looks", |ui| looks.ui(ui, s, previews, r)),
                    }
                });
                // the photos of a card are looked at where those of albums are
                if let Some(c) = card {
                    crate::photo_card::open(ui, s, c)
                }
                if tab != was {
                    ui.persist.set(KEPT, items[tab].key);
                    ui.relayout()
                }
            }
        }
    }
    fn all(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        if !self.loaded {
            self.loaded = true;
            let t = ui.persist.get("browser/tab").unwrap_or("");
            self.tab = TABS.iter().position(|x| x.0 == t).unwrap_or(0);
        }
        for t in ui.drain::<ShowTab>() {
            self.tab = TABS.iter().position(|x| x.0 == t.0).unwrap_or(self.tab);
        }
        for f in ui.drain::<Find>() {
            self.tab = TABS.iter().position(|x| x.0 == f.0).unwrap_or(self.tab);
            self.library.find(f.0, f.1)
        }
        if !ui.drain::<crate::gallery::ShowStills>().is_empty() {
            self.tab = TABS.iter().position(|x| x.0 == "looks").unwrap_or(self.tab);
            self.looks.show_stills(ui);
        }
        // a bin or item to show is shown in the pool
        let shown = ui.drain::<pool::Reveal>();
        if !shown.is_empty() {
            self.tab = 0;
            for r in shown {
                ui.post(r);
            }
        }
        let opened = ui.drain::<pool::OpenBin>();
        if !opened.is_empty() {
            self.tab = 0;
            for r in opened {
                ui.post(r);
            }
        }
        // "Add effect" brings the list of effects
        if ui.over(area) && ui.command("fx.add") {
            self.tab = 1;
        }
        let items: Vec<Choice> = TABS.iter().map(|(k, n, i)| Choice::new(k, tr(n).text).icon(i)).collect();
        let mut tab = self.tab;
        let p = s.media.importing.as_ref().map(|t| t.fraction().unwrap_or(0.0));
        let Browser { cat, pool, library, looks, index, transcript, sounds, previews, .. } = self;
        let now = tab;
        Panel::new("browser", tr("panel.browser")).tabs(&items, &mut tab).progress(p).show(ui, area, |ui| {
            let r = ui.area();
            ui.scope(TABS[now].0, |ui| match now {
                0 => {
                    pool.ui(ui, s, cat, r, false);
                    library::find_command(ui, area, pool.field);
                }
                1..=4 => library.ui(ui, s, previews, r, library::ALL[now - 1]),
                5 => looks.ui(ui, s, previews, r),
                6 => index.ui(ui, s, r),
                7 => transcript.ui(ui, s, r),
                _ => sounds.ui(ui, s, r),
            });
        });
        if tab != self.tab {
            self.tab = tab;
            ui.persist.set("browser/tab", TABS[tab].0);
            ui.relayout();
        }
    }
    /// A bin in a window of its own.
    pub fn bin(&mut self, ui: &mut Ui, s: &mut Session, bin: pn_base::Id) {
        self.cat.update(s, &ui.waker());
        let area = ui.screen();
        ui.draw.rect(area, ui.theme.bg_app);
        let project = s.f.p.uuid.clone();
        self.bins.entry(bin).or_insert_with(|| pool::Pool::of(bin, &project)).window(ui, s, &self.cat, area);
    }
    /// Those that are no window any more are forgotten; how they are looked at is kept.
    pub fn bins_of(&mut self, open: &[pn_base::Id]) {
        if self.bins.len() > open.len() {
            self.bins.retain(|b, _| open.contains(b))
        }
    }
    /// Objects in the shown bin in their order, for tests.
    pub fn pool_list(&self) -> Vec<Obj> {
        self.pool.shown()
    }
}
/// A search or filter that finds nothing, with the way out of it (7.7).
pub fn no_match(ui: &mut Ui, r: Rect, search: &mut String) {
    EmptyState { icon: "search", text: tr("browser.no_match").text, hint: "", cmds: &[] }.show(ui, r);
    if no_match_pressed(ui, r) {
        search.clear();
    }
}
fn no_match_pressed(ui: &mut Ui, r: Rect) -> bool {
    let text = tr("browser.filter_clear").text;
    let w = (ui.draw.text.width(text, T11.weight(500)) + 24.0).ceil().max(56.0);
    let b = rect((r.cx() - w * 0.5).round(), (r.cy() + 26.0).round(), w, 22.0);
    let o = Button::new(text).key("clear-search").at(b).show(ui);
    if o.clicked {
        ui.relayout();
    }
    o.clicked
}
fn add_place(ui: &mut Ui, ask: &std::cell::Cell<bool>) {
    if IconButton::new("plus", tr("browser.place_hint")).show(ui).clicked {
        ask.set(true);
    }
}
pub const STRINGS: &[Entry] = &[
    ("browser.effects", "Effects", "特效"),
    ("browser.transitions", "Transitions", "转场"),
    ("browser.titles", "Titles", "标题"),
    ("browser.generators", "Generators", "生成器"),
    ("browser.generator", "Generator", "生成器"),
    ("browser.looks", "Looks", "风格"),
    ("browser.index", "Index", "索引"),
    ("browser.transcript", "Transcript", "文本"),
    ("browser.no_camera", "Unknown camera", "未知摄影机"),
    ("browser.main_bin", "Master", "主箱"),
    ("browser.smart", "Smart bins", "智能素材箱"),
    ("browser.all_media", "All media", "全部媒体"),
    ("browser.unused", "Unused", "未使用"),
    ("browser.offline", "Offline", "离线"),
    ("browser.rejected", "Rejected", "已弃用"),
    ("browser.unsure", "Input colour space uncertain", "输入色彩空间不确定"),
    ("browser.cameras", "Cameras", "摄影机"),
    ("browser.timelines", "Timelines", "时间线"),
    ("browser.trash", "Trash", "废纸篓"),
    ("browser.source", "Source", "源"),
    ("browser.colour_of", "Colour", "色彩"),
    ("browser.sort", "Sort", "排序"),
    ("browser.filter", "Filter", "筛选"),
    ("browser.descending", "Descending", "降序"),
    ("browser.table", "Table", "表格"),
    ("browser.grid", "Grid", "网格"),
    ("browser.strip", "Strips", "胶片条"),
    ("browser.card_size", "Card size", "卡片大小"),
    ("browser.n_offline", "{n} clips offline", "{n} 个素材离线"),
    ("browser.n_clips", "{n} clips", "{n} 个片段"),
    ("browser.n_items", "{n} items", "{n} 项"),
    ("browser.n_files", "{n} files", "{n} 个文件"),
    ("browser.lapse", "{name} and {n} pictures at equal intervals came as one clip", "{name} 等 {n} 张等间隔照片已作为一个片段导入"),
    ("browser.alike", "{n} numbered stills from {name} on came one by one", "从 {name} 起的 {n} 张编号图片已逐张导入"),
    ("browser.as_one", "Import as one clip", "导入为一个片段"),
    ("browser.as_sequence", "Numbered pictures as one clip", "编号图片作为一个片段"),
    ("browser.n_scenes", "{n} scenes", "{n} 个场景"),
    ("browser.show", "Show", "显示"),
    ("browser.no_match", "No matches", "没有匹配项"),
    ("browser.no_media", "No media yet · drop files or press ⌘I", "还没有素材 · 拖入文件或按 ⌘I"),
    ("browser.empty_bin", "This bin is empty", "素材箱为空"),
    ("browser.no_cameras", "No camera footage", "没有摄影机素材"),
    ("browser.none_offline", "All media is online", "所有媒体均在线"),
    ("browser.nothing_found", "No files found", "没有找到文件"),
    ("browser.relink_found", "Relink found ({n})", "重新链接已找到的 ({n})"),
    ("browser.searching", "Searching files", "正在查找文件"),
    ("browser.use", "Use", "使用"),
    ("browser.import_n", "Import {n} → {bin}", "导入 {n} 项 → {bin}"),
    ("browser.move_n", "Move {n} → {bin}", "移动 {n} 项 → {bin}"),
    ("browser.move", "Move to bin", "移到素材箱"),
    ("browser.new_bin", "New bin", "新建素材箱"),
    ("browser.new_smart", "New smart bin", "新建智能素材箱"),
    ("browser.empty_trash", "Empty Trash", "清空废纸篓"),
    ("browser.adding", "Adding transcoded media", "正在加入转码文件"),
    ("browser.unrated", "Not rated", "未评分"),
    ("browser.reject", "Reject", "弃用"),
    ("browser.favourites", "Favourites", "收藏"),
    ("browser.no_favourites", "No favourites", "没有收藏位置"),
    ("browser.place_hint", "Add a folder to favourites", "添加收藏文件夹"),
    ("browser.place_add", "Add to favourites", "添加到收藏"),
    ("browser.place_remove", "Remove from favourites", "移出收藏"),
    ("browser.add", "Add", "添加"),
    ("browser.volumes", "Volumes", "卷"),
    ("browser.network", "Network", "网络"),
    ("browser.path", "/path/to/folder", "/路径/文件夹"),
    ("browser.choose_place", "Choose a location", "请选择存储位置"),
    ("browser.reading", "Reading", "正在读取"),
    ("browser.n_unreadable", "{n} could not be read: {name} ({why})", "{n} 项无法读取：{name}（{why}）"),
    ("browser.copied_proven", "{n} files copied, every copy read back from the disk and equal", "已拷贝 {n} 个文件，全部从磁盘读回并核对一致"),
    ("browser.copied_unproven", "{n} files copied, not proven: {why}", "已拷贝 {n} 个文件，但未能证实：{why}"),
    ("browser.not_verified", "checksums are off", "未开启校验"),
    ("browser.other_content", "Same name, another recording", "同名但内容不同"),
    ("browser.same_content", "Same content", "内容相同"),
    ("browser.same_size", "Same name and size", "名称与大小相同"),
    ("browser.was", "Was at", "原位置"),
    ("browser.listen", "Listen", "试听"),
    ("browser.listen_stop", "Stop listening", "停止试听"),
    ("browser.listen_from", "Listen from here", "从此处试听"),
    ("browser.same_timecode", "Same timecode and length, another file", "时间码与时长相同，文件不同"),
    ("browser.same_name", "Only the name agrees", "仅名称相同"),
    ("browser.linked_other", "{name} is another recording: {what}", "{name} 是另一段录制：{what}"),
    ("browser.waiting", "Waiting for another copy into the same folder", "正在等待同一文件夹的另一个拷贝"),
    ("browser.unreadable", "This folder cannot be read", "无法读取此文件夹"),
    ("browser.no_files", "No media files here", "这里没有媒体文件"),
    ("browser.card", "{system} · {n} clips", "{system} · {n} 个片段"),
    ("browser.deep", "With subfolders", "包含子文件夹"),
    ("browser.kind_all", "All kinds", "全部类型"),
    ("browser.kind_video", "Video", "视频"),
    ("browser.kind_audio", "Audio", "音频"),
    ("browser.kind_image", "Images", "图像"),
    ("browser.fresh", "Not imported yet", "未导入的"),
    ("browser.folder", "Folder", "文件夹"),
    ("browser.verify", "Verify", "校验"),
    ("browser.copying", "Copying", "正在拷贝"),
    ("browser.verifying", "Verifying", "正在校验"),
    ("browser.left", "{t} left", "剩余 {t}"),
    ("browser.copy_to", "Copy to", "拷贝到"),
    ("browser.apply", "Apply", "应用"),
    ("browser.for_camera", "Use for all clips of this camera space", "用于此色彩空间的全部片段"),
    ("browser.number", "Favourite number", "收藏编号"),
    ("browser.star", "Add to favourites", "添加到收藏"),
    ("browser.unstar", "Remove from favourites", "移出收藏"),
    ("browser.adjustment", "Adjustment clip", "调整片段"),
    ("browser.filter_unused", "Unused", "未使用"),
    ("browser.filter_used", "Used", "已使用"),
    ("browser.filter_rated", "★★★ and more", "★★★ 及以上"),
    ("browser.filter_log", "Log footage", "Log 素材"),
    ("browser.filter_proxy", "Without proxy", "没有代理"),
    ("browser.filter_offline", "Offline", "离线"),
    ("browser.filter_clear", "Clear", "清除"),
    ("browser.col.name", "Name", "名称"),
    ("browser.col.dur", "Duration", "时长"),
    ("browser.col.rate", "Rate", "帧率"),
    ("browser.col.res", "Resolution", "分辨率"),
    ("browser.col.codec", "Codec", "编码"),
    ("browser.col.camera", "Camera", "摄影机"),
    ("browser.col.space", "Input space", "输入色彩空间"),
    ("browser.col.transform", "Transform", "变换"),
    ("browser.col.used", "Usage", "使用"),
    ("browser.col.rating", "Rating", "评分"),
    ("browser.col.label", "Label colour", "标签颜色"),
    ("browser.col.date", "Date", "日期"),
    ("browser.col.reel", "Reel", "卷号"),
    ("browser.col.tc", "Start timecode", "起始时间码"),
    ("browser.col.iso", "ISO", "ISO"),
    ("browser.col.shutter", "Shutter", "快门"),
    ("browser.col.aperture", "Aperture", "光圈"),
    ("browser.col.lens", "Lens", "镜头型号"),
    ("browser.col.audio", "Audio", "音频"),
    ("browser.col.size", "Size", "大小"),
    ("browser.col.notes", "Note", "备注"),
    ("browser.col.keys", "Keywords", "关键词"),
    ("browser.col.path", "Path", "路径"),
    ("browser.col.bin", "Bin", "素材箱"),
    ("browser.col.kind", "Kind", "类型"),
    ("browser.col.manual", "Manual order", "手动顺序"),
    ("browser.order", "Order", "排序"),
    ("browser.restore", "Put back", "放回"),
    ("browser.restore_luts", "Put removed LUTs back", "放回移除的 LUT"),
    ("browser.restore_presets", "Put removed presets back", "放回移除的预设"),
    ("browser.presets_import", "Import presets…", "导入预设…"),
    ("browser.presets_export", "Save as file…", "存储为文件…"),
    ("browser.preset_default", "Use for new effects", "新添加时默认使用"),
    ("browser.preset_delivered", "As delivered again", "恢复出厂默认"),
    ("browser.presets_imported", "{n} presets imported", "已导入 {n} 个预设"),
    ("browser.presets_exported", "Presets saved to {name}", "预设已存储到 {name}"),
    ("browser.preset_removed", "{name} is out of the presets", "{name} 已移出预设"),
    ("browser.library_back", "{name} is back", "{name} 已恢复"),
    ("browser.lut_removed", "{name} is out of the library", "{name} 已移出风格库"),
    ("browser.lut_used", "{name} is out of the library; {n} clips still use it", "{name} 已移出风格库，仍有 {n} 个片段使用"),
    ("browser.trash_kept", "{n} items stay in the Trash because timelines use them", "{n} 项仍在废纸篓中，因为有时间线使用它们"),
    ("reason.no_sound", "The target has no sound", "目标没有声音"),
    ("reason.no_cut", "There is no edit point", "没有剪辑点"),
];
