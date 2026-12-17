//! Commands are declared once (G-69) and reused by buttons, menus, the menu bar, the palette, tooltips, shortcuts, scripts and the
//! automation tree. One key combination is one command everywhere (G-14); only text being typed and an open menu come before it.
use super::grammar;
use super::input::{Key, Mods, Shortcut};
use super::{Id, Role, Ui};
use crate::i18n::{Lang, lang};
use crate::render::Align;
use crate::theme::*;
use pn_base::rect;
use std::collections::{HashMap, VecDeque};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum CmdKind {
    #[default]
    Action,
    /// Shows an on/off state.
    Toggle,
    /// Quasimode (G-55): acts at the pointer while its key is held, tapping acts at the playhead.
    Hold,
    /// Acts when its key is pressed (Space, C, P, H); released after a hold or used for a drag, the action is taken back (G-56).
    Eager,
}
/// Declaration of a command. Build with `cmd(...)` in a const table.
#[derive(Copy, Clone, Debug)]
pub struct CmdDef {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    /// Longer description for tooltips and the palette.
    pub desc_en: &'static str,
    pub desc_zh: &'static str,
    pub icon: &'static str,
    /// Default shortcuts: "cmd+shift+z, f5".
    pub keys: &'static str,
    pub kind: CmdKind,
    /// Honours key repeat.
    pub repeat: bool,
    /// Extra words for the palette.
    pub words: &'static str,
    /// Not listed in the palette.
    pub hidden: bool,
    /// An eager command that is no momentary state: a long press is the command too, only a use of the held key takes it back.
    pub lasts: bool,
    /// Icon and names while its key is held, when that does something else than the command (GT-5).
    pub held: Option<(&'static str, &'static str, &'static str)>,
    /// What it acts on, in the words of the specification: menus of objects are chosen by it.
    pub acts: &'static str,
}
pub const fn cmd(id: &'static str, en: &'static str, zh: &'static str) -> CmdDef {
    CmdDef {
        id,
        en,
        zh,
        desc_en: "",
        desc_zh: "",
        icon: "",
        keys: "",
        kind: CmdKind::Action,
        repeat: false,
        words: "",
        hidden: false,
        lasts: false,
        held: None,
        acts: "",
    }
}
impl CmdDef {
    pub const fn acts(self, acts: &'static str) -> CmdDef {
        CmdDef { acts, ..self }
    }
    pub const fn key(self, keys: &'static str) -> CmdDef {
        CmdDef { keys, ..self }
    }
    pub const fn icon(self, icon: &'static str) -> CmdDef {
        CmdDef { icon, ..self }
    }
    pub const fn desc(self, desc_en: &'static str, desc_zh: &'static str) -> CmdDef {
        CmdDef { desc_en, desc_zh, ..self }
    }
    pub const fn toggle(self) -> CmdDef {
        CmdDef { kind: CmdKind::Toggle, ..self }
    }
    pub const fn hold(self) -> CmdDef {
        CmdDef { kind: CmdKind::Hold, ..self }
    }
    /// A held command whose held state has an icon and a name of its own.
    pub const fn hold_as(self, icon: &'static str, en: &'static str, zh: &'static str) -> CmdDef {
        CmdDef { kind: CmdKind::Hold, held: Some((icon, en, zh)), ..self }
    }
    pub const fn lasting(self) -> CmdDef {
        CmdDef { lasts: true, ..self }
    }
    pub const fn eager(self) -> CmdDef {
        CmdDef { kind: CmdKind::Eager, ..self }
    }
    pub const fn repeat(self) -> CmdDef {
        CmdDef { repeat: true, ..self }
    }
    pub const fn words(self, words: &'static str) -> CmdDef {
        CmdDef { words, ..self }
    }
    pub const fn hidden(self) -> CmdDef {
        CmdDef { hidden: true, ..self }
    }
    pub fn name(&self) -> &'static str {
        crate::i18n::command(self.id, self.en, self.zh)
    }
    /// Description in the current language.
    pub fn help(&self) -> &'static str {
        crate::i18n::pick(self.desc_en, self.desc_zh)
    }
}
/// Run-time state of a command.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CmdState {
    /// Why it is unavailable now.
    pub reason: Option<String>,
    pub on: Option<bool>,
    /// Replaces the name ("Undo move clip").
    pub label: Option<String>,
    /// What it does over time (`Choice::curve`).
    pub curve: Option<std::sync::Arc<[f32]>>,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CmdPhase {
    /// Run it.
    Press,
    /// The key of a quasimode went down: it acts at the pointer from now on.
    Begin,
    /// The key was only tapped: do the same thing at the playhead.
    Tap,
    /// The quasimode ended.
    End,
    /// Take an eager action back: its key turned out to be held for something else.
    Revert,
}
/// Command registry and keymap.
#[derive(Default)]
pub struct Commands {
    defs: Vec<CmdDef>,
    index: HashMap<&'static str, usize>,
    keys: Vec<Vec<Shortcut>>,
    state: Vec<CmdState>,
    /// Why they are for nothing where the window is now, whatever else is said of them.
    barred: Vec<Option<String>>,
    by_key: HashMap<Shortcut, usize>,
    stale: bool,
    /// Counts the changes of keys.
    rev: u64,
    /// Keys that a profile of controls of the person has on the page that is shown (`Ui::set_device_keys`): there they are not the commands'.
    taken: Vec<Shortcut>,
    /// Keys that never come to the window (`set_never`): the system keeps them, or the menu bar does what they say first. No command has one.
    never: Vec<Shortcut>,
}
impl Commands {
    /// Add or replace declarations.
    pub fn register(&mut self, defs: &[CmdDef]) {
        for d in defs {
            let keys = parse_keys(d.keys);
            match self.index.get(d.id) {
                Some(i) => {
                    self.defs[*i] = *d;
                    self.keys[*i] = keys;
                }
                None => {
                    self.index.insert(d.id, self.defs.len());
                    self.defs.push(*d);
                    self.keys.push(keys);
                    self.state.push(CmdState::default());
                    self.barred.push(None);
                }
            }
        }
        self.stale = true;
        self.rev += 1;
    }
    /// Changes with every change of keys: whoever keeps something of the keymap looks again.
    pub fn revision(&self) -> u64 {
        self.rev
    }
    pub fn get(&self, id: &str) -> Option<&CmdDef> {
        self.index.get(id).map(|i| &self.defs[*i])
    }
    pub fn iter(&self) -> impl Iterator<Item = &CmdDef> {
        self.defs.iter()
    }
    pub fn len(&self) -> usize {
        self.defs.len()
    }
    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }
    pub fn state(&self, id: &str) -> CmdState {
        let Some(i) = self.index.get(id) else { return CmdState::default() };
        let mut s = self.state[*i].clone();
        if self.barred[*i].is_some() {
            s.reason = self.barred[*i].clone()
        }
        s
    }
    /// Ok = available, Err(reason) = unavailable.
    pub fn enable(&mut self, id: &str, e: Result<(), &str>) {
        if let Some(i) = self.index.get(id) {
            let s = &mut self.state[*i].reason;
            match e {
                Ok(()) => *s = None,
                Err(r) if s.as_deref() != Some(r) => *s = Some(r.into()),
                _ => {}
            }
        }
    }
    /// Some: it is for nothing where the window is now, and this is why, whatever `enable` says meanwhile. None: as `enable` says.
    pub fn bar(&mut self, id: &str, why: Option<&str>) {
        if let Some(i) = self.index.get(id) {
            let b = &mut self.barred[*i];
            if b.as_deref() != why {
                *b = why.map(str::to_string)
            }
        }
    }
    pub fn barred(&self, id: &str) -> bool {
        self.index.get(id).is_some_and(|i| self.barred[*i].is_some())
    }
    pub fn set_on(&mut self, id: &str, on: bool) {
        if let Some(i) = self.index.get(id) {
            self.state[*i].on = Some(on);
        }
    }
    pub fn curve(&self, id: &str) -> Option<std::sync::Arc<[f32]>> {
        self.index.get(id).and_then(|i| self.state[*i].curve.clone())
    }
    pub fn has_curve(&self, id: &str) -> bool {
        self.index.get(id).is_some_and(|i| self.state[*i].curve.is_some())
    }
    /// What it does over time, 0..1 at even steps (`Choice::curve`).
    pub fn set_curve(&mut self, id: &str, curve: std::sync::Arc<[f32]>) {
        if let Some(i) = self.index.get(id) {
            self.state[*i].curve = Some(curve);
        }
    }
    pub fn set_label(&mut self, id: &str, label: Option<&str>) {
        if let Some(i) = self.index.get(id) {
            if self.state[*i].label.as_deref() != label {
                self.state[*i].label = label.map(str::to_string);
            }
        }
    }
    pub fn reason(&self, id: &str) -> Option<&str> {
        self.index.get(id).and_then(|i| self.barred[*i].as_deref().or(self.state[*i].reason.as_deref()))
    }
    pub fn is_on(&self, id: &str) -> bool {
        self.index.get(id).is_some_and(|i| self.state[*i].on == Some(true))
    }
    /// Name shown to the user.
    pub fn label(&self, id: &str) -> String {
        match self.index.get(id) {
            Some(i) => self.state[*i].label.clone().unwrap_or_else(|| self.defs[*i].name().into()),
            None => id.into(),
        }
    }
    pub fn shortcuts(&self, id: &str) -> &[Shortcut] {
        self.index.get(id).map_or(&[], |i| &self.keys[*i])
    }
    /// The key that is shown beside the command, where a menu, a tooltip or the menu bar names one: the first that is the command's here.
    pub fn shortcut(&self, id: &str) -> Option<Shortcut> {
        self.shortcuts(id).iter().copied().find(|s| self.free(*s))
    }
    /// The key is the commands' where the window is now: no profile of the person's has it on the page that is shown.
    pub fn free(&self, s: Shortcut) -> bool {
        !self.taken.contains(&s)
    }
    /// The keys that never come to the window, as the application knows them; `audit` holds the keymap to them (G-14).
    pub fn set_never(&mut self, keys: Vec<Shortcut>) {
        self.never = keys
    }
    pub fn never(&self) -> &[Shortcut] {
        &self.never
    }
    fn take_keys(&mut self, keys: Vec<Shortcut>) {
        if self.taken != keys {
            self.taken = keys;
            self.rev += 1;
        }
    }
    /// User keymap: replace the shortcuts of a command.
    pub fn bind(&mut self, id: &str, keys: Vec<Shortcut>) {
        if let Some(i) = self.index.get(id) {
            if self.keys[*i] != keys {
                self.keys[*i] = keys;
                self.stale = true;
                self.rev += 1;
            }
        }
    }
    pub fn bind_default(&mut self, id: &str) {
        if let Some(i) = self.index.get(id) {
            self.bind(id, parse_keys(self.defs[*i].keys));
        }
    }
    /// Command bound to a key combination.
    pub fn lookup(&mut self, s: Shortcut) -> Option<&CmdDef> {
        if self.stale {
            self.by_key.clear();
            for (i, k) in self.keys.iter().enumerate() {
                for k in k {
                    self.by_key.entry(*k).or_insert(i);
                }
            }
            self.stale = false;
        }
        self.by_key.get(&s).map(|i| &self.defs[*i])
    }
    /// Key combinations bound twice: (shortcut, first id, second id).
    pub fn conflicts(&self) -> Vec<(Shortcut, &'static str, &'static str)> {
        let mut seen: HashMap<Shortcut, &'static str> = HashMap::new();
        let mut out = vec![];
        for (i, k) in self.keys.iter().enumerate() {
            for k in k {
                match seen.get(k) {
                    Some(o) => out.push((*k, *o, self.defs[i].id)),
                    None => {
                        seen.insert(*k, self.defs[i].id);
                    }
                }
            }
        }
        out
    }
}
fn parse_keys(s: &str) -> Vec<Shortcut> {
    s.split(", ").filter(|k| !k.is_empty()).filter_map(Shortcut::parse).collect()
}

#[derive(Default)]
pub(crate) struct CmdRun {
    queue: VecDeque<Run>,
    cur: Option<(String, CmdPhase)>,
    /// Whose `cur` is.
    by: u32,
    taken: bool,
    held: Option<Held>,
    last: Option<String>,
    /// Ran since they were asked for.
    used: Vec<String>,
    /// Runs in the next pass.
    later: Option<&'static str>,
    /// Keys that profiles of controls have on the page that is shown (`set_device_keys`), those of them that are down, and what they did since the window
    /// looked (`take_device_keys`).
    device: Vec<DeviceKey>,
    device_down: Vec<(Key, Shortcut)>,
    device_moved: Vec<(Shortcut, bool)>,
    /// A control is learnt for the person (`set_learn_keys`): the next key that is pressed is a control too.
    learn: bool,
    /// Esc ended the learning (`take_learn_end`).
    learn_ended: bool,
    /// The window shows something more fleeting than a learning (`set_esc_first`).
    esc_first: bool,
}
/// A key that a profile of controls has on the page that is shown (hw-hid): a key of the keyboard, or of a macro pad that types keys. The Mac gives it to the
/// window as every key; it goes to the profile and not to the keymap, after what is typed into a field and an open menu or question.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceKey {
    pub key: Shortcut,
    /// The person put it there: it comes before the command that the keymap gives the key. Else it is had only where the keymap gives the key none.
    pub own: bool,
    /// Held, it comes again at the rate of the system (steps, nudges); else a held key is one press.
    pub repeat: bool,
    /// What it does, as the window says it.
    pub does: String,
    pub profile: String,
}
/// A command that was run, and by whom.
struct Run {
    id: String,
    phase: CmdPhase,
    by: u32,
}
impl CmdRun {
    /// Who holds a key of a quasimode.
    pub fn held_by(&self) -> Option<u32> {
        self.held.as_ref().map(|h| h.by)
    }
    /// A command of the person is carried out in this pass, or is still to be.
    pub fn waits_for_person(&self) -> bool {
        self.queue.iter().any(|c| c.by == 0) || self.cur.is_some() && self.by == 0
    }
    /// Who ran the next command.
    pub fn next_by(&self) -> Option<u32> {
        self.queue.front().map(|c| c.by)
    }
}
struct Held {
    cmd: String,
    key: Key,
    since: f64,
    used: bool,
    eager: bool,
    by: u32,
}

/// Seconds that an answer stays.
const ANSWER: f64 = 5.0;
impl Ui {
    /// Run a command (button, menu, script, agent). An unavailable command explains itself instead.
    pub fn run(&mut self, id: &str) {
        self.run_phase(id, CmdPhase::Press);
    }
    /// `[` or `]` on what has the keyboard, whatever key they have now.
    pub(crate) fn step_now(&mut self, up: bool) {
        let id = if up { "object.nudgeForward" } else { "object.nudgeBack" };
        if self.part_is_subject(id) {
            self.m.cmd.later = Some(id);
        } else {
            self.run(id);
        }
    }
    /// Commands that were started since the last call, by a key, a menu, a button or the palette.
    pub fn take_used(&mut self) -> Vec<String> {
        std::mem::take(&mut self.m.cmd.used)
    }
    fn run_phase(&mut self, id: &str, p: CmdPhase) -> bool {
        if matches!(p, CmdPhase::Press | CmdPhase::Begin) {
            if let Some(r) = self.cmds.reason(id).map(str::to_string) {
                let text = format!("{} · {r}", self.cmds.label(id));
                self.say(&text);
                self.held_back(format!("{id} is unavailable: {r}"));
                return false;
            }
            self.m.cmd.last = Some(id.into());
            if self.m.cmd.used.len() < 64 {
                self.m.cmd.used.push(id.into())
            }
        }
        let by = self.m.doer.by;
        self.m.cmd.queue.push_back(Run { id: id.into(), phase: p, by });
        self.relayout = true;
        self.out.repaint = true;
        true
    }
    /// Did this command arrive in this pass? Consumes it. Menus, buttons and taps count as running it.
    pub fn command(&mut self, id: &str) -> bool {
        matches!(self.m.cmd.cur.as_ref(), Some((c, CmdPhase::Press | CmdPhase::Tap)) if c == id) && self.command_phase(id).is_some()
    }
    /// Like `command` including the phases of quasimodes.
    pub fn command_phase(&mut self, id: &str) -> Option<CmdPhase> {
        let c = self.m.cmd.cur.as_ref()?;
        if c.0 != id {
            return None;
        }
        self.m.cmd.taken = true;
        self.m.cmd.cur.take().map(|c| c.1)
    }
    /// The command of this pass, consumed, whatever it is.
    pub fn any_command(&mut self) -> Option<(String, CmdPhase)> {
        self.m.cmd.taken |= self.m.cmd.cur.is_some();
        self.m.cmd.cur.take()
    }
    /// Look at the command of this pass.
    pub fn peek_command(&self) -> Option<(&str, CmdPhase)> {
        self.m.cmd.cur.as_ref().map(|c| (c.0.as_str(), c.1))
    }
    /// A command of this request has not been delivered yet.
    pub fn commands_waiting(&self, by: u32) -> bool {
        let c = &self.m.cmd;
        c.queue.iter().any(|x| x.by == by) || c.cur.is_some() && c.by == by
    }
    /// Most recently run command.
    pub fn last_command(&self) -> Option<&str> {
        self.m.cmd.last.as_deref()
    }
    /// A quasimode is being held right now.
    pub fn quasimode(&self, id: &str) -> bool {
        self.m.cmd.held.as_ref().is_some_and(|h| h.cmd == id)
    }
    /// The held quasimode did something (a press); its release is no tap any more.
    pub fn use_quasimode(&mut self) {
        if let Some(h) = &mut self.m.cmd.held {
            if !h.used {
                h.used = true;
                if h.eager {
                    let id = h.cmd.clone();
                    self.run_phase(&id, CmdPhase::Revert);
                }
            }
        }
    }
    pub(crate) fn begin_commands(&mut self) {
        if let Some(c) = self.input.command.take() {
            self.run(&c);
        }
        self.m.cmd.taken = false;
        self.m.plate = None;
        // a command that no event brought (an agent, a late answer): what is being typed comes first
        let first = match self.m.cmd.queue.front() {
            Some(c) if matches!(c.phase, CmdPhase::Press | CmdPhase::Begin) && !self.is_safe(&c.id) => self.settle_first(),
            _ => Some(true),
        };
        let next = if first.is_some() { self.m.cmd.queue.pop_front() } else { None };
        self.m.cmd.cur = None;
        if let Some(c) = next {
            self.m.cmd.by = c.by;
            (self.m.doer.by, self.m.doer.at) = (c.by, self.frame_no());
            if first == Some(false) && c.by == 0 {
                self.leave_refused();
                self.m.cmd.cur = Some((c.id, c.phase));
            } else if first == Some(true) {
                self.m.cmd.cur = Some((c.id, c.phase));
            } else {
                self.held_back_by_field();
                let text = format!("{} · {}", self.cmds.label(&c.id), crate::i18n::tr("ui.typing_first"));
                self.say(&text);
            }
        }
        // the pointer by keys belongs to no panel: it begins and ends before any of them looks
        if self.m.cmd.cur.as_ref().is_some_and(|c| c.0 == super::keypoint::KEY_POINTER) {
            self.m.cmd.cur = None;
            self.toggle_key_pointer();
        }
        // (nor does a right press where the pointer is: what lies there opens its menu)
        if self.m.cmd.cur.as_ref().is_some_and(|c| c.0 == super::keypoint::POINTER_MENU) {
            self.m.cmd.cur = None;
            if !self.menu_at_pointer() {
                self.say(crate::i18n::tr("ui.no_pointer").text);
            }
        }
        // Release of a held key.
        let up = matches!((self.input.key_up, &self.m.cmd.held), (Some((k, _)), Some(h)) if h.key == k);
        if up || !self.input.window_focused {
            if let Some(h) = self.m.cmd.held.take() {
                let long = self.input.time - h.since > grammar::HOLD as f64;
                let lasts = self.cmds.get(&h.cmd).is_some_and(|d| d.lasts);
                let phase = match (h.eager, h.used, (long || !up) && !lasts) {
                    (true, false, true) => Some(CmdPhase::Revert),
                    (true, _, _) => None,
                    (false, false, false) => Some(CmdPhase::Tap),
                    (false, _, _) => Some(CmdPhase::End),
                };
                if let Some(p) = phase {
                    self.run_phase(&h.cmd, p);
                }
                self.relayout = true;
            }
        }
    }
    /// The keys that profiles of controls have on the page that is shown, whatever they had before. A key that is down when it goes stays down for its release.
    pub fn set_device_keys(&mut self, keys: Vec<DeviceKey>) {
        // (only the person's come before a command: another's is had where no command has the key)
        self.cmds.take_keys(keys.iter().filter(|d| d.own).map(|d| d.key).collect());
        self.m.cmd.device = keys
    }
    /// While a control is learnt for the person, the next key that is pressed goes to the controls (`take_device_keys`), whatever it does otherwise: a key is
    /// learnt as every control is. Esc is learnt never: it ends the learning (`take_learn_end`), a momentary state, before it would go one level up (G-26).
    pub fn set_learn_keys(&mut self, on: bool) {
        self.m.cmd.learn = on
    }
    /// The window shows something more fleeting than a learning (a preview, the keyboard overview): Esc closes that first, as the window does, and the next
    /// Esc ends the learning (G-26).
    pub fn set_esc_first(&mut self, on: bool) {
        self.m.cmd.esc_first = on
    }
    /// Esc ended the learning since the last call: nothing is learnt, and the application ends it and says so. That Esc went nowhere else.
    pub fn take_learn_end(&mut self) -> bool {
        std::mem::take(&mut self.m.cmd.learn_ended)
    }
    pub fn device_keys(&self) -> &[DeviceKey] {
        &self.m.cmd.device
    }
    /// The profile's key that this key is now, if it is one: the person's always, another only where the keymap gives the key no command.
    pub fn device_key(&mut self, s: Shortcut) -> Option<DeviceKey> {
        let d = self.m.cmd.device.iter().find(|d| d.key == s)?.clone();
        (d.own || self.cmds.lookup(s).is_none()).then_some(d)
    }
    /// What keys of profiles did since the last call: (key, pressed). A key that was taken is no shortcut.
    pub fn take_device_keys(&mut self) -> Vec<(Shortcut, bool)> {
        std::mem::take(&mut self.m.cmd.device_moved)
    }
    /// A key of a profile is taken before the keymap: of the person's hand only (what an agent presses is its shortcut, and runs in its name), never while a
    /// field is typed into, a menu or a question is open, or what is pointed at is asked about.
    fn device_pass(&mut self, card: bool) {
        let up = self.input.key_up.map(|k| k.0);
        let gone: Vec<Shortcut> = {
            let focused = self.input.window_focused;
            let d = &mut self.m.cmd.device_down;
            let all = d.iter().filter(|x| !focused || Some(x.0) == up).map(|x| x.1).collect();
            d.retain(|x| focused && Some(x.0) != up);
            all
        };
        for s in gone {
            self.m.cmd.device_moved.push((s, false));
            self.relayout = true;
        }
        let learn = self.m.cmd.learn;
        if self.m.cmd.device.is_empty() && !learn || card || self.m.doer.by != 0 {
            return;
        }
        let Some(k) = self.input.peek_key() else { return };
        let s = Shortcut { mods: k.mods, key: k.key };
        // Esc ends the learning: a momentary state ends before the subject goes up a level (G-26). What comes before in that order keeps its Esc: a field
        // that is typed into, a question or a menu, a drag, and what the window says is more fleeting (a preview, the keyboard overview)
        if learn && k.key == Key::Escape && k.mods == Mods::NONE && !k.repeat {
            let first = self.m.cmd.esc_first || self.m.text_focus || self.m.text_focus_next || self.m.dnd.is_some() || self.m.doer.taking || self.m.layers.iter().any(|l| l.modal);
            if !first && self.input.take(k.mods, k.key) {
                (self.m.cmd.learn, self.m.cmd.learn_ended) = (false, true);
                self.relayout = true;
                self.out.repaint = true;
            }
            return;
        }
        let profile = self.device_key(s);
        let learnt = (learn && k.key != Key::Escape && !k.repeat).then(|| DeviceKey { key: s, own: true, repeat: false, does: String::new(), profile: String::new() });
        let Some(d) = profile.clone().or(learnt) else { return };
        // (what the field did not take is nothing then: not the profile's, and not the shortcut that the profile has the key of; what is typed is not learnt)
        if self.m.text_focus || self.m.text_focus_next {
            if profile.is_some() {
                self.input.take(k.mods, k.key);
            }
            return;
        }
        let modal = self.m.layers.iter().any(|l| l.modal);
        if modal || !self.shortcut_ok(s) {
            return;
        }
        self.input.take(k.mods, k.key);
        if k.repeat && !d.repeat {
            return;
        }
        if !k.repeat {
            self.m.cmd.device_down.retain(|x| x.0 != k.key);
            self.m.cmd.device_down.push((k.key, s));
        }
        self.m.cmd.device_moved.push((s, true));
        self.relayout = true;
        self.out.repaint = true;
    }
    /// Dispatch the key nobody consumed.
    pub(crate) fn end_commands(&mut self) {
        if let Some(c) = self.m.cmd.later.take() {
            self.run(c);
        }
        self.rove();
        self.param_tab();
        // A press while a quasimode is held makes it one, whatever its length.
        if self.input.pressed.is_some() && self.m.cmd.held.as_ref().is_some_and(|h| !h.eager) {
            self.use_quasimode();
        }
        // Escape in the middle of a pull that nobody took ends the pull, whatever it is (G-26, G-61): what is pulled hears it in the next pass (`Response::cancelled`,
        // `Ui::put_back`), and nothing else goes a step back.
        if let Some(a) = self.m.active.filter(|a| a.dragging && self.m.dnd.is_none()) {
            if self.input.take(Mods::NONE, Key::Escape) {
                (self.m.active, self.m.cancelled_next) = (None, a.id);
                self.relayout();
            }
        }
        // Escape ends a held quasimode before it goes up the subject path (G-26).
        if self.m.cmd.held.is_some() && !self.m.doer.taking && self.input.take(Mods::NONE, Key::Escape) {
            if let Some(h) = self.m.cmd.held.take() {
                self.run_phase(&h.cmd, if h.eager { CmdPhase::Revert } else { CmdPhase::End });
            }
        }
        // Escape of a drag between panels is the drag's (G-26).
        let drag = self.m.dnd.is_some() || self.m.doer.taking;
        // (what is typed into the card beside what is pointed at is no shortcut)
        let card = self.m.point.card_keys && self.m.doer.by == 0;
        self.device_pass(card);
        if let Some(k) = self.input.peek_key().filter(|k| !(drag && k.key == Key::Escape) && !card) {
            let s = Shortcut { mods: k.mods, key: k.key };
            let modal = self.m.layers.iter().any(|l| l.modal);
            if let Some(d) = self.cmds.lookup(s).copied() {
                // Tab belongs to the popover that is open.
                let walk = matches!(d.id, "param.next" | "param.prev") && self.focus_walks();
                if !walk && (modal || !self.shortcut_ok(s)) {
                    self.held_back(format!(
                        "{} is the key of {}, which waits while a question or a menu is open",
                        s.label_in(Lang::En),
                        d.id
                    ));
                }
                if self.shortcut_ok(s) && !modal && !walk {
                    self.input.take(k.mods, k.key);
                    if !k.repeat || d.repeat {
                        // a key under a held one is a use of it; so is holding one while something is dragged
                        if self.m.cmd.held.as_ref().is_some_and(|h| !h.eager && h.key != k.key) {
                            self.use_quasimode();
                        }
                        let used = self.input.any_down();
                        match d.kind {
                            CmdKind::Hold => {
                                if self.run_phase(d.id, CmdPhase::Begin) {
                                    let by = self.m.doer.by;
                                    self.m.cmd.held =
                                        Some(Held { cmd: d.id.into(), key: k.key, since: self.input.time, used, eager: false, by });
                                }
                            }
                            CmdKind::Eager => {
                                if self.run_phase(d.id, CmdPhase::Press) {
                                    let by = self.m.doer.by;
                                    self.m.cmd.held =
                                        Some(Held { cmd: d.id.into(), key: k.key, since: self.input.time, used: false, eager: true, by });
                                }
                            }
                            // (whoever holds what was the subject has to know first)
                            _ if self.part_is_subject(d.id) => self.m.cmd.later = Some(d.id),
                            _ => self.run(d.id),
                        }
                    }
                }
            }
        }
        if self.input.text.is_some() || self.input.edit.is_some() {
            self.held_back("no field is open for typing");
        }
        if self.command(crate::widgets::typed::TYPE_AGAIN) {
            self.type_again();
        }
        self.draw_key_pointer();
        if self.m.cmd.cur.is_some() && !self.m.cmd.taken {
            let c = self.m.cmd.cur.take().unwrap();
            pn_base::logd!("ui", "command '{}' ({:?}) was not handled", c.0, c.1);
        }
        if !self.m.cmd.queue.is_empty() {
            self.relayout = true;
        }
        self.draw_mode_chip();
    }
    /// Visible state of a quasimode: icon and name at the pointer (G-55).
    fn draw_mode_chip(&mut self) {
        let Some(h) = &self.m.cmd.held else { return };
        if h.eager && !h.used {
            return;
        }
        let (cmd, since, used) = (h.cmd.clone(), h.since, h.used);
        // The chip waits a moment so that taps do not flash it.
        let left = 0.12 - (self.input.time - since);
        if left > 0.0 && !used {
            self.repaint_after(left as f32 + 0.001);
            return;
        }
        let (icon, name) = match self.cmds.get(&cmd).map(|d| (d.icon, d.held)) {
            Some((_, Some((icon, en, zh)))) => (icon, crate::i18n::pick(en, zh).to_string()),
            Some((icon, None)) => (icon, self.cmds.label(&cmd)),
            None => ("", self.cmds.label(&cmd)),
        };
        self.set_hint(&name);
        let w = self.input.win;
        self.in_window(w, |ui| ui.paint_mode_chip(icon, &name));
    }
    fn paint_mode_chip(&mut self, icon: &str, name: &str) {
        let t = self.theme;
        let tw = self.draw.text.width(name, T11.weight(500)).ceil();
        let w = 8.0 + if icon.is_empty() { 0.0 } else { 20.0 } + tw + 8.0;
        let p = self.input.mouse;
        let s = self.screen();
        let r = rect((p.x + 14.0).min(s.r() - w - 4.0), (p.y + 18.0).min(s.b() - 26.0), w, 22.0);
        let r = self.beside_plates(r);
        self.layer(super::Z_TOAST - 1, rect(0.0, 0.0, 0.0, 0.0), false, Id::NONE, |ui| {
            ui.draw_popover(r, R6);
            let mut c = r.inset2(8.0, 0.0);
            if !icon.is_empty() {
                let i = c.cut_l(14.0);
                ui.draw.icon(i, icon, 14.0, t.accent);
                c.cut_l(6.0);
            }
            ui.draw.text_in(c, name, T11.weight(500), t.text_1, Align::Left);
            ui.node(Id::new("mode-chip"), "mode-chip", r, Role::Badge, name, |_| {});
        });
    }
    /// Is a plain key being held (Space for panning, ...)? One that went to a profile of controls is held for it, and is no held key of the keymap (K of
    /// J-K-L, Space that pans).
    pub fn key_down(&self, k: Key) -> bool {
        // (and the press of this pass that goes to a profile, or to what is learnt, when the profile has not taken it yet: `device_pass`)
        let theirs = |e: &crate::core::input::KeyEvent| {
            e.key == k && !e.repeat && (self.m.cmd.learn && k != Key::Escape || self.m.cmd.device.iter().any(|d| d.own && d.key == Shortcut { mods: e.mods, key: e.key }))
        };
        self.input.keys_down.contains(&k) && !self.m.cmd.device_down.iter().any(|x| x.0 == k) && !self.input.peek_key().is_some_and(|e| theirs(&e))
    }
    pub fn mods(&self) -> Mods {
        self.input.mods
    }
    /// What the pointer is over and what it would do (hint line, G-25). The last call of a pass wins; controls set it by themselves.
    pub fn set_hint(&mut self, s: &str) {
        if self.m.answering > 0 {
            return self.say(s);
        }
        self.m.hint_next = colon(s);
    }
    /// The answer to a command (what was copied, why nothing was done): it stays in the hint line while hints come and go, until something else
    /// is pressed.
    pub fn say(&mut self, s: &str) {
        self.m.said = Some((colon(s), self.time() + ANSWER, self.frame_no()));
        self.relayout = true;
        self.repaint_after(ANSWER as f32 + 0.02);
    }
    /// Hints set while this runs are answers.
    pub fn answers<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.m.answering += 1;
        let r = f(self);
        self.m.answering -= 1;
        r
    }
    /// The answer that stands in the hint line, and the frame it was given in.
    pub fn said(&self) -> Option<(&str, u64)> {
        self.m.said.as_ref().filter(|s| self.time() < s.1).map(|s| (s.0.as_str(), s.2))
    }
    /// Commands that wait for the next passes.
    pub fn commands_pending(&self) -> usize {
        self.m.cmd.queue.len()
    }
    /// For the hint line: the answer to the last command, else the hint of the previous pass.
    pub fn hint(&self) -> &str {
        match &self.m.said {
            Some((s, until, _)) if self.time() < *until => s,
            _ => &self.m.hint,
        }
    }
    /// Another press ends the answer to the one before.
    pub(crate) fn begin_answers(&mut self) {
        let now = self.frame_no();
        let pressed = self.input.pressed.is_some() || !self.m.cmd.queue.is_empty();
        if self.m.said.as_ref().is_some_and(|s| pressed && s.2 != now) {
            self.m.said = None;
        }
    }
}

/// "Solo: not for this" in Chinese and Japanese has a wide colon, in French a space before it.
fn colon(s: &str) -> String {
    let han = |c: char| ('\u{2e80}'..='\u{9fff}').contains(&c) || ('\u{ff00}'..='\u{ffef}').contains(&c);
    let l = lang();
    if !matches!(l, Lang::Zh | Lang::Ja | Lang::Fr) || !s.contains(": ") {
        return s.into();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(": ") {
        out += &rest[..i];
        let last = rest[..i].chars().next_back();
        out += match l {
            Lang::Fr if last.is_some_and(char::is_alphabetic) => "\u{a0}: ",
            Lang::Zh | Lang::Ja if last.is_some_and(han) => "：",
            _ => ": ",
        };
        rest = &rest[i + 2..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_colon_for_chinese() {
        crate::i18n::set_thread_lang(Some(Lang::Zh));
        assert_eq!(colon("独奏: 不适用"), "独奏：不适用");
        assert_eq!((colon("速度：慢"), colon("C0001: 2"), colon("10:20: x")), ("速度：慢".into(), "C0001: 2".into(), "10:20: x".into()));
        crate::i18n::set_thread_lang(Some(Lang::En));
        assert_eq!(colon("Solo: 不"), "Solo: 不");
        crate::i18n::set_thread_lang(Some(Lang::Ja));
        assert_eq!(colon("ソロ: 使用不可"), "ソロ：使用不可");
        crate::i18n::set_thread_lang(Some(Lang::Fr));
        assert_eq!((colon("Solo: indisponible"), colon("10:20: x")), ("Solo\u{a0}: indisponible".into(), "10:20: x".into()));
        crate::i18n::set_thread_lang(None);
    }
    const T: &[CmdDef] = &[
        cmd("edit.undo", "Undo", "撤销").key("cmd+z").icon("undo"),
        cmd("x.a", "A", "甲").key("a, cmd+k"),
        cmd("x.b", "B", "乙").key("a"),
    ];
    #[test]
    fn registry() {
        let mut c = Commands::default();
        c.register(T);
        assert_eq!(c.shortcut("edit.undo").unwrap().label(), "⌘Z");
        assert_eq!(c.shortcuts("x.a").len(), 2);
        assert_eq!(c.conflicts(), vec![(Shortcut::ch('a'), "x.a", "x.b")]);
        assert_eq!(c.lookup(Shortcut::cmd('k')).unwrap().id, "x.a");
        c.bind("x.b", vec![Shortcut::ch('b')]);
        assert!(c.conflicts().is_empty());
        assert_eq!(c.lookup(Shortcut::ch('b')).unwrap().id, "x.b");
        c.enable("x.a", Err("nothing selected"));
        assert_eq!(c.reason("x.a"), Some("nothing selected"));
        c.enable("x.a", Ok(()));
        assert_eq!(c.reason("x.a"), None);
        // what is for nothing here stays so, whoever says that it can be used
        c.bar("x.a", Some("not here"));
        c.enable("x.a", Ok(()));
        assert_eq!((c.reason("x.a"), c.state("x.a").reason.as_deref(), c.barred("x.a")), (Some("not here"), Some("not here"), true));
        c.enable("x.a", Err("nothing selected"));
        c.bar("x.a", None);
        assert_eq!(c.reason("x.a"), Some("nothing selected"));
        c.enable("x.a", Ok(()));
        c.set_label("edit.undo", Some("Undo move"));
        assert_eq!(c.label("edit.undo"), "Undo move");
    }
    #[test]
    fn toolkit_commands_have_no_conflicts() {
        let mut c = Commands::default();
        c.register(grammar::CMDS);
        assert_eq!(c.conflicts(), vec![]);
    }
}
