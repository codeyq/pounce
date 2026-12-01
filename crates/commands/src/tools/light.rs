//! Light levels for HDR10 delivery.
use super::*;
use pn_engine::light_report::LightReport;
use pn_interchange::report::{Kind, Table, col, num};
pub(super) fn tools() -> Vec<ToolDef> {
    vec![D {
        name: "light_report", title: "HDR10 light levels", zh: "HDR10 光级报告", core: false, ro: false, destr: false, idem: true, ops: &[],
        desc: "Measures MaxCLL and MaxFALL of a timeline shot by shot, as a PQ render would write it: from?, to? (default: in to out or everything), step (every so many frames, default 1; the first, middle and last frame of a shot always) ; path? writes a table (.csv, .tsv, .json, .html, .pdf). The values can be given to a render: settings max_cll, max_fall, master_max, master_min (0 = measured while rendering).",
        schema: || obj(json!({"from": time_s(), "to": time_s(), "step": int("Every so many frames (default 1)."), "path": st("Table to write (.csv, .tsv, .json, .html, .pdf)."), "overwrite": boolean("Replace an existing file."), "timeline": tl_s()})),
        run,
    }.into()]
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let (from, to) = crate::there::range(app, a, &seq)?;
    let j = RenderJob { sequence: seq.id, mark_in: from, mark_out: to, ..Default::default() };
    let range = pn_engine::job::range(&j, &seq)?;
    let path = a.str("path").map(|_| crate::files::target(a, crate::files::LISTS)).transpose()?;
    let r = pn_engine::light_report::measure(&app.engine, &p, &seq, range, a.i64("step").unwrap_or(1), &|x| (c.progress)(x, "measuring light"), &|| (c.cancelled)())?;
    if let Some(f) = &path {
        let bytes = match Kind::of(&file_ext(&f.to_string_lossy())) {
            None | Some(Kind::Csv) => pn_engine::light_report::csv(&r, &seq).into_bytes(),
            Some(k) => table(&r, &p, &seq).write(k, false, Default::default())?,
        };
        crate::files::put(app, a, f, &bytes)?;
    }
    let shots: Vec<Value> = r.shots.iter().map(|x| json!({"from": time_json(&seq, seq.rate.from_frame(x.from)), "to": time_json(&seq, seq.rate.from_frame(x.to)), "name": x.name, "max_cll": x.light.max_cll.round(), "max_fall": x.light.max_fall.round(), "brightest": time_json(&seq, seq.rate.from_frame(x.brightest))})).collect();
    Ok(json!({"max_cll": r.all.max_cll.round(), "max_fall": r.all.max_fall.round(), "measured_frames": r.measured, "frames": r.frames, "shots": shots, "path": path}).into())
}
/// The report as a list for people: a line for each shot, the whole at the end; what the numbers are of stands above it.
fn table(r: &LightReport, p: &Project, s: &Sequence) -> Table {
    let tc = |f: i64| s.rate.timecode(f + s.rate.to_frame(s.start_tc), s.drop_frame);
    let mut t = Table { title: format!("{} · HDR10", s.name), ..Default::default() };
    t.about = vec![format!("{} · {:.0} cd/m² · {} of {} frames measured", p.color_of(s).output, p.color_of(s).peak_nits, r.measured, r.frames)];
    t.columns = vec![num("shot", "Shot", "镜头", 5), num("in", "In", "入点", 11), num("out", "Out", "出点", 11), num("frames", "Frames", "帧数", 7), col("name", "Name", "名称", 24), num("max_cll", "MaxCLL", "MaxCLL", 8), num("max_fall", "MaxFALL", "MaxFALL", 8), num("brightest", "Brightest frame", "最亮帧", 14)];
    for (i, x) in r.shots.iter().enumerate() {
        t.rows.push(vec![(i + 1).to_string(), tc(x.from), tc(x.to), (x.to - x.from).to_string(), x.name.clone(), format!("{:.0}", x.light.max_cll), format!("{:.0}", x.light.max_fall), tc(x.brightest)]);
    }
    let (a, b) = (r.shots.first().map_or(0, |x| x.from), r.shots.last().map_or(0, |x| x.to));
    t.rows.push(vec!["all".into(), tc(a), tc(b), (b - a).to_string(), s.name.clone(), format!("{:.0}", r.all.max_cll), format!("{:.0}", r.all.max_fall), String::new()]);
    t
}
