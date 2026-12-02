//! What commands that work with whole films keep in the project: its workflows, and timelines that follow another one.
use crate::model::*;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Story {
    /// Workflows that travel with the project, by id (`pn_story::recipe` reads them).
    #[serde(skip_serializing_if = "dflt")]
    pub recipes: BTreeMap<String, serde_json::Value>,
    /// Timelines that are another shape, length or language of one, by their own id.
    #[serde(skip_serializing_if = "dflt")]
    pub variants: BTreeMap<Id, Variant>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Variant {
    /// Timeline it follows.
    pub master: Id,
    pub size: [u32; 2],
    /// Seconds; 0 = all of it.
    #[serde(skip_serializing_if = "dflt")]
    pub secs: f64,
    /// "zh", "en", …; "" = every language.
    #[serde(skip_serializing_if = "dflt")]
    pub language: String,
    /// Keeps the subject in the frame.
    pub reframe: bool,
    /// Tracks, buses, sends and groups by those that they follow.
    pub tracks: BTreeMap<Id, Id>,
    /// Clips as they were made, by the clips they follow: what differs from that was changed by hand.
    pub made: BTreeMap<String, Arc<Clip>>,
    /// What the master gave beside clips when it was followed last (its tracks, mixer, grade, effects of tracks and of the whole, in ids of the variant): what
    /// differs from that was changed by hand. None: it was made before that was kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub laid: Option<Arc<Sequence>>,
    /// The master when it was followed last.
    pub seen: u64,
}
impl Sequence {
    /// What it is like, for telling whether a variant of it is behind.
    pub fn print(&self) -> u64 {
        hash64(serde_json::to_string(self).unwrap_or_default().as_bytes(), 1)
    }
}
impl Project {
    /// Variants that are as their master is now. What changes a master without being an edit of it (other ids, other names of files) asks
    /// before and renews them after.
    pub fn up_to_date(&self) -> Vec<Id> {
        self.story.variants.iter().filter(|(_, v)| self.seq(v.master).is_some_and(|m| m.print() == v.seen)).map(|x| *x.0).collect()
    }
    pub fn renew(&mut self, variants: &[Id]) {
        for id in variants {
            let Some(seen) = self.story.variants.get(id).and_then(|v| self.seq(v.master)).map(|m| m.print()) else { continue };
            if let Some(v) = Arc::make_mut(&mut self.story).variants.get_mut(id) {
                v.seen = seen;
            }
        }
    }
}
