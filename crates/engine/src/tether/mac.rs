//! The way to a camera on a cable, through macOS (`pn_media::still_camera`).
use super::ptp::{Link, Reply};
use pn_base::*;
use pn_media::still_camera::{StillCamera, find, stop_looking};
use std::time::Duration;

struct Cable(StillCamera);
impl Link for Cable {
    fn name(&self) -> String {
        self.0.name().into()
    }
    fn ask(&mut self, op: u16, params: &[u32], out: Option<&[u8]>) -> Result<Reply> {
        let (code, params, data) = self.0.ask(op, params, out)?;
        Ok(Reply { code, params, data })
    }
    fn events(&mut self) -> Vec<(u16, Vec<u32>)> {
        self.0.events()
    }
    fn opened(&self) -> bool {
        true
    }
}
impl Drop for Cable {
    fn drop(&mut self) {
        stop_looking()
    }
}
/// What was found: the way to a camera, or the names of several.
pub enum Found {
    One(Box<dyn Link>),
    Several(Vec<String>),
}
/// The camera that is connected, or the one of that name. (Only after the person's own press.)
pub fn camera(name: Option<&str>) -> Result<Found> {
    let all = find(Duration::from_secs(5))?;
    if name.is_none() && all.len() > 1 {
        stop_looking();
        return Ok(Found::Several(all.into_iter().map(|c| c.1).collect()));
    }
    let one = all.iter().find(|c| name.is_none_or(|n| c.1.eq_ignore_ascii_case(n)));
    let Some(one) = one else {
        let there: Vec<&str> = all.iter().map(|c| c.1.as_str()).collect();
        stop_looking();
        bail!("no camera{} is connected to this Mac{}. Switch it on, connect it with its cable, and choose the mode for computers (Sony: PC Remote; Nikon: MTP/PTP)", name.map_or(String::new(), |n| format!(" '{n}'")), if there.is_empty() { String::new() } else { format!("; there are {}", there.join(", ")) })
    };
    Ok(Found::One(Box::new(Cable(StillCamera::open(&one.0).inspect_err(|_| stop_looking())?))))
}
