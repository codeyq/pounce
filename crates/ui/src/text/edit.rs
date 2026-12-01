//! Text editing model: selection, motions, deletion, undo, IME composition. No drawing, no platform code.
use super::ct;
use std::ops::Range;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    ParaStart,
    ParaEnd,
    DocStart,
    DocEnd,
    PageUp,
    PageDown,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EditCmd {
    /// Move the caret; true extends the selection.
    Move(Motion, bool),
    /// Delete the selection, or the text between the caret and the motion's target.
    Delete(Motion),
    SelectAll,
    Newline,
    Tab,
    BackTab,
    /// Escape.
    Cancel,
    Copy,
    Cut,
    Paste,
    Undo,
    Redo,
    /// Exchange the two graphemes around the caret (⌃T).
    Transpose,
}
/// What the widget has to do after a command.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub changed: bool,
    pub moved: bool,
    /// Put on the clipboard.
    pub copy: Option<String>,
    /// Ask the clipboard for text and call `insert`.
    pub paste: bool,
    /// Return in a single-line editor.
    pub commit: bool,
    pub cancel: bool,
    /// Tab (+1) or back-tab (-1) pressed: move focus.
    pub tab: i32,
}
/// Visual lines of the laid out text, for vertical motion and hit testing.
#[derive(Clone, Default)]
pub struct EditLayout {
    pub lines: Vec<EditLine>,
    pub line_height: f32,
}
#[derive(Clone)]
pub struct EditLine {
    pub range: Range<usize>,
    /// (byte offset relative to range.start, x)
    pub stops: Rc<[(usize, f32)]>,
}
impl EditLine {
    pub fn x_of(&self, byte: usize) -> f32 {
        let b = byte.clamp(self.range.start, self.range.end) - self.range.start;
        let i = self.stops.partition_point(|s| s.0 < b);
        self.stops.get(i).or(self.stops.last()).map_or(0.0, |s| s.1)
    }
    /// Nearest caret position to x.
    pub fn byte_at(&self, x: f32) -> usize {
        let i = self.stops.windows(2).position(|w| x < (w[0].1 + w[1].1) * 0.5).unwrap_or(self.stops.len().saturating_sub(1));
        self.range.start + self.stops.get(i).map_or(0, |s| s.0)
    }
}
impl EditLayout {
    /// Line holding the caret position (the later line at a soft wrap).
    pub fn line_of(&self, byte: usize) -> usize {
        self.lines.iter().rposition(|l| byte >= l.range.start).unwrap_or(0)
    }
    pub fn pos(&self, byte: usize) -> (usize, f32) {
        let l = self.line_of(byte);
        (l, self.lines.get(l).map_or(0.0, |e| e.x_of(byte)))
    }
    pub fn hit(&self, x: f32, y: f32) -> usize {
        if self.lines.is_empty() {
            return 0;
        }
        let l = ((y / self.line_height.max(1.0)).floor().max(0.0) as usize).min(self.lines.len() - 1);
        self.lines[l].byte_at(x)
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Group {
    None,
    Insert,
    Back,
    Fwd,
    Compose,
}
#[derive(Clone)]
struct Snap {
    text: String,
    anchor: usize,
    head: usize,
}
static LIMITS: [AtomicUsize; 2] = [const { AtomicUsize::new(usize::MAX) }; 2];
/// Bytes that a line and a text can have: what is typed or pasted beyond is left out.
pub fn set_text_limits(line: usize, text: usize) {
    LIMITS[0].store(line, Ordering::Relaxed);
    LIMITS[1].store(text, Ordering::Relaxed);
}
/// One editable text.
pub struct Edit {
    pub text: String,
    /// Fixed end of the selection.
    pub anchor: usize,
    /// Moving end (the caret).
    pub head: usize,
    /// IME composition range.
    pub marked: Option<Range<usize>>,
    /// The last insertion did not fit.
    pub cut: bool,
    /// The last insertion held characters that it does not take.
    pub dropped: bool,
    pub multiline: bool,
    /// Accepts only these characters (None = any).
    pub filter: Option<fn(char) -> bool>,
    goal_x: Option<f32>,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    group: Group,
    group_at: usize,
}
impl Edit {
    pub fn new(text: &str) -> Edit {
        Edit {
            text: text.into(),
            anchor: text.len(),
            head: text.len(),
            marked: None,
            cut: false,
            dropped: false,
            multiline: false,
            filter: None,
            goal_x: None,
            undo: vec![],
            redo: vec![],
            group: Group::None,
            group_at: 0,
        }
    }
    pub fn multiline(text: &str) -> Edit {
        Edit { multiline: true, ..Edit::new(text) }
    }
    pub fn sel(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    pub fn has_sel(&self) -> bool {
        self.anchor != self.head
    }
    pub fn selected(&self) -> &str {
        &self.text[self.sel()]
    }
    pub fn select(&mut self, anchor: usize, head: usize) {
        self.anchor = self.floor(anchor);
        self.head = self.floor(head);
        self.goal_x = None;
        self.group = Group::None;
    }
    pub fn select_all(&mut self) {
        self.select(0, self.text.len())
    }
    /// Replace everything from outside (drops undo history when different).
    pub fn set_text(&mut self, s: &str) {
        if self.text == s {
            return;
        }
        self.text = s.into();
        self.anchor = s.len();
        self.head = s.len();
        self.marked = None;
        self.undo.clear();
        self.redo.clear();
        self.group = Group::None;
    }
    fn floor(&self, mut i: usize) -> usize {
        i = i.min(self.text.len());
        while !self.text.is_char_boundary(i) {
            i -= 1;
        }
        i
    }
    fn snap(&mut self, g: Group) {
        let cont = g != Group::None && g == self.group && (g == Group::Compose || self.group_at == self.head) && !self.has_sel();
        if !cont {
            self.undo.push(Snap { text: self.text.clone(), anchor: self.anchor, head: self.head });
            if self.undo.len() > 256 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.group = g;
    }
    fn clean(&self, s: &str) -> String {
        let keep = |c: &char| (self.multiline && *c == '\n') || (!c.is_control() && self.filter.is_none_or(|f| f(*c)));
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        if self.multiline {
            s.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(keep).collect()
        } else {
            s.chars().map(|c| if c == '\n' || c == '\t' { ' ' } else { c }).filter(keep).collect()
        }
    }
    /// What of a text still fits (`set_text_limits`) in place of `r`.
    fn fit(&self, mut s: String, r: &Range<usize>) -> String {
        let room = LIMITS[self.multiline as usize].load(Ordering::Relaxed).saturating_sub(self.text.len() - r.len());
        let mut n = room.min(s.len());
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        s.truncate(n);
        s
    }
    /// Insert text at the selection (typing, paste, IME commit). Replaces the composition or `replace` when present.
    pub fn insert(&mut self, s: &str, replace: Option<Range<usize>>) -> bool {
        self.dropped = self.filter.is_some_and(|f| s.chars().any(|c| !c.is_control() && !f(c)));
        let s = self.clean(s);
        let composing = self.marked.is_some();
        let r = replace.or_else(|| self.marked.take()).unwrap_or_else(|| self.sel());
        let r = self.floor(r.start)..self.floor(r.end.max(r.start));
        let whole = s.len();
        let s = self.fit(s, &r);
        self.cut = s.len() < whole;
        if s.is_empty() && r.is_empty() {
            self.marked = None;
            return false;
        }
        if composing {
            // The snapshot was taken when the composition started.
            self.group = Group::None;
        } else {
            let typing = s.chars().count() == 1 && !s.chars().all(char::is_whitespace);
            self.snap(if typing && r.is_empty() { Group::Insert } else { Group::None });
        }
        self.marked = None;
        self.text.replace_range(r.clone(), &s);
        self.head = r.start + s.len();
        self.anchor = self.head;
        self.group_at = self.head;
        self.goal_x = None;
        true
    }
    /// IME composition update. `sel` is the selection inside the marked text (bytes).
    pub fn set_marked(&mut self, s: &str, sel: Range<usize>, replace: Option<Range<usize>>) -> bool {
        let s = self.clean(s);
        let r = replace.or_else(|| self.marked.clone()).unwrap_or_else(|| self.sel());
        let r = self.floor(r.start)..self.floor(r.end.max(r.start));
        if self.marked.is_none() {
            self.snap(Group::Compose);
        }
        self.text.replace_range(r.clone(), &s);
        let at = r.start;
        self.marked = (!s.is_empty()).then(|| at..at + s.len());
        self.anchor = self.floor(at + sel.start.min(s.len()));
        self.head = self.floor(at + sel.end.min(s.len()));
        if s.is_empty() {
            // Cancelled composition: forget the snapshot when nothing changed.
            if self.undo.last().is_some_and(|u| u.text == self.text) {
                self.undo.pop();
            }
            self.group = Group::None;
        }
        self.goal_x = None;
        true
    }
    /// Accept the composition as typed.
    pub fn unmark(&mut self) {
        if self.marked.take().is_some() {
            self.group = Group::None;
            self.anchor = self.head;
        }
    }
    fn target(&mut self, m: Motion, lay: Option<&EditLayout>) -> usize {
        let h = self.head;
        match m {
            Motion::Left => {
                let g = ct::graphemes(&self.text[self.para(h).start..h]);
                let base = self.para(h).start;
                if g.len() >= 2 { base + g[g.len() - 2] } else { self.text[..h].char_indices().next_back().map_or(0, |c| c.0) }
            }
            Motion::Right => {
                let end = self.para(h).end;
                if h >= end {
                    self.text[h..].chars().next().map_or(h, |c| h + c.len_utf8())
                } else {
                    h + ct::graphemes(&self.text[h..end]).get(1).copied().unwrap_or(0)
                }
            }
            Motion::WordLeft => ct::words(&self.text).iter().rev().find(|(r, w)| *w && r.start < h).map_or(0, |(r, _)| r.start),
            Motion::WordRight => ct::words(&self.text).iter().find(|(r, w)| *w && r.end > h).map_or(self.text.len(), |(r, _)| r.end),
            Motion::DocStart => 0,
            Motion::DocEnd => self.text.len(),
            Motion::ParaStart => self.para(h).start,
            Motion::ParaEnd => self.para(h).end,
            Motion::LineStart => lay.filter(|l| !l.lines.is_empty()).map_or(self.para(h).start, |l| l.lines[l.line_of(h)].range.start),
            Motion::LineEnd => match lay.filter(|l| !l.lines.is_empty()) {
                Some(l) => {
                    let i = l.line_of(h);
                    let r = &l.lines[i].range;
                    // At a soft wrap stay on this visual line.
                    if i + 1 < l.lines.len() && l.lines[i + 1].range.start == r.end && r.end > r.start {
                        self.text[..r.end].char_indices().next_back().map_or(r.end, |c| c.0)
                    } else {
                        r.end
                    }
                }
                None => self.para(h).end,
            },
            Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown => {
                let step = match m {
                    Motion::Up => -1i64,
                    Motion::Down => 1,
                    Motion::PageUp => -10,
                    _ => 10,
                };
                let Some(l) = lay.filter(|l| self.multiline && !l.lines.is_empty()) else {
                    return if step < 0 { 0 } else { self.text.len() };
                };
                let (i, x) = l.pos(h);
                let x = *self.goal_x.get_or_insert(x);
                let t = i as i64 + step;
                if t < 0 {
                    0
                } else if t >= l.lines.len() as i64 {
                    if step > 1 && i + 1 < l.lines.len() { l.lines.last().unwrap().byte_at(x) } else { self.text.len() }
                } else {
                    let b = l.lines[t as usize].byte_at(x);
                    // Do not land on the next visual line at a soft wrap.
                    let r = &l.lines[t as usize].range;
                    if b == r.end && b > r.start && (t as usize + 1) < l.lines.len() && l.lines[t as usize + 1].range.start == r.end {
                        self.text[..b].char_indices().next_back().map_or(b, |c| c.0)
                    } else {
                        b
                    }
                }
            }
        }
    }
    /// Paragraph (hard line) around a byte offset, without its line break.
    pub fn para(&self, at: usize) -> Range<usize> {
        let s = self.text[..at].rfind('\n').map_or(0, |i| i + 1);
        let e = self.text[at..].find('\n').map_or(self.text.len(), |i| at + i);
        s..e
    }
    /// Word (or run of separators) around a byte offset.
    pub fn word_at(&self, at: usize) -> Range<usize> {
        let w = ct::words(&self.text);
        w.iter().find(|(r, _)| r.contains(&at)).or(w.last()).map_or(0..0, |(r, _)| r.clone())
    }
    pub fn apply(&mut self, cmd: EditCmd, lay: Option<&EditLayout>) -> Outcome {
        let mut o = Outcome::default();
        if self.marked.is_some() && !matches!(cmd, EditCmd::Copy) {
            self.unmark();
        }
        match cmd {
            EditCmd::Move(m, extend) => {
                let vertical = matches!(m, Motion::Up | Motion::Down | Motion::PageUp | Motion::PageDown);
                if !vertical {
                    self.goal_x = None;
                }
                let old = (self.anchor, self.head);
                if !extend && self.has_sel() && matches!(m, Motion::Left | Motion::Right) {
                    let s = self.sel();
                    self.head = if m == Motion::Left { s.start } else { s.end };
                } else {
                    self.head = self.target(m, lay);
                }
                if !extend {
                    self.anchor = self.head;
                }
                self.group = Group::None;
                o.moved = old != (self.anchor, self.head);
            }
            EditCmd::Delete(m) => {
                let r = if self.has_sel() {
                    self.sel()
                } else {
                    let h = self.head;
                    let mut t = self.target(m, lay);
                    // ⌘⌫ at the start of a line deletes the line break.
                    if t == h && h > 0 && matches!(m, Motion::LineStart | Motion::ParaStart) {
                        t = h - 1;
                    }
                    if t == h && matches!(m, Motion::LineEnd | Motion::ParaEnd) && h < self.text.len() {
                        t = self.text[h..].chars().next().map_or(h, |c| h + c.len_utf8());
                    }
                    h.min(t)..h.max(t)
                };
                if !r.is_empty() {
                    let g = match m {
                        Motion::Left if !self.has_sel() => Group::Back,
                        Motion::Right if !self.has_sel() => Group::Fwd,
                        _ => Group::None,
                    };
                    self.snap(g);
                    self.text.replace_range(r.clone(), "");
                    self.head = r.start;
                    self.anchor = r.start;
                    self.group_at = r.start;
                    o.changed = true;
                }
                self.goal_x = None;
            }
            EditCmd::SelectAll => {
                self.select_all();
                o.moved = true;
            }
            EditCmd::Newline => {
                if self.multiline {
                    o.changed = self.insert("\n", None)
                } else {
                    o.commit = true
                }
            }
            EditCmd::Tab => o.tab = 1,
            EditCmd::BackTab => o.tab = -1,
            EditCmd::Cancel => o.cancel = true,
            EditCmd::Copy => {
                if self.has_sel() {
                    o.copy = Some(self.selected().into());
                }
            }
            EditCmd::Cut => {
                if self.has_sel() {
                    o.copy = Some(self.selected().into());
                    o.changed = self.apply(EditCmd::Delete(Motion::Left), lay).changed;
                }
            }
            EditCmd::Paste => o.paste = true,
            EditCmd::Undo => o.changed = self.step(true),
            EditCmd::Redo => o.changed = self.step(false),
            EditCmd::Transpose => {
                let p = self.para(self.head);
                let g = ct::graphemes(&self.text[p.clone()]);
                let rel = self.head - p.start;
                if let Some(i) = g.iter().position(|b| *b == rel).filter(|_| g.len() > 2 && rel > 0) {
                    let i = i.min(g.len() - 2);
                    let (a, b, c) = (p.start + g[i - 1], p.start + g[i], p.start + g[i + 1]);
                    self.snap(Group::None);
                    let s = format!("{}{}", &self.text[b..c], &self.text[a..b]);
                    self.text.replace_range(a..c, &s);
                    self.head = c;
                    self.anchor = c;
                    o.changed = true;
                }
            }
        }
        o
    }
    fn step(&mut self, undo: bool) -> bool {
        let (from, to) = if undo { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some(s) = from.pop() else { return false };
        to.push(Snap { text: std::mem::replace(&mut self.text, s.text), anchor: self.anchor, head: self.head });
        (self.anchor, self.head) = (s.anchor, s.head);
        self.group = Group::None;
        self.goal_x = None;
        true
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use EditCmd::*;
    use Motion::*;
    fn typ(e: &mut Edit, s: &str) {
        for c in s.chars() {
            e.insert(&c.to_string(), None);
        }
    }
    #[test]
    fn typing_and_undo_groups() {
        let mut e = Edit::new("");
        typ(&mut e, "hello");
        typ(&mut e, " ");
        typ(&mut e, "world");
        assert_eq!(e.text, "hello world");
        assert!(e.apply(Undo, None).changed);
        assert_eq!(e.text, "hello ");
        e.apply(Undo, None);
        assert_eq!(e.text, "hello");
        e.apply(Undo, None);
        assert_eq!(e.text, "");
        assert!(!e.apply(Undo, None).changed);
        for _ in 0..3 {
            e.apply(Redo, None);
        }
        assert_eq!(e.text, "hello world");
        e.apply(Move(Left, false), None);
        typ(&mut e, "X");
        assert!(!e.can_redo());
        assert_eq!(e.text, "hello worlXd");
    }
    #[test]
    fn motions() {
        let mut e = Edit::new("one two, 三四五 👩‍👩‍👧!");
        e.select(0, 0);
        e.apply(Move(WordRight, false), None);
        assert_eq!(e.head, 3);
        e.apply(Move(WordRight, true), None);
        assert_eq!(e.selected(), " two");
        e.apply(Move(Right, false), None);
        assert_eq!((e.anchor, e.head), (7, 7));
        e.apply(Move(DocEnd, false), None);
        e.apply(Move(Left, false), None);
        e.apply(Delete(Left), None);
        assert_eq!(e.text, "one two, 三四五 !");
        e.apply(Move(WordLeft, false), None);
        assert!(e.head >= 9 && e.head < 18, "{}", e.head);
        e.apply(SelectAll, None);
        assert_eq!(e.apply(Cut, None).copy.unwrap(), "one two, 三四五 !");
        assert_eq!(e.text, "");
    }
    #[test]
    fn single_line_rules() {
        let mut e = Edit::new("ab");
        assert!(e.insert("x\ny\tz\u{7}", None));
        assert_eq!(e.text, "abx y z");
        assert!(e.apply(Newline, None).commit);
        assert_eq!(e.apply(Tab, None).tab, 1);
        e.filter = Some(|c| c.is_ascii_digit());
        assert!(!e.insert("q", None));
        e.insert("a1b2", None);
        assert_eq!(e.text, "abx y z12");
    }
    #[test]
    fn ime_composition() {
        let mut e = Edit::new("颜");
        e.set_marked("se", 2..2, None);
        assert_eq!((e.text.as_str(), e.marked.clone()), ("颜se", Some(3..5)));
        e.set_marked("se'", 3..3, None);
        e.set_marked("色", 3..3, None);
        assert_eq!(e.text, "颜色");
        e.insert("色彩", None);
        assert_eq!((e.text.as_str(), e.marked.clone(), e.head), ("颜色彩", None, 9));
        // One undo step removes the whole composition.
        e.apply(Undo, None);
        assert_eq!(e.text, "颜");
        // Cancelled composition leaves no trace.
        e.set_marked("x", 1..1, None);
        e.set_marked("", 0..0, None);
        assert_eq!((e.text.as_str(), e.marked.clone()), ("颜", None));
        assert_eq!(e.undo.len(), 0);
        // Commit replacing an explicit range (accent menu, reconversion).
        let mut e = Edit::new("cafe");
        e.insert("é", Some(3..4));
        assert_eq!(e.text, "café");
        // Moving the caret accepts the composition.
        e.set_marked("ni", 2..2, None);
        e.apply(Move(Left, false), None);
        assert_eq!((e.text.as_str(), e.marked.clone()), ("caféni", None));
    }
    #[test]
    fn vertical_motion() {
        let mut e = Edit::multiline("aaaa\nb\ncccc");
        let stop = |n: usize| -> Rc<[(usize, f32)]> { (0..=n).map(|i| (i, i as f32 * 10.0)).collect::<Vec<_>>().into() };
        let lay = EditLayout {
            lines: vec![
                EditLine { range: 0..4, stops: stop(4) },
                EditLine { range: 5..6, stops: stop(1) },
                EditLine { range: 7..11, stops: stop(4) },
            ],
            line_height: 10.0,
        };
        e.select(3, 3);
        e.apply(Move(Down, false), Some(&lay));
        assert_eq!(e.head, 6);
        e.apply(Move(Down, false), Some(&lay));
        assert_eq!(e.head, 10);
        e.apply(Move(Up, true), Some(&lay));
        assert_eq!(e.sel(), 6..10);
        e.apply(Move(LineStart, false), Some(&lay));
        assert_eq!(e.head, 5);
        e.apply(Move(Down, false), Some(&lay));
        e.apply(Move(Down, false), Some(&lay));
        assert_eq!(e.head, 11);
        assert_eq!(lay.hit(24.0, 25.0), 9);
        assert_eq!(lay.hit(26.0, -5.0), 3);
        e.apply(Newline, Some(&lay));
        assert!(e.text.ends_with("cccc\n"));
        e.apply(Delete(LineStart), None);
        assert!(e.text.ends_with("cccc"));
    }
    #[test]
    fn words_and_transpose() {
        let e = Edit::new("foo  bar");
        assert_eq!(e.word_at(1), 0..3);
        assert_eq!(e.word_at(6), 5..8);
        let mut e = Edit::new("teh");
        e.select(2, 2);
        e.apply(Transpose, None);
        assert_eq!(e.text, "the");
    }
}
