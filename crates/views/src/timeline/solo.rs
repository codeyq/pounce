//! Soloed clips (G-30): a state of the view. The other pictures leave the result when a picture is soloed, the other sounds when a sound is;
//! linked clips count together.
use super::prelude::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Soloed {
    on: HashSet<Id>,
    video: bool,
    audio: bool,
}
impl Soloed {
    pub fn new(seq: &Sequence, clips: &[Id]) -> Soloed {
        let mut s = Soloed { on: pn_model::edit::expand_linked(seq, clips).into_iter().collect(), ..Default::default() };
        for id in &s.on {
            match seq.find(*id).map(|f| f.0.kind) {
                Some(TrackKind::Audio) => s.audio = true,
                Some(TrackKind::Video) => s.video = true,
                _ => {}
            }
        }
        s
    }
    pub fn is_empty(&self) -> bool {
        self.on.is_empty()
    }
    pub fn has(&self, id: Id) -> bool {
        self.on.contains(&id)
    }
    /// The clip is left out because another one of its kind is soloed.
    pub fn silences(&self, k: TrackKind, id: Id) -> bool {
        let any = match k {
            TrackKind::Audio => self.audio,
            TrackKind::Video => self.video,
            TrackKind::Subtitle => false,
        };
        any && !self.on.contains(&id)
    }
}
