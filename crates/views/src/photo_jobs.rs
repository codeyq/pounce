//! A job of photos on the Deliver page (C-47): its card says how many photos and what they become, its Inspector what it writes, which can be changed while it waits.
use crate::session::Session;
use pn_base::Id;
use pn_model::{JobState, RenderJob};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Map, Value, json};

pub const STRINGS: &[Entry] = &[
    ("pjob.photos", "{n} photos", "{n} 张照片"),
    ("pjob.photo", "1 photo", "1 张照片"),
    ("pjob.album", "Every photo of the album", "相册中的全部照片"),
    ("pjob.n_of", "Photo {n} of {t}", "第 {n} / {t} 张照片"),
    ("pjob.what", "Photos", "照片"),
    ("pjob.own_space", "Colour space of the project", "项目的色彩空间"),
];

/// "1 photo", "12 photos".
pub fn photos(n: usize) -> String {
    if n == 1 { tr("pjob.photo").to_string() } else { trf("pjob.photos", &[("n", &n.to_string())]) }
}
/// What a job that has ended made: its name, and of photos how many they are, where they are several.
pub fn ended(st: &pn_engine::export::JobStatus) -> String {
    if st.photos && st.files.len() != 1 { format!("{} · {}", st.name, photos(st.files.len())) } else { st.name.clone() }
}
/// What a job writes, in a line of its card: how many photos, the format, the size, the colour space.
pub fn line(s: &Session, j: &RenderJob) -> String {
    let Some(x) = &j.photos else { return String::new() };
    let of_album = |q: &pn_model::Sequence| q.video.iter().flat_map(|t| &t.clips).filter(|c| c.enabled && s.f.p.media.get(&c.media).is_some_and(|m| m.info.is_still())).count();
    let many = match x.clips.len() {
        0 if j.id == 0 => s.f.p.seq(j.sequence).map_or(String::new(), |q| photos(of_album(q))),
        0 => tr("pjob.album").to_string(),
        n => photos(n),
    };
    let n = s.job_status(j.id).filter(|st| st.frames_total > 0).map(|st| photos(st.frames_total as usize));
    let format = if x.format.is_empty() { "jpeg" } else { x.format.as_str() };
    let mut v = vec![n.unwrap_or(many), format.to_uppercase()];
    v.extend(x.within.get("long").map(|n| trf("out.s.long", &[("n", &(*n as u64).to_string())])));
    v.push(if x.space.is_empty() { tr("pjob.own_space").to_string() } else { pn_color::find_space(&x.space).map_or(x.space.clone(), |d| d.name.to_string()) });
    v.join(" · ")
}
/// "Photo 3 of 12" while it runs.
pub fn progress(done: i64, total: i64) -> String {
    trf("pjob.n_of", &[("n", &(done + 1).min(total).to_string()), ("t", &total.to_string())])
}
/// The Inspector of a job of photos: its name, where they go, and what they are written as; while it is rendered nothing changes, and that is said.
pub fn sections(ui: &mut Ui, s: &mut Session, id: Id) {
    let Some(j) = s.job(id).cloned() else { return };
    let Some(x) = j.photos.clone() else { return };
    let running = s.job_status(id).is_some_and(|st| st.state == JobState::Running);
    let t = ui.theme;
    ui.push_scope("photo_job");
    let o = Section::new(Caption::keyed("photos", tr("pjob.what").text)).show(ui);
    if o.open {
        let folder = pn_base::with_tilde(j.params.text("location"));
        for (k, v) in [(tr("pjob.what").text.to_string(), line(s, &j)), (pn_model::schemas::job().def("location").map_or("", crate::params::param_name).to_string(), folder)] {
            let r = ui.alloc_fill(20.0).inset2(10.0, 0.0);
            let lw = (0.38 * r.w).clamp(88.0, 128.0);
            ui.draw.text_elided(rect(r.x + 4.0, r.y, lw, r.h), &k, T11, t.text_2, Align::Left, Elide::End);
            ui.draw.text_elided(rect(r.x + lw + 6.0, r.y, r.w - lw - 6.0, r.h), &v, N11, t.text_1, Align::Left, Elide::Middle);
        }
        ui.space(4.0);
        let was: Map<String, Value> = match serde_json::to_value(&x) {
            Ok(Value::Object(mut m)) => {
                m.remove("clips");
                m
            }
            _ => Map::new(),
        };
        let mut own = was.clone();
        crate::photo_out::rows(ui, &mut own, &j.preset);
        if running {
            let r = ui.alloc_fill(20.0).inset2(10.0, 0.0);
            ui.draw.text_elided(r, tr("queue.running").text, T11, t.text_3, Align::Left, Elide::End);
        } else if own != was {
            // (what the rows leave out is not of the job any more)
            let mut values: Map<String, Value> = own.clone();
            for k in was.keys().filter(|k| !own.contains_key(*k)) {
                values.insert(k.clone(), Value::Null);
            }
            let mut a = json!({"op": "set", "job": format!("job:{id}"), "values": values});
            if id == 0 {
                a["photos"] = json!(true)
            }
            s.run(ui, "render", a);
        }
    }
    ui.pop_scope();
}
