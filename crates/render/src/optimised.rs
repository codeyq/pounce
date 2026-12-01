//! Optimised media that is there: full-size copies in an editing codec, by the fingerprint of the original. Only plans that ask for it
//! (`RenderOpts::optimised`, playback) use it.
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::OnceLock;

fn all() -> &'static RwLock<HashMap<u64, String>> {
    static M: OnceLock<RwLock<HashMap<u64, String>>> = OnceLock::new();
    M.get_or_init(Default::default)
}
/// What is there now; whether that is something else than before.
pub fn set(map: HashMap<u64, String>) -> bool {
    let mut all = all().write();
    let other = *all != map;
    *all = map;
    other
}
pub fn of(fingerprint: u64) -> Option<String> {
    all().read().get(&fingerprint).cloned()
}
