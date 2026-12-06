//! The pasteboard is read by every program of this Mac. What is for the eyes of the person alone (`Node::secret`: a code, a passphrase, a token, a
//! password) goes onto it by their own hand only: never by a gesture or a command of an agent's request, nor by what a control was set to do. One rule
//! for every Copy of the window, whichever button or command writes: the writes of the window all go through here.
use super::platform::Platform;

/// The platform as the window uses it: all of `Platform`, with the pasteboard held to that rule.
pub struct Plat {
    inner: Box<dyn Platform>,
    /// Whose this pass is (`Ui::done_for`): 0 = the person's.
    pub(crate) by: u32,
    /// What is secret in the window: in this pass so far, and in the last pass that was recorded.
    now: Vec<String>,
    before: Vec<String>,
    /// The request whose write was not made in this pass.
    pub(crate) kept: Option<u32>,
    refused: bool,
}
/// What the request is told.
pub const KEPT: &str = "what is for the eyes of the person alone does not go onto the pasteboard by the hand of an agent or a control: the person copies it. Nothing was copied";
impl Plat {
    pub(crate) fn new(inner: Box<dyn Platform>) -> Plat {
        Plat { inner, by: 0, now: vec![], before: vec![], kept: None, refused: false }
    }
    pub fn set_clipboard_text(&mut self, s: &str) {
        if !self.keeps(&[s.as_bytes()]) {
            self.inner.set_clipboard_text(s)
        }
    }
    /// Several representations at once.
    pub fn set_clipboard(&mut self, items: &[(&str, Vec<u8>)], text: Option<&str>) {
        let parts: Vec<&[u8]> = items.iter().map(|i| i.1.as_slice()).chain(text.map(str::as_bytes)).collect();
        if !self.keeps(&parts) {
            self.inner.set_clipboard(items, text)
        }
    }
    /// The last write was not made: it had something secret of the window in it, and it was not the person's hand.
    pub fn refused(&self) -> bool {
        self.refused
    }
    fn keeps(&mut self, parts: &[&[u8]]) -> bool {
        let secret = |p: &&[u8]| {
            let t = String::from_utf8_lossy(p);
            self.now.iter().chain(&self.before).any(|k| t.contains(k.as_str()))
        };
        self.refused = self.by != 0 && parts.iter().any(secret);
        if self.refused {
            self.kept = Some(self.by)
        }
        self.refused
    }
    /// A node of this pass has it.
    pub(crate) fn secret(&mut self, s: &str) {
        let k = s.trim();
        if !k.is_empty() && !self.now.iter().any(|x| x == k) {
            self.now.push(k.into())
        }
    }
    /// End of a pass. One that was not recorded knows nothing new: what was secret before still is.
    pub(crate) fn next_pass(&mut self, recorded: bool) {
        if recorded || !self.now.is_empty() {
            self.before = std::mem::take(&mut self.now)
        }
    }
}
impl std::ops::Deref for Plat {
    type Target = dyn Platform;
    fn deref(&self) -> &Self::Target {
        &*self.inner
    }
}
impl std::ops::DerefMut for Plat {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut *self.inner
    }
}
