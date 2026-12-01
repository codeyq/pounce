//! `title.add`: a basic title on top at the playhead, ready to be typed into. The same command as opening the basic title of the library.
use crate::browser::apply;
use crate::session::Session;
use pn_ui::prelude::*;

const BASIC: &str = "title:basic";

/// With words (from the palette) they are its text, and nothing is left to type.
pub fn add(s: &mut Session, ui: &mut Ui, text: Option<&str>) -> Result<(), String> {
    let Some(clip) = apply::title(s, ui, BASIC, text)? else { return Ok(()) };
    if text.is_none() {
        // it is typed in the picture, where the words of a preset go with the first key (C-11, G-18)
        crate::viewer::text::edit(ui, s, clip, None);
    }
    Ok(())
}
