use crate::data::section;
use pn_ui::prelude::*;

pub struct Page {
    pub snap: bool,
    seg: usize,
    tab: usize,
    drop: usize,
    font: usize,
    radio: usize,
    on: bool,
    off: bool,
    text: String,
    notes: String,
    query: String,
    size: String,
}
impl Default for Page {
    fn default() -> Self {
        Page {
            snap: true,
            seg: 1,
            tab: 0,
            drop: 2,
            font: 3,
            radio: 1,
            on: true,
            off: false,
            text: "A001_C003_0427".into(),
            notes: "Lift, gamma, gain\n调整阴影、中间调和高光，保持自然。".into(),
            query: String::new(),
            size: "3840 x 2160".into(),
        }
    }
}
const STATES: [(u8, &str, &str); 4] = [(0, "Rest", "静止"), (1, "Hover", "悬停"), (3, "Pressed", "按下"), (4, "Focus", "焦点")];
impl Page {
    pub fn show(&mut self, ui: &mut Ui, r: Rect) {
        let c = Split::x("gallery.controls")
            .pane(Pane::fixed(560.0, 480.0, 720.0))
            .pane(Pane::flex(380.0))
            .pane(Pane::fixed(340.0, 300.0, 460.0))
            .show(ui, r);
        Panel::new("states", pick("States", "状态")).pad().show(ui, c[0], |ui| self.states(ui));
        Panel::new("fields", pick("Fields and choices", "字段与选择")).pad().show(ui, c[1], |ui| self.fields(ui));
        let (mut tab, items) = (
            self.tab,
            [
                Choice::new("feedback", pick("Feedback", "反馈")),
                Choice::new("empty", pick("Empty", "空状态")),
                Choice::new("locked", pick("Locked", "锁定")).reason(Some(pick("No project is open", "没有打开的项目"))),
            ],
        );
        let cur = tab;
        Panel::new("right", pick("Feedback##right", "反馈##right"))
            .tabs(&items, &mut tab)
            .progress(Some(0.4))
            .tools(|ui| {
                IconButton::new("more", tr("ui.more")).small().show(ui);
                IconButton::new("pin", pick("Pin##pin", "固定##pin")).small().show(ui);
            })
            .show(ui, c[2], |ui| self.feedback(ui, cur));
        self.tab = tab;
    }
    fn states(&mut self, ui: &mut Ui) {
        let t = ui.theme;
        let mut col = ui.avail();
        let head = col.cut_t(20.0);
        let grid = |r: Rect| r.cols(8.0, &[Px(78.0), Fr(1.0), Fr(1.0), Fr(1.0), Fr(1.0), Fr(1.0)]);
        let h = grid(head);
        for (i, s) in STATES.iter().enumerate() {
            ui.draw.text_in(h[i + 1], pick(s.1, s.2), T10, t.text_3, Align::Left);
        }
        ui.draw.text_in(h[5], pick("Unavailable", "不可用"), T10, t.text_3, Align::Left);
        type Cell = Box<dyn Fn(&mut Ui, Rect, &str, Option<&'static str>)>;
        let b = |k: ButtonKind| -> Cell {
            Box::new(move |ui, r, key, why| {
                Button::new(Caption::keyed(key, pick("Export", "导出")))
                    .kind(k)
                    .unavailable(why)
                    .at(r.align(84.0, 22.0, 0.0, 0.5))
                    .show(ui);
            })
        };
        let rows: Vec<(&str, Cell)> = vec![
            (pick("Primary", "主要"), b(ButtonKind::Primary)),
            (pick("Secondary", "次要"), b(ButtonKind::Secondary)),
            (pick("Ghost", "幽灵"), b(ButtonKind::Ghost)),
            (pick("Destructive", "破坏性"), b(ButtonKind::Destructive)),
            (
                pick("Engaged", "已启用"),
                Box::new(|ui, r, key, why| {
                    Button::new(Caption::keyed(key, pick("Snap", "吸附")))
                        .icon("snap")
                        .on(true)
                        .unavailable(why)
                        .at(r.align(84.0, 22.0, 0.0, 0.5))
                        .show(ui);
                }),
            ),
            (
                pick("Icon", "图标"),
                Box::new(|ui, r, key, why| {
                    IconButton::new("curves", Caption::keyed(key, pick("Curves", "曲线")))
                        .unavailable(why)
                        .at(r.align(22.0, 22.0, 0.0, 0.5))
                        .show(ui);
                    let k = format!("{key}.on");
                    IconButton::new("loop", Caption::keyed(&k, pick("Loop", "循环")))
                        .on(true)
                        .unavailable(why)
                        .at(rect(r.x + 30.0, r.cy() - 11.0, 22.0, 22.0))
                        .show(ui);
                    let k = format!("{key}.letter");
                    IconButton::letter("M", Caption::keyed(&k, pick("Mute", "静音")))
                        .at(rect(r.x + 60.0, r.cy() - 11.0, 22.0, 22.0))
                        .unavailable(why)
                        .show(ui);
                }),
            ),
            (
                pick("Icon L", "大图标"),
                Box::new(|ui, r, key, why| {
                    IconButton::new("play", Caption::keyed(key, pick("Play", "播放")))
                        .large()
                        .unavailable(why)
                        .at(r.align(28.0, 28.0, 0.0, 0.5))
                        .show(ui);
                    let k = format!("{key}.arm");
                    IconButton::new("arm", Caption::keyed(&k, pick("Arm", "录音预备")))
                        .large()
                        .alert(true)
                        .unavailable(why)
                        .at(rect(r.x + 36.0, r.cy() - 14.0, 28.0, 28.0))
                        .show(ui);
                }),
            ),
            (
                pick("Segmented", "分段"),
                Box::new(|ui, r, key, why| {
                    let mut i = 1;
                    Segmented::new(Caption::keyed(key, pick("Mode", "模式")), &[Choice::new("a", "HSL"), Choice::new("b", "RGB")])
                        .unavailable(why)
                        .at(r.align(80.0, 22.0, 0.0, 0.5))
                        .show(ui, &mut i);
                }),
            ),
            (
                pick("Dropdown", "下拉"),
                Box::new(|ui, r, key, why| {
                    let mut i = 0;
                    Dropdown::new(Caption::keyed(key, pick("Blend mode", "混合模式")), &[Choice::new("n", pick("Normal", "正常"))])
                        .unavailable(why)
                        .at(r.mid_strip(22.0))
                        .show(ui, &mut i);
                }),
            ),
            (
                pick("Toggle", "开关"),
                Box::new(|ui, r, key, why| {
                    let (mut on, mut off) = (true, false);
                    Toggle::new(Caption::keyed(key, pick("On", "开")))
                        .bare()
                        .unavailable(why)
                        .at(rect(r.x, r.cy() - 10.0, 26.0, 20.0))
                        .show(ui, &mut on);
                    let k = format!("{key}.off");
                    Toggle::new(Caption::keyed(&k, pick("Off", "关")))
                        .bare()
                        .unavailable(why)
                        .at(rect(r.x + 36.0, r.cy() - 10.0, 26.0, 20.0))
                        .show(ui, &mut off);
                }),
            ),
            (
                pick("Checkbox", "复选"),
                Box::new(|ui, r, key, why| {
                    let (mut on, mut off) = (true, false);
                    Checkbox::new(Caption::keyed(key, "A")).unavailable(why).at(rect(r.x, r.cy() - 10.0, 30.0, 20.0)).show(ui, &mut on);
                    let k = format!("{key}.off");
                    Checkbox::new(Caption::keyed(&k, "B"))
                        .unavailable(why)
                        .at(rect(r.x + 36.0, r.cy() - 10.0, 30.0, 20.0))
                        .show(ui, &mut off);
                }),
            ),
            (
                pick("Field", "字段"),
                Box::new(|ui, r, key, why| {
                    let mut s = String::from("A001");
                    TextField::new(Caption::keyed(key, pick("Name", "名称"))).unavailable(why).at(r.mid_strip(22.0)).show(ui, &mut s);
                }),
            ),
        ];
        for (n, (name, cell)) in rows.iter().enumerate() {
            let row = col.cut_t(32.0);
            let c = grid(row);
            ui.draw.text_in(c[0], name, T11, t.text_2, Align::Left);
            for (i, s) in STATES.iter().enumerate() {
                ui.forced(s.0, |ui| cell(ui, c[i + 1], &format!("s{n}.{i}"), None));
            }
            cell(ui, c[5], &format!("s{n}.u"), Some(pick("No clip selected", "没有选中片段")));
        }
    }
    fn fields(&mut self, ui: &mut Ui) {
        section(ui, pick("Commands", "命令"));
        ui.row(24.0, |ui| {
            Button::cmd("file.import").show(ui);
            Button::cmd("toggle.snap").show(ui);
            Button::cmd("edit.undo").show(ui);
            let r = IconButton::new("more", tr("ui.more")).show(ui);
            if let Some(i) = ui.menu_button(&r, || {
                Menu::new()
                    .cmd("file.import")
                    .cmd("edit.undo")
                    .sep()
                    .section(pick("Label", "标签"))
                    .labels()
                    .sep()
                    .item("a", pick("Compact", "紧凑"))
                    .checked(true)
                    .item("b", pick("Roomy", "宽松"))
                    .checked(false)
                    .sub(
                        pick("Sort by", "排序"),
                        Menu::new().item("name", pick("Name", "名称")).checked(true).item("date", pick("Date", "日期")),
                    )
                    .sep()
                    .item("rm", pick("Remove", "移除"))
                    .icon("trash")
                    .destructive()
            }) {
                ui.set_hint(&i);
            }
        });
        section(ui, pick("Choices", "选择"));
        Segmented::new(
            pick("Wheel##wheel", "色轮##wheel"),
            &[
                Choice::new("lift", pick("Lift", "暗部")),
                Choice::new("gamma", pick("Gamma", "中灰")),
                Choice::new("gain", pick("Gain", "亮部")),
                Choice::new("offset", pick("Offset", "偏移")),
            ],
        )
        .show(ui, &mut self.seg);
        ui.row(22.0, |ui| {
            Dropdown::new(
                pick("Blend mode##blend", "混合模式##blend"),
                &[
                    Choice::new("n", pick("Normal", "正常")),
                    Choice::new("m", pick("Multiply", "正片叠底")),
                    Choice::new("s", pick("Screen", "滤色")),
                    Choice::new("o", pick("Overlay", "叠加")),
                ],
            )
            .w(150.0)
            .show(ui, &mut self.drop);
            let fonts = [
                "PingFang SC",
                "SF Pro",
                "Helvetica Neue",
                "Songti SC",
                "Menlo",
                "Avenir Next",
                "Futura",
                "Didot",
                "Baskerville",
                "Gill Sans",
                "Optima",
                "Kaiti SC",
                "STHeiti",
                "Courier",
                "Georgia",
                "Times",
                "Impact",
            ];
            Dropdown::new(pick("Font##font", "字体##font"), &Choice::list(&fonts)).searchable().w(150.0).show(ui, &mut self.font);
        });
        Radio::new(
            pick("Media##media", "媒体##media"),
            &[
                Choice::new("ref", pick("Reference in place", "原位引用")),
                Choice::new("copy", pick("Copy into project", "拷贝到项目")),
                Choice::new("proxy", pick("Transcode to ProRes", "转码为 ProRes")),
            ],
        )
        .show(ui, &mut self.radio);
        ui.row(22.0, |ui| {
            Toggle::new(pick("Linked selection##linked", "链接选择##linked")).show(ui, &mut self.on);
            Toggle::new(pick("Skimming##skim", "悬停扫视##skim")).show(ui, &mut self.off);
        });
        ui.row(22.0, |ui| {
            Checkbox::new(pick("Verify##verify", "校验##verify")).show(ui, &mut self.on);
            let mut m = false;
            Checkbox::new(pick("Mixed##mixed", "混合##mixed")).mixed(true).show(ui, &mut m);
        });
        section(ui, pick("Text", "文本"));
        SearchField::new(pick("Search##search", "搜索##search"))
            .placeholder(pick("Search clips", "搜索片段"))
            .count(if self.query.is_empty() { None } else { Some(12) })
            .show(ui, &mut self.query);
        TextField::new(pick("Name##name", "名称##name")).show(ui, &mut self.text);
        let mut bad = String::from("25:61:00:00");
        TextField::new(pick("Start##start", "起始##start")).invalid(Some(pick("Not a timecode", "不是时间码"))).show(ui, &mut bad);
        let mut ro = String::from("/Volumes/RAID/Desert/EP01_v7.mov");
        TextField::new(pick("Path##path", "路径##path")).readonly(true).show(ui, &mut ro);
        TextField::new(pick("Notes##notes", "备注##notes")).multiline(3.0, 8.0).show(ui, &mut self.notes);
        let sizes = [Choice::new("uhd", "3840 x 2160"), Choice::new("dci", "4096 x 2160"), Choice::new("hd", "1920 x 1080")];
        ComboField::new(pick("Frame size##size", "画幅##size"), &sizes).fill().show(ui, &mut self.size);
        section(ui, pick("Labels", "标签文字"));
        Label::new("A very long clip name that must be elided A001_C003_0427_R2X8.mov").elide(Elide::Middle).fill().show(ui);
        Rich::new()
            .run(pick("Cached ", "已缓存 "), T11, ui.theme.text_2)
            .run("62 %", N11, ui.theme.text_1)
            .run(pick(" of 1.2 TB", "，共 1.2 TB"), T11, ui.theme.text_3)
            .show(ui);
    }
    fn feedback(&mut self, ui: &mut Ui, tab: usize) {
        let t = ui.theme;
        let mut a = ui.avail();
        if tab == 1 {
            EmptyState {
                icon: "film",
                text: pick("Nothing here yet", "这里还没有内容"),
                hint: pick("Drop media from the Finder", "从访达拖入媒体"),
                cmds: &["file.import"],
            }
            .show(ui, a);
            return;
        }
        for (i, (k, s)) in [
            (ToastKind::Ok, pick("Exported EP01_v7.mov", "已导出 EP01_v7.mov")),
            (ToastKind::Info, pick("Proxies are being used", "正在使用代理")),
            (ToastKind::Warn, pick("Disk is 92 % full", "磁盘已用 92 %")),
            (ToastKind::Error, pick("3 media items are offline", "3 个媒体离线")),
        ]
        .into_iter()
        .enumerate()
        {
            let b = a.cut_t(28.0);
            ui.scope(i, |ui| Banner { kind: k, text: s, actions: &[pick("Show##show", "显示##show")], dismiss: i > 1 }.show(ui, b));
            a.cut_t(1.0);
        }
        ui.column(a.inset2(10.0, 8.0), |ui| {
            section(ui, pick("Progress", "进度"));
            Progress::new(pick("Render##render", "渲染##render"), 0.62).text(pick("62 %  01:24 left", "62 %  剩余 01:24")).show(ui);
            Progress::new(pick("Cache##cache", "缓存##cache"), 0.2).color(t.info).show(ui);
            let r = ui.alloc_fill(24.0);
            for (i, v) in [0.0, 0.25, 0.66, 1.0].into_iter().enumerate() {
                ui.ring_progress(vec2(r.x + 10.0 + i as f32 * 28.0, r.cy()), v);
            }
            section(ui, pick("Badges", "徽标"));
            let r = ui.alloc_fill(20.0);
            let mut x = r.x;
            for (s, c) in [
                ("ProRes", None),
                (pick("Done", "完成"), Some(t.ok)),
                (pick("Proxy", "代理"), Some(t.info)),
                (pick("Draft", "低清"), Some(t.warn)),
                (pick("Offline", "离线"), Some(t.err)),
            ] {
                x += ui.badge(x, r.cy(), s, c) + 6.0;
            }
            x += ui.count_badge(x, r.cy(), 8) + 6.0;
            ui.count_badge(x, r.cy(), 120);
            let r = ui.alloc_fill(24.0);
            let mut x = r.x;
            for c in [t.ok, t.warn, t.err, t.info, t.accent] {
                ui.status_dot(vec2(x + 4.0, r.cy()), c);
                x += 16.0;
            }
            for l in LABELS {
                ui.draw.rrect(rect(x, r.cy() - 5.0, 10.0, 10.0), R2, l.chip(ui.theme));
                x += 13.0;
            }
            section(ui, pick("Toasts", "通知条"));
            ui.row(24.0, |ui| {
                if Button::new(pick("Done##t1", "完成##t1")).show(ui).clicked {
                    ui.toast(
                        Toast::new(ToastKind::Ok, pick("Exported EP01_v7.mov", "已导出 EP01_v7.mov"))
                            .action(pick("Show", "显示"), "file.import"),
                    );
                }
                if Button::new(pick("Warning##t2", "警告##t2")).show(ui).clicked {
                    ui.toast(
                        Toast::new(ToastKind::Warn, pick("Rippled 12 clips on other tracks", "其他轨道上的 12 个片段已移动"))
                            .action(pick("Show", "显示"), "file.import"),
                    );
                }
                if Button::new(pick("Error##t3", "错误##t3")).show(ui).clicked {
                    ui.toast(Toast::new(ToastKind::Error, pick("A001_C003.mov: no such file", "A001_C003.mov：文件不存在")));
                }
            });
            section(ui, pick("Shortcuts", "快捷键"));
            let r = ui.alloc_fill(20.0);
            let mut x = r;
            for s in ["cmd+k", "shift+cmd+z", "alt+left", "space", "ctrl+alt+1"] {
                if let Some(k) = Shortcut::parse(s) {
                    let w = ui.draw_shortcut(x, &k);
                    x.cut_r(w + 12.0);
                }
            }
        });
    }
}
