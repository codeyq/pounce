//! The refresh rate of a display that shows the clean picture: a mode of its own for as long as that lasts. The system takes such a mode back by itself when the program
//! ends, however it ends (CGDisplaySetDisplayMode). What Cargo starts changes no display of the person at this Mac (`person::devices`).
#![allow(unsafe_code)]
use crate::core::rate_for;
use objc2_core_foundation::{CFArray, CFRetained};
use objc2_core_graphics::*;
use std::cell::RefCell;

thread_local! {
    /// As the display was before.
    static WAS: RefCell<Vec<(u32, CFRetained<CGDisplayMode>)>> = const { RefCell::new(vec![]) };
}
fn set(id: u32, m: &CGDisplayMode) -> bool {
    // SAFETY: a mode of this display; no options.
    let e = unsafe { CGDisplaySetDisplayMode(id, Some(m), None) };
    if e != CGError::Success {
        pn_base::logw!("shell", "display {id}: its refresh rate could not be set ({})", e.0)
    }
    e == CGError::Success
}
/// The display goes at a multiple of this rate, in its size; None: as it was.
pub(super) fn match_rate(id: u32, rate: Option<f64>) {
    if !pn_base::person::devices() {
        return;
    }
    WAS.with_borrow_mut(|was| {
        let own = was.iter().position(|w| w.0 == id);
        let Some(rate) = rate else {
            if let Some(i) = own {
                set(id, &was.swap_remove(i).1);
            }
            return;
        };
        let Some(now) = CGDisplayCopyDisplayMode(id) else { return };
        // SAFETY: no options; an array of display modes.
        let all = unsafe { CGDisplayCopyAllDisplayModes(id, None).map(|a| CFRetained::cast_unchecked::<CFArray<CGDisplayMode>>(a)) };
        let size = |m: &CGDisplayMode| {
            let m = Some(m);
            (CGDisplayMode::width(m), CGDisplayMode::height(m), CGDisplayMode::pixel_width(m), CGDisplayMode::pixel_height(m))
        };
        let alike: Vec<CFRetained<CGDisplayMode>> = all.iter().flat_map(|a| a.iter()).filter(|m| size(m) == size(&now)).collect();
        let hz = |m: &CGDisplayMode| CGDisplayMode::refresh_rate(Some(m));
        let Some(want) = rate_for(hz(&now), &alike.iter().map(|m| hz(m)).collect::<Vec<_>>(), rate) else { return };
        let Some(m) = alike.iter().find(|m| hz(m) == want) else { return };
        if set(id, m) && own.is_none() {
            was.push((id, now))
        }
    })
}
