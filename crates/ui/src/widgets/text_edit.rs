//! Text editing: the shared edit box (selection, clipboard, IME, undo) and the text and search fields built on it (C-10, C-11).
use super::*;
use crate::color::Color;
use crate::core::{Cursor, ImeEvent, ImeState, Key, Mods, RectExt, Sense, input};
use crate::i18n::tr;
use crate::render::Align;
use crate::text::edit::{Edit, EditCmd, EditLayout, EditLine, Motion, Outcome};
use crate::text::{Elide, Font};
use crate::theme::*;
use pn_base::{Rect, Vec2, rect, vec2};

/// Look and behaviour of an edit box.
#[derive(Copy, Clone)]
pub struct EditOpts<'a> {
    pub font: Font,
    pub color: Color,
    pub align: Align,
    pub multiline: bool,
    pub placeholder: &'a str,
    /// Return inserts a line break in multi-line boxes; ⌘Return commits.
    pub filter: Option<fn(char) -> bool>,
    /// What the field says when it left characters out.
    pub filter_says: &'a str,
    /// Select everything when focus arrives.
    pub select_all: bool,
    pub readonly: bool,
    /// Escape ends editing and keeps the text: what is typed is live already.
    pub keep: bool,
    /// Caret position when focus arrives.
    pub caret: Option<usize>,
    /// Lines are columns from right to left: the arrow keys go where they point.
    pub vertical: bool,
    /// A password (`TextField::secret`): nothing is copied or cut out of it, as out of a password field of macOS, and what is edited is noted secret.
    pub secret: bool,
    /// A message (`TextField::sends`): Return sends it and ⇧Return makes a new line; the field keeps the keyboard.
    pub sends: bool,
    /// A number: a double press selects all of it, not a word (a single press opened it, the second one of a double click comes into it).
    pub whole: bool,
}
impl Default for EditOpts<'_> {
    fn default() -> Self {
        EditOpts {
            font: T11,
            color: crate::theme::TYPED,
            align: Align::Left,
            multiline: false,
            placeholder: "",
            filter: None,
            filter_says: "",
            select_all: true,
            readonly: false,
            keep: false,
            caret: None,
            vertical: false,
            secret: false,
            sends: false,
            whole: false,
        }
    }
}
/// Text that something else lays out and draws (a title in the picture): where its carets are, and how selection and caret are drawn over it.
pub trait EditSurface {
    /// Lines and caret stops in units of the surface.
    fn layout(&self) -> EditLayout;
    /// Nearest caret position to a point on the screen.
    fn hit(&self, p: Vec2) -> usize;
    /// Top and bottom of the caret at a byte, on the screen.
    fn caret(&self, byte: usize) -> (Vec2, Vec2);
    /// Selected, or composed by the input method.
    fn mark(&self, ui: &mut Ui, range: std::ops::Range<usize>, composed: bool);
}
/// What happened in an edit box in this pass.
#[derive(Clone, Debug, Default)]
pub struct EditOut {
    pub changed: bool,
    /// Return, Tab or focus lost.
    pub commit: bool,
    /// Escape.
    pub cancel: bool,
    /// Tab (1) or back-tab (−1) moved focus.
    pub tab: i32,
    pub editing: bool,
    /// Height of the laid out text.
    pub height: f32,
    /// Composition in progress.
    pub composing: bool,
    /// Return in a message.
    pub sent: bool,
    /// What is selected while editing (bytes).
    pub sel: std::ops::Range<usize>,
    /// Copied or cut in this pass: place in the text as it was, and the text.
    pub copied: Option<(std::ops::Range<usize>, String)>,
    /// Pasted in this pass: where it stands now.
    pub pasted: Option<std::ops::Range<usize>>,
}
/// Arrow keys in columns from right to left: down is the next character, left the next line.
fn in_columns(c: EditCmd) -> EditCmd {
    use Motion::*;
    let turn = |m| match m {
        Up => Left,
        Down => Right,
        Left => Down,
        Right => Up,
        m => m,
    };
    match c {
        EditCmd::Move(m, x) => EditCmd::Move(turn(m), x),
        c => c,
    }
}
#[derive(Default)]
struct Box_ {
    e: Option<Edit>,
    original: String,
    scroll: Vec2,
    blink: f64,
    /// Selection unit of the current mouse drag: anchor range.
    drag: Option<(usize, usize)>,
    was: bool,
    /// Whose typing it is: 0 = the person's, else the request of an agent.
    by: u32,
    /// What was typed last did not fit.
    full: bool,
    /// … held characters that the field does not take.
    dropped: bool,
    /// What it is typed for: the opening of the popover that the field stands in, the parameter.
    of: (u64, u64),
}
impl Ui {
    /// Is this edit box being edited?
    pub fn is_editing(&self, id: Id) -> bool {
        self.has_focus(id)
    }
    /// What was typed belongs to what it was typed for. Where the field stands for something else now (its popover was closed and opened again, its row
    /// shows another object's parameter), nothing of it is left over.
    fn belongs(&mut self, id: Id) {
        let of = (self.opening(), self.m.param);
        let b = self.state::<Box_>(id);
        if b.of == of {
            return;
        }
        let same_place = b.was && b.of.0 == of.0;
        *b = Box_ { of, ..Default::default() };
        if same_place && self.has_focus(id) {
            self.set_focus(Id::NONE, false)
        }
    }
    /// Edit `text` inside `r` (the area for text, already padded). Handles focus, pointer, keys, clipboard and input method.
    pub fn edit_box(&mut self, id: Id, r: Rect, hit: Rect, text: &mut String, o: &EditOpts) -> (Response, EditOut) {
        let resp = self.interact(hit, id, Sense::CLICK | Sense::DRAG | Sense::FOCUS | Sense::FIELD).cursor(self, Cursor::Text);
        self.belongs(id);
        let back = self.not_theirs(id, text);
        let focused = self.has_focus(id) && !o.readonly;
        let mut out = self.with_state::<Box_, _>(id, |ui, b| ui.edit_body(id, r, text, o, &resp, focused, b));
        out.cancel |= back.is_some();
        out.changed |= back == Some(true);
        self.note_editing(id, hit, text, focused, o.secret);
        (resp, out)
    }
    /// The field closes as if it had never been opened: nothing is taken over, and it opens anew the next time (a number that a double-click puts
    /// back, whose first click opened it).
    pub fn close_field(&mut self, id: Id) {
        self.remove_state::<Box_>(id);
        if self.has_focus(id) {
            self.set_focus(Id::NONE, false)
        }
    }
    /// What an agent has typed here and not taken over itself is nobody's when its hand has ended (`Ui::hand_ends`), or the field loses the keyboard without it: the text is
    /// what it was before. Whether that is another one; None: it is not so.
    fn not_theirs(&mut self, id: Id, text: &mut String) -> Option<bool> {
        let gone = self.keys_end(id) || !self.has_focus(id) && self.m.doer.by == 0;
        let b = self.state_ref::<Box_>(id).filter(|b| gone && b.was && b.by != 0)?;
        let was = b.original.clone();
        let b = self.state::<Box_>(id);
        (b.was, b.by, b.drag) = (false, 0, None);
        if let Some(e) = &mut b.e {
            e.unmark();
            e.set_text(&was)
        }
        if self.has_focus(id) {
            self.set_focus(Id::NONE, false)
        }
        let other = *text != was;
        *text = was;
        Some(other)
    }
    fn edit_body(&mut self, id: Id, r: Rect, text: &mut String, o: &EditOpts, resp: &Response, focused: bool, b: &mut Box_) -> EditOut {
        let mut out = EditOut::default();
        let f = o.font;
        if b.e.is_none() {
            b.e = Some(if o.multiline { Edit::multiline(text) } else { Edit::new(text) });
        }
        let e = b.e.as_mut().unwrap();
        e.filter = o.filter;
        e.multiline = o.multiline;
        if !focused {
            if b.was {
                // Focus lost: accept the composition and commit.
                e.unmark();
                b.was = false;
                b.drag = None;
                if e.text != *text {
                    *text = e.text.clone();
                    out.changed = true;
                }
                out.commit = true;
                b.scroll = vec2(0.0, 0.0);
            }
            if e.text != *text {
                e.set_text(text);
            }
        } else if !b.was {
            b.was = true;
            b.original = text.clone();
            e.set_text(text);
            b.blink = self.time();
            let chosen = self.m.text_of == id;
            if std::mem::take(&mut self.m.caret_end) == id {
                let n = e.text.len();
                e.select(n, n);
            } else if (o.select_all || chosen) && !resp.pressed {
                e.select_all();
            }
            if chosen {
                self.m.text_of = Id::NONE;
            }
        } else if e.text != *text && e.marked.is_none() {
            e.set_text(text);
        }
        let before = e.text.clone();
        if focused {
            b.by = self.m.doer.keys;
            out.editing = true;
            self.claim_text();
            let lay = self.edit_layout(&e.text, r.w, o);
            // Pointer.
            let m = self.input.mouse;
            let top = if o.multiline { r.y - b.scroll.y } else { r.y };
            let line_x = |ui: &mut Ui, l: &EditLine| r.x - b.scroll.x + ui.align_shift(l, r.w, o.align);
            let hit_at = |ui: &mut Ui, p: Vec2| -> usize {
                if lay.lines.is_empty() {
                    return 0;
                }
                let i = if o.multiline { (((p.y - top) / f.lh).floor().max(0.0) as usize).min(lay.lines.len() - 1) } else { 0 };
                let x = line_x(ui, &lay.lines[i]);
                lay.lines[i].byte_at(p.x - x)
            };
            if resp.pressed {
                let at = hit_at(self, m);
                e.unmark();
                match resp.clicks {
                    0 | 1 => {
                        if self.input.mods.shift() {
                            let a = e.anchor;
                            e.select(a, at);
                            b.drag = Some((a, a));
                        } else if o.select_all && resp.focus_gained && !o.multiline {
                            // First press selects everything; a drag selects a part.
                            e.select_all();
                            b.drag = None;
                        } else {
                            e.select(at, at);
                            b.drag = Some((at, at));
                        }
                    }
                    2 if o.whole && !o.multiline => {
                        e.select_all();
                        b.drag = None;
                    }
                    2 => {
                        let w = e.word_at(at);
                        e.select(w.start, w.end);
                        b.drag = Some((w.start, w.end));
                    }
                    _ => {
                        let w = if o.multiline { e.para(at) } else { 0..e.text.len() };
                        e.select(w.start, w.end);
                        b.drag = Some((w.start, w.end));
                    }
                }
                b.blink = self.time();
            } else if resp.drag_started && b.drag.is_none() {
                let at = hit_at(self, resp.origin);
                b.drag = Some((at, at));
            }
            if resp.dragging {
                if let Some((a, z)) = b.drag {
                    let at = hit_at(self, m);
                    if resp.clicks == 2 {
                        let w = e.word_at(at);
                        if at < a { e.select(z, w.start) } else { e.select(a, w.end.max(z)) }
                    } else if at < a {
                        e.select(z, at)
                    } else {
                        e.select(a, at.max(z))
                    }
                    b.blink = self.time();
                }
            }
            if !resp.held {
                b.drag = b.drag.filter(|_| resp.held);
            }
            self.edit_keys(id, e, (&mut b.blink, &mut b.was, &b.original), &lay, o, &mut out);
            if std::mem::take(&mut e.dropped) && !o.filter_says.is_empty() {
                b.dropped = true;
                self.plat.beep();
                self.held_back(format!("the field left out what it does not take: {}", o.filter_says));
            } else if e.text != before {
                b.dropped = false;
            }
            if std::mem::take(&mut e.cut) {
                b.full = true;
                self.plat.beep();
            } else if e.text != before {
                b.full = false;
            }
        }
        b.dropped &= focused;
        if b.dropped {
            self.field_note(id, resp.rect, o.filter_says, false, false);
        }
        b.full &= focused;
        if b.full {
            // a text stops at its limit and says so
            self.field_note(id, resp.rect, tr("ui.text_full").text, true, false);
        }
        if e.text != before || e.text != *text {
            *text = e.text.clone();
            out.changed = true;
        }
        // Layout and scrolling.
        let editing = out.editing && !out.commit && !out.cancel;
        let lay = self.edit_layout(&e.text, r.w, o);
        out.height = lay.lines.len().max(1) as f32 * f.lh;
        let (li, cx) = lay.pos(e.head);
        if editing {
            let shift = lay.lines.get(li).map_or(0.0, |l| self.align_shift(l, r.w, o.align));
            let x = cx + shift;
            if !o.multiline {
                let total = lay.lines.first().and_then(|l| l.stops.last()).map_or(0.0, |s| s.1);
                if x - b.scroll.x > r.w - 1.0 {
                    b.scroll.x = x - r.w + 1.0;
                }
                if x - b.scroll.x < 0.0 {
                    b.scroll.x = x;
                }
                b.scroll.x = b.scroll.x.clamp(0.0, (total + 1.0 - r.w).max(0.0));
            } else {
                let y = li as f32 * f.lh;
                if y + f.lh - b.scroll.y > r.h {
                    b.scroll.y = y + f.lh - r.h;
                }
                if y < b.scroll.y {
                    b.scroll.y = y;
                }
            }
        }
        if o.multiline {
            let was = b.scroll.y;
            if self.m.scroll_target == id {
                if let Some(s) = self.input.scroll {
                    b.scroll.y -= s.delta.y;
                }
            }
            b.scroll.y = b.scroll.y.clamp(0.0, (out.height - r.h).max(0.0));
            if b.scroll.y != was {
                self.moved();
            }
        }
        self.edit_paint(r, e, o, &lay, b.scroll, editing, b.blink);
        out
    }
    /// The text in the editor that has the focus.
    pub fn edited_text(&self) -> Option<&str> {
        self.state_ref::<Box_>(self.focus()).and_then(|b| b.e.as_ref()).map(|e| e.text.as_str())
    }
    fn note_editing(&mut self, id: Id, hit: Rect, text: &str, focused: bool, secret: bool) {
        if focused && self.record {
            let mut n = Node::new(id, format!("{}/editing", self.path()), Role::Field, crate::i18n::tr("ui.text_field").text, hit, hit);
            n.value(text).secret(if secret { text } else { "" });
            self.m.editing = Some(n);
        }
    }
    /// A text edited in place (names on clips, canvases) is read out even if its owner has no node.
    pub(crate) fn end_editing(&mut self) {
        if let Some(n) = self.m.editing.take().filter(|n| !self.m.nodes.iter().any(|x| x.id == n.id)) {
            self.plat.secret(&n.secret);
            self.m.nodes.push(n);
        }
    }
    /// Keys, text and input method of the editor that has the focus.
    fn edit_keys(
        &mut self,
        id: Id,
        e: &mut Edit,
        (blink, was, original): (&mut f64, &mut bool, &str),
        lay: &EditLayout,
        o: &EditOpts,
        out: &mut EditOut,
    ) {
        let mut oc = Outcome::default();
        let mut acted = false;
        if let Some(i) = self.input.ime.take() {
            acted = true;
            match i {
                ImeEvent::Marked { text, sel, replace } => {
                    e.set_marked(&text, sel, replace);
                }
                ImeEvent::Commit { text, replace } => {
                    e.insert(&text, replace);
                }
                ImeEvent::Unmark => e.unmark(),
            }
        }
        if let Some(t) = self.input.take_text() {
            acted = true;
            e.insert(&t, None);
        }
        let shift = self.mods().shift() || self.input.peek_key().is_some_and(|k| k.mods.shift());
        // (Esc for the popover that the field stands in is for the field first)
        let esc = !id.is_none() && self.m.esc_field == id;
        let cmd = esc.then_some(EditCmd::Cancel).or_else(|| self.input.take_edit()).or_else(|| {
            let k = self.input.peek_key()?;
            let c = match (k.key, k.mods) {
                (Key::Enter, Mods::CMD) if o.multiline => {
                    out.commit = true;
                    self.input.take(k.mods, k.key);
                    return None;
                }
                _ => input::edit_cmd(&k)?,
            };
            self.input.take(k.mods, k.key);
            Some(c)
        });
        let mut cmd = cmd.map(|c| if o.vertical { in_columns(c) } else { c });
        // (the input method has its Return first: it ends what is being composed)
        if o.sends && cmd == Some(EditCmd::Newline) && e.marked.is_none() && !shift {
            out.sent = true;
            cmd = None
        }
        let before = e.sel();
        // with nothing left to take back in a refused text, undo and redo are those of the project
        let outer = match cmd {
            Some(EditCmd::Undo) if self.m.refused && !e.can_undo() => Some("edit.undo"),
            Some(EditCmd::Redo) if self.m.refused && !e.can_redo() => Some("edit.redo"),
            _ => None,
        };
        if let Some(c) = outer.filter(|c| self.cmds.get(c).is_some()) {
            self.run(c);
        } else if let Some(c) = cmd.filter(|c| o.secret && matches!(c, EditCmd::Copy | EditCmd::Cut)) {
            // (the pasteboard is read by every program of this Mac: the text stays where it is)
            self.held_back(format!("a password field: nothing is {} out of it", if c == EditCmd::Cut { "cut" } else { "copied" }));
        } else if let Some(c) = cmd {
            acted = true;
            // Escape during a composition only cancels the composition.
            if c == EditCmd::Cancel && e.marked.is_some() {
                e.set_marked("", 0..0, None);
            } else {
                oc = e.apply(c, Some(lay));
            }
        }
        if let Some(k) = self.input.peek_key() {
            // Printable keys belong to the editor (the text itself arrives as a text event).
            if !k.mods.cmd() && !k.mods.ctrl() && matches!(k.key, Key::Char(_) | Key::Space) {
                self.input.take(k.mods, k.key);
                // (of an agent it does not)
                let label = input::Shortcut { mods: k.mods, key: k.key }.label_in(crate::i18n::Lang::En);
                self.held_back(format!("a field is open for typing: `type` puts text into it, the key {label} does not"));
            }
        }
        if let Some(c) = oc.copy {
            self.plat.set_clipboard_text(&c);
            out.copied = Some((before.clone(), c));
        }
        if oc.paste {
            if let Some(t) = self.plat.clipboard_text() {
                let at = e.sel().start;
                e.insert(&t, None);
                out.pasted = Some(at..e.sel().end.max(at));
            }
        }
        if acted {
            *blink = self.time();
        }
        if oc.cancel && o.keep {
            (oc.cancel, oc.commit) = (false, true);
        }
        if oc.commit {
            e.unmark();
            out.commit = true;
            self.set_focus(Id::NONE, false);
            *was = false;
        }
        if oc.cancel {
            e.unmark();
            out.cancel = true;
            e.set_text(original);
            self.set_focus(Id::NONE, false);
            *was = false;
        }
        if oc.tab != 0 {
            e.unmark();
            out.commit = true;
            out.tab = oc.tab;
            *was = false;
            if !self.move_focus_from(id, oc.tab < 0) {
                self.set_focus(Id::NONE, false);
            }
        }
        if out.commit && *was && oc.tab == 0 {
            // ⌘Return
            e.unmark();
            self.set_focus(Id::NONE, false);
            *was = false;
        }
        out.composing = e.marked.is_some();
        self.m.composing = out.composing;
    }
    /// Edit `text` where something else draws it. `hit` is where a press places the caret; everywhere else a press ends editing.
    pub fn edit_over(&mut self, id: Id, hit: Rect, text: &mut String, f: &dyn EditSurface, o: &EditOpts) -> (Response, EditOut) {
        let resp = self.interact(hit, id, Sense::CLICK | Sense::DRAG | Sense::FOCUS | Sense::FIELD).cursor(self, Cursor::Text);
        self.belongs(id);
        let back = self.not_theirs(id, text);
        let focused = self.has_focus(id);
        let mut out = self.with_state::<Box_, _>(id, |ui, b| ui.edit_over_body(id, text, f, o, &resp, focused, b));
        out.cancel |= back.is_some();
        out.changed |= back == Some(true);
        self.note_editing(id, hit, text, focused, o.secret);
        (resp, out)
    }
    #[allow(clippy::too_many_arguments)]
    fn edit_over_body(
        &mut self,
        id: Id,
        text: &mut String,
        f: &dyn EditSurface,
        o: &EditOpts,
        resp: &Response,
        focused: bool,
        b: &mut Box_,
    ) -> EditOut {
        let mut out = EditOut::default();
        let e = b.e.get_or_insert_with(|| Edit::multiline(text));
        e.multiline = o.multiline;
        e.filter = o.filter;
        if !focused {
            if b.was {
                e.unmark();
                (b.was, b.drag) = (false, None);
                out.commit = true;
            }
        } else {
            if !b.was {
                b.was = true;
                b.original = text.clone();
                e.set_text(text);
                b.blink = self.time();
                match o.caret {
                    Some(c) => e.select(c, c),
                    None if o.select_all && !resp.pressed => e.select_all(),
                    None => {}
                }
            } else if e.text != *text && e.marked.is_none() {
                e.set_text(text);
            }
            b.by = self.m.doer.keys;
            out.editing = true;
            self.claim_text();
            let m = self.input.mouse;
            if resp.pressed {
                let at = f.hit(m);
                e.unmark();
                let r = match resp.clicks {
                    0 | 1 if self.input.mods.shift() => e.anchor..e.anchor,
                    0 | 1 => at..at,
                    2 => e.word_at(at),
                    _ => e.para(at),
                };
                if resp.clicks <= 1 && self.input.mods.shift() { e.select(r.start, at) } else { e.select(r.start, r.end) }
                b.drag = Some((r.start, r.end));
                b.blink = self.time();
            }
            if resp.dragging {
                if let Some((a, z)) = b.drag {
                    let at = f.hit(m);
                    if at < a { e.select(z, at) } else { e.select(a, at.max(z)) }
                    b.blink = self.time();
                }
            }
            if !resp.held {
                b.drag = None;
            }
            let lay = f.layout();
            self.edit_keys(id, e, (&mut b.blink, &mut b.was, &b.original), &lay, o, &mut out);
        }
        if e.text != *text && (focused || out.commit) {
            *text = e.text.clone();
            out.changed = true;
        }
        out.sel = e.sel();
        if out.editing && !out.commit && !out.cancel {
            let t = self.theme;
            let sel = e.sel();
            if !sel.is_empty() && e.marked.is_none() {
                f.mark(self, sel.clone(), false);
            }
            if let Some(m) = e.marked.clone() {
                f.mark(self, m, true);
            }
            let (a, z) = f.caret(e.head);
            let idle = self.time() - b.blink;
            let still = self.reduced_motion() || idle < 0.5;
            if !self.reduced_motion() {
                let next = if idle < 0.5 { 0.5 - idle } else { 0.5 - (idle - 0.5) % 0.5 };
                self.repaint_after(next as f32 + 0.002);
            }
            if still || ((idle - 0.5) / 0.5) as u64 % 2 == 1 {
                self.draw.line_butt(a, z, 3.0, t.osc_casing);
                self.draw.line_butt(a, z, 1.5, t.accent);
            }
            let caret = Rect::from_points(a, z);
            self.out.ime_window = self.window_id();
            self.out.ime = Some(ImeState { caret: rect(caret.x, caret.y, caret.w.max(1.0), caret.h.max(1.0)), text: e.text.clone(), sel, marked: e.marked.clone() });
        }
        out
    }
    /// Move focus relative to a widget that may already have lost it.
    pub(crate) fn move_focus_from(&mut self, id: Id, back: bool) -> bool {
        self.m.focus = id;
        self.m.focus_pending = Some(back);
        self.relayout();
        true
    }
    fn align_shift(&mut self, l: &EditLine, w: f32, a: Align) -> f32 {
        let tw = l.stops.last().map_or(0.0, |s| s.1);
        match a {
            Align::Left => 0.0,
            Align::Center => ((w - tw) * 0.5).max(0.0),
            Align::Right => (w - tw).max(0.0),
        }
    }
    fn edit_layout(&mut self, s: &str, w: f32, o: &EditOpts) -> EditLayout {
        if !o.multiline {
            return EditLayout {
                lines: vec![EditLine { range: 0..s.len(), stops: self.draw.text.caret_stops(s, o.font) }],
                line_height: o.font.lh,
            };
        }
        let p = self.draw.text.wrap(s, o.font, w);
        let lines = p
            .lines
            .iter()
            .map(|l| EditLine { range: l.range.clone(), stops: self.draw.text.caret_stops(&s[l.range.clone()], o.font) })
            .collect();
        EditLayout { lines, line_height: o.font.lh }
    }
    fn edit_paint(&mut self, r: Rect, e: &Edit, o: &EditOpts, lay: &EditLayout, scroll: Vec2, editing: bool, blink: f64) {
        let t = self.theme;
        let f = o.font;
        // Room for the caret at both ends.
        self.draw.push_scroll_clip(rect(r.x - 1.0, r.y - 2.0, r.w + 2.0, r.h + 4.0));
        if e.text.is_empty() && !o.placeholder.is_empty() {
            let c = if self.is_enabled() { t.text_3 } else { t.text_4 };
            let pr = if o.multiline { rect(r.x, r.y, r.w, f.lh) } else { r };
            self.draw.text_in(pr, o.placeholder, f, c, o.align);
        }
        if !editing && !o.multiline {
            self.draw.text_elided(r, &e.text, f, o.color, o.align, Elide::End);
            self.draw.pop_clip();
            return;
        }
        let sel = e.sel();
        let y0 = if o.multiline { r.y - scroll.y } else { self.draw.snap(r.cy() - f.lh * 0.5) };
        let mut caret_rect = rect(r.x, y0, 1.0, f.lh);
        for (i, l) in lay.lines.iter().enumerate() {
            let y = y0 + i as f32 * f.lh;
            if y > r.b() + f.lh || y + f.lh < r.y - f.lh {
                continue;
            }
            let shift = self.align_shift(l, r.w, o.align);
            let x = self.draw.snap(r.x - scroll.x + shift);
            if editing && !sel.is_empty() && e.marked.is_none() && sel.start <= l.range.end && sel.end >= l.range.start {
                let a = l.x_of(sel.start.max(l.range.start));
                let z = l.x_of(sel.end.min(l.range.end));
                let extra = if sel.end > l.range.end && i + 1 < lay.lines.len() { 4.0 } else { 0.0 };
                if z + extra > a {
                    self.draw.rect(rect(x + a, y, z - a + extra, f.lh), t.accent_24);
                }
            }
            let s = &e.text[l.range.clone()];
            let line = self.draw.text.line(s, f);
            self.draw.shaped(&line, x, self.draw.snap(y + f.bl), o.color);
            if let Some(m) = e.marked.as_ref().filter(|m| editing && m.start < l.range.end.max(l.range.start + 1) && m.end > l.range.start)
            {
                let (a, z) = (l.x_of(m.start.max(l.range.start)), l.x_of(m.end.min(l.range.end)));
                let by = self.draw.snap(y + f.bl + 2.0);
                self.draw.rect(rect(x + a, by, z - a, 1.0), t.text_2);
                if !sel.is_empty() && sel.start < l.range.end && sel.end > l.range.start {
                    let (a, z) = (l.x_of(sel.start.max(l.range.start)), l.x_of(sel.end.min(l.range.end)));
                    self.draw.rect(rect(x + a, by, z - a, 2.0), t.accent);
                }
                caret_rect = rect(x + a, y, (z - a).max(1.0), f.lh);
            }
            if editing && lay.line_of(e.head) == i {
                let cx = self.draw.snap(x + l.x_of(e.head));
                if e.marked.is_none() {
                    caret_rect = rect(cx, y, 1.0, f.lh);
                }
                let idle = self.time() - blink;
                let still = self.reduced_motion() || idle < 0.5;
                let on = still || ((idle - 0.5) / 0.5) as u64 % 2 == 1;
                if !still || !self.reduced_motion() {
                    let next = if idle < 0.5 { 0.5 - idle } else { 0.5 - (idle - 0.5) % 0.5 };
                    self.repaint_after(next as f32 + 0.002);
                }
                if on && (sel.is_empty() || e.marked.is_some()) && self.input.window_focused {
                    self.draw.rect(rect(cx - 0.5, y + 1.0, 1.0, f.lh - 2.0), t.accent);
                }
            }
        }
        self.draw.pop_clip();
        if editing {
            self.out.ime_window = self.window_id();
            self.out.ime = Some(ImeState { caret: caret_rect, text: e.text.clone(), sel: e.sel(), marked: e.marked.clone() });
        }
    }
}

/// Single- or multi-line text field (C-11).
pub struct TextField<'a> {
    label: Caption<'a>,
    placeholder: &'a str,
    multiline: bool,
    rows: (f32, f32),
    invalid: Option<&'a str>,
    readonly: bool,
    mixed: bool,
    font: Font,
    filter: Option<fn(char) -> bool>,
    right: f32,
    held: bool,
    secret: bool,
    sends: Option<&'a mut bool>,
    a: Attr<'a>,
}
crate::attrs!(TextField);
impl<'a> TextField<'a> {
    /// `label` names the field for tooltips and automation; it is not drawn.
    pub fn new(label: impl Into<Caption<'a>>) -> Self {
        TextField {
            label: label.into(),
            placeholder: "",
            multiline: false,
            rows: (3.0, 8.0),
            invalid: None,
            readonly: false,
            mixed: false,
            font: T11,
            filter: None,
            right: 0.0,
            held: false,
            secret: false,
            sends: None,
            a: Attr { place: Place::Fill, ..Default::default() },
        }
    }
    pub fn placeholder(mut self, s: &'a str) -> Self {
        self.placeholder = s;
        self
    }
    /// A message: Return sends it (`sent`) and the field keeps the keyboard, ⇧Return makes a new line. While something is composed, Return is the input method's.
    pub fn sends(mut self, sent: &'a mut bool) -> Self {
        self.sends = Some(sent);
        self
    }
    /// A password: what is typed is the person's alone, masked wherever the window is read from outside (`Node::secret`).
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }
    /// Grows from `min` to `max` lines, then scrolls. Esc leaves it and keeps what was typed, as `⌘Return` does (G-27).
    pub fn multiline(mut self, min: f32, max: f32) -> Self {
        self.multiline = true;
        self.rows = (min, max);
        self
    }
    /// Error message.
    pub fn invalid(mut self, e: Option<&'a str>) -> Self {
        self.invalid = e;
        self
    }
    pub fn readonly(mut self, on: bool) -> Self {
        self.readonly = on;
        self
    }
    pub fn mixed(mut self, on: bool) -> Self {
        self.mixed = on;
        self
    }
    pub fn font(mut self, f: Font) -> Self {
        self.font = f;
        self
    }
    /// Space kept free at the right end (for a button inside the field).
    pub fn pad_right(mut self, w: f32) -> Self {
        self.right = w;
        self
    }
    pub fn filter(mut self, f: fn(char) -> bool) -> Self {
        self.filter = Some(f);
        self
    }
    /// The caller keeps the field when a command refuses its text: then the text comes back, with why below it.
    pub fn held(mut self) -> Self {
        self.held = true;
        self
    }
    /// `changed` on every keystroke, `ended` when committed, `cancelled` when Escape restored the text.
    pub fn show(self, ui: &mut Ui, text: &mut String) -> Response {
        let t = ui.theme;
        let f = self.font;
        let mut h = dim::CTL;
        if self.multiline {
            let w = match self.a.place {
                Place::W(w) => w,
                Place::At(r) => r.w,
                _ => ui.avail().w,
            } - 12.0;
            let lines = ui.draw.text.wrap(text, f, w.max(8.0)).lines.len() as f32;
            h = lines.clamp(self.rows.0, self.rows.1) * f.lh + 8.0;
        }
        let (r, id) = ui.begin_ctl(&self.a, self.label.key, 160.0, h);
        let left = self.held && ui.left(id);
        let h1 = ui.draw.hair();
        let editing = ui.is_editing(id);
        let enabled = ui.is_enabled();
        let hovered = enabled && ui.over_free(r);
        if !self.readonly {
            let sf = ui.surface();
            let edge = if self.invalid.is_some() {
                (1.0, t.err)
            } else if hovered && !editing {
                (h1, t.line_strong)
            } else {
                (h1, sf.line)
            };
            ui.draw
                .boxed(r, &crate::render::BoxStyle::new(if enabled { sf.well } else { sf.off }).radius(R3).border(edge.0, edge.1));
        }
        let color = if !enabled {
            t.text_4
        } else if self.readonly {
            t.text_2
        } else {
            t.text_1
        };
        let ph = if self.mixed { tr("ui.mixed").text } else { self.placeholder };
        let inner = if self.multiline {
            rect(r.x + 6.0, r.y + 4.0, r.w - 12.0, r.h - 8.0)
        } else {
            rect(r.x + 6.0, r.y, r.w - 12.0 - self.right, r.h)
        };
        #[derive(Default)]
        struct Why(String);
        if let Some((t, why)) = if self.held { ui.text_back(id) } else { None } {
            *text = t;
            ui.state::<Why>(id).0 = why;
            ui.focus_back(id);
        }
        // (what was refused is not kept: Esc gives the old text back, as the line below it says)
        let refused = self.held && ui.state_ref::<Why>(id).is_some_and(|w| !w.0.is_empty());
        let o = EditOpts {
            font: f,
            color,
            multiline: self.multiline,
            placeholder: ph,
            readonly: self.readonly,
            filter: self.filter,
            keep: self.multiline && !refused,
            select_all: !self.multiline,
            secret: self.secret,
            sends: self.sends.is_some(),
            ..Default::default()
        };
        let (mut resp, out) = ui.edit_box(id, inner, rect(r.x, r.y, r.w - self.right, r.h), text, &o);
        resp.rect = r;
        let message = self.sends.is_some();
        if let Some(sent) = self.sends {
            *sent = out.sent
        }
        if !self.readonly {
            ui.typed_text(id, r, self.label.text, text, out.editing && !out.commit && !out.cancel, out.commit && !out.cancel, self.held);
            ui.m.typing_message |= message && out.editing && text.trim().is_empty()
        }
        if self.held {
            if out.changed || !ui.has_focus(id) {
                ui.remove_state::<Why>(id);
            }
            if let Some(why) = ui.state_ref::<Why>(id).map(|w| w.0.clone()).filter(|w| !w.is_empty()) {
                ui.field_note(id, r, &why, true, true);
            }
        }
        resp.changed = out.changed;
        resp.began = out.changed;
        resp.ended = out.commit;
        // left with what was refused: as with Esc, its owner has the old text
        resp.cancelled = out.cancel || left;
        if out.editing {
            ui.ring(r, R3);
            if self.multiline && !message && !refused {
                ui.set_hint(tr("ui.text_keeps").text);
            }
        }
        let val = text.clone();
        let a = Attr { tip: self.invalid.unwrap_or(self.a.tip), ..self.a };
        let secret = if self.secret { val.clone() } else { String::new() };
        ui.end_ctl(&a, &resp, self.label.key, self.label.text, if self.multiline { Role::TextArea } else { Role::Field }, false, |n| {
            n.value(val).secret(secret).flag(Flags::READONLY, self.readonly).flag(Flags::MIXED, self.mixed);
        });
        resp
    }
}

/// Search field (C-10): `changed` while typing.
pub struct SearchField<'a> {
    label: Caption<'a>,
    placeholder: &'a str,
    count: Option<usize>,
    once: bool,
    a: Attr<'a>,
}
crate::attrs!(SearchField);
impl<'a> SearchField<'a> {
    pub fn new(label: impl Into<Caption<'a>>) -> Self {
        SearchField { label: label.into(), placeholder: "", count: None, once: false, a: Attr { place: Place::Fill, ..Default::default() } }
    }
    pub fn placeholder(mut self, s: &'a str) -> Self {
        self.placeholder = s;
        self
    }
    /// Escape clears it and leaves it at once: the next key is for what is searched.
    pub fn once(mut self) -> Self {
        self.once = true;
        self
    }
    /// Number of results shown right of the text.
    pub fn count(mut self, n: Option<usize>) -> Self {
        self.count = n;
        self
    }
    pub fn show(self, ui: &mut Ui, text: &mut String) -> Response {
        let t = ui.theme;
        let (r, id) = ui.begin_ctl(&self.a, self.label.key, 160.0, dim::CTL);
        let editing = ui.is_editing(id);
        let enabled = ui.is_enabled();
        let h1 = ui.draw.hair();
        let hov = enabled && ui.over_free(r) && !editing;
        let sf = ui.surface();
        ui.draw.boxed(
            r,
            &crate::render::BoxStyle::new(if enabled { sf.well } else { sf.off })
                .radius(R3)
                .border(h1, if hov { t.line_strong } else { sf.line }),
        );
        ui.draw.icon(rect(r.x + 6.0, r.y, 14.0, r.h), "search", 14.0, if enabled { t.text_3 } else { t.text_4 });
        let mut inner = rect(r.x + 26.0, r.y, r.w - 32.0, r.h);
        let clear = !text.is_empty() && enabled;
        if clear {
            inner.w -= 16.0;
            if let Some(n) = self.count {
                let s = n.to_string();
                let w = ui.draw.text.width(&s, N10).ceil();
                let c = inner.cut_r(w + 2.0);
                ui.draw.text_in(c, &s, N10, t.text_3, Align::Right);
                inner.cut_r(6.0);
            }
        }
        let ph = if self.placeholder.is_empty() { tr("ui.search").text } else { self.placeholder };
        let o = EditOpts { color: if enabled { t.text_1 } else { t.text_4 }, placeholder: ph, ..Default::default() };
        // Escape clears first, then leaves the field.
        let esc = editing && !text.is_empty() && ui.input.peek_key().is_some_and(|k| k.key == Key::Escape);
        if esc && !ui.state_ref::<Box_>(id).is_some_and(|b| b.e.as_ref().is_some_and(|e| e.marked.is_some())) {
            if !self.once {
                ui.input.take(Mods::NONE, Key::Escape);
            }
            text.clear();
        }
        let before = text.clone();
        let (mut resp, out) = ui.edit_box(id, inner, r, text, &o);
        if out.cancel && before.is_empty() {
            text.clear();
        }
        if clear {
            let b = rect(r.r() - 20.0, r.cy() - 9.0, 18.0, 18.0);
            ui.push_scope_id(id, self.label.key);
            if ui.mini_button(b, "close", tr("ui.clear").text, 12.0).clicked {
                text.clear();
                resp.changed = true;
                ui.set_focus(id, false);
            }
            ui.pop_scope();
        }
        resp.changed |= out.changed || esc;
        resp.ended = out.commit;
        if out.editing {
            ui.ring(r, R3);
        }
        let val = text.clone();
        // A name that is only a key says nothing.
        let name = if self.label.text == self.label.key { ph } else { self.label.text };
        ui.end_ctl(&self.a, &resp, self.label.key, name, Role::Field, false, |n| {
            n.value(val);
        });
        resp
    }
}
