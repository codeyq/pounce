//! Windows of plug-ins, on the side of the helper. What is turned in one goes to the application over the second channel.
use super::wire;
use parking_lot::Mutex;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

/// Says what happens in a window.
#[derive(Clone)]
pub struct Mouth(Arc<Mutex<UnixStream>>);
impl Mouth {
    pub fn new(s: UnixStream) -> Mouth {
        Mouth(Arc::new(Mutex::new(s)))
    }
    /// For a window of the system.
    pub fn into_says(self) -> crate::device::view::Says {
        let (a, b, c) = (self.clone(), self.clone(), self);
        crate::device::view::Says { begin: Box::new(move |p| a.begin(p)), value: Box::new(move |p, v| b.value(p, v)), end: Box::new(move |p| c.end(p)) }
    }
    fn say(&self, kind: u32, body: &[&[u8]]) {
        let _ = wire::send(&mut *self.0.lock(), kind, body);
    }
    pub fn shown(&self, yes: bool) {
        self.say(wire::SHOWN, &[&[yes as u8]])
    }
    pub fn begin(&self, p: u32) {
        self.say(wire::BEGIN, &[&p.to_le_bytes()])
    }
    pub fn value(&self, p: u32, v: f32) {
        self.say(wire::VALUE, &[&p.to_le_bytes(), &v.to_le_bytes()])
    }
    pub fn end(&self, p: u32) {
        self.say(wire::END, &[&p.to_le_bytes()])
    }
    pub fn closed(&self, state: Option<&[u8]>) {
        match state {
            Some(s) => self.say(wire::CLOSED, &[&[1], s]),
            None => self.say(wire::CLOSED, &[&[0]]),
        }
    }
}
