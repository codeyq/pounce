use super::*;

pub(super) fn tool() -> D {
    D { name: "playback", title: "Playback", zh: "播放控制", core: false, ro: false, destr: false, idem: true, ops: &["range", "around", "again", "loop", "bypass", "scrub", "stop", "state", "get", "set", "check", "checked", "draw_again"],
        desc: "How the timeline plays. Nothing of the project changes. op=range(from?, to?, loop?, speed?) plays this stretch (default: the in and out marks) and stops on its last frame, or repeats it without a gap when looping is on ; around(at?, pre=2s, post=2s, loop?) plays the time around a place (default: the playhead), shortened at the ends of the timeline (clamped says so) ; again plays from where the last playing began, as it was asked for then (its speed, its stretch) ; loop(on) repeat what is played: the marks, or the whole timeline; also while it plays and while it is edited (the loop goes on with the edited timeline) ; bypass(grades?, effects?, compositions?) the viewer without grades, without effects, without the compositions that clips have as effects; what is not given stays. Renders and frame_get do not change ; scrub(on) sound while the playhead is dragged or stepped ; stop(back?: the playhead returns to where the playing began) ; state: position, what is played, loop, bypass, scrub. Quality: get says how playback does: frames shown and dropped, the rate it reaches, what is given up and why ; set(decode: full|half|quarter) how large pictures are decoded while playing, for codecs that can decode smaller (ProRes, CineForm, JPEG 2000 and RAW; CineForm and JPEG 2000 at most half), for this project on this Mac; renders and kept pictures always decode in full. The size of the picture while playing is adapted by itself. check(seconds=60) tests playback in the window: that much is played from the playhead on, and what comes to the screen is written down ; checked: what was seen: frames due and missed, between_ms and longest_ms between two frames, behind_ms (how much later than its sound a picture came, in the middle) and apart_ms (at most). draw_again: when nothing is drawn any more (app_info topic=health: gpu), everything on the GPU is made anew once more.",
        schema: || obj(json!({"from": time_s(), "to": time_s(), "at": time_s(), "pre": dur_s("Before it (default 2 s)."), "post": dur_s("Behind it (default 2 s)."), "loop": boolean("Repeat."), "on": boolean("On or off."), "back": boolean("stop: the playhead goes back to where the playing began."), "speed": num("Factor, negative = backwards (default 1)."), "grades": boolean("true: without grades."), "effects": boolean("true: without effects."), "compositions": boolean("true: without compositions as effects."), "decode": en(&["full", "half", "quarter"], "set: size of decoded pictures while playing."), "seconds": num("check: how long (3 to 600; default 60)."), "timeline": tl_s()})), run }
}
fn state(app: &App) -> Value {
    let pb = &app.engine.playback;
    let st = pb.state();
    let v = pb.view();
    let seq = pb.sequence();
    let t = |x: Time| seq.as_ref().map_or(json!(x.secs()), |s| time_json(s, x));
    let mut o = json!({"playing": st.playing, "speed": st.speed, "review": st.review, "loop": st.looping, "at": t(st.t), "bypass": {"grades": v.bypass || v.no_grades, "effects": v.bypass || v.no_fx, "compositions": v.bypass || v.no_fx || v.no_comps}, "scrub": pb.scrubs()});
    if let Some(s) = &seq {
        o["timeline"] = json!(format!("timeline:{}", s.id))
    }
    if let Some(b) = pb.began() {
        o["began"] = t(b)
    }
    if let Some((a, b)) = pb.range() {
        o["range"] = json!([t(a), t(b)])
    }
    o
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    if matches!(a.op(), "get" | "set") {
        return super::super::cache::quality(app, a);
    }
    if a.op() == "draw_again" {
        return Ok(super::super::machine::draw_again()?.into());
    }
    let pb = &app.engine.playback;
    let speed = a.f64("speed").unwrap_or(1.0);
    ensure!(speed.is_finite() && speed.abs() >= 0.01 && speed.abs() <= 32.0, "speed is out of range: 0.01 to 32, negative = backwards");
    let both = |on: bool| {
        pb.set_loop(on);
        app.engine.source.set_loop(on);
    };
    let mut extra = json!({});
    match a.op() {
        "range" | "around" => {
            let s = app.seq(a)?;
            let end = s.duration();
            ensure!(end.0 > 0, "'{}' is empty", s.name);
            let (x, y) = if a.op() == "range" {
                let (from, to) = (a.time("from", app, &s)?.or(s.mark_in).unwrap_or(Time::ZERO), a.time("to", app, &s)?.or(s.mark_out).unwrap_or(end));
                ensure!(from < end, "{} is behind the end of the timeline ({})", tc(&s, from), tc(&s, end));
                ensure!(to > from, "'to' must be after 'from' ({} to {})", tc(&s, from), tc(&s, to));
                (s.rate.snap_down(from), s.rate.snap(to))
            } else {
                let at = s.rate.snap_down(a.time("at", app, &s)?.unwrap_or(app.playhead(&s)));
                ensure!(at < end, "{} is behind the end of the timeline ({})", tc(&s, at), tc(&s, end));
                let len = |k: &str| -> Result<Time> {
                    let t = a.dur(k, s.rate)?.unwrap_or(Time::SECOND * 2);
                    ensure!(t.0 >= 0, "'{k}' cannot be negative");
                    Ok(s.rate.snap(t))
                };
                (at - len("pre")?, at + len("post")?)
            };
            let (p, q) = (x.max(Time::ZERO), y.min(end));
            ensure!(q > p, "there is nothing to play between {} and {}", tc(&s, p), tc(&s, q));
            if (p, q) != (x, y) {
                extra["clamped"] = json!(true);
                extra["stopped_by"] = json!("the timeline starts or ends there");
            }
            extra["plays"] = json!([time_json(&s, p), time_json(&s, q)]);
            pb.set_sequence(s.id);
            if let Some(on) = a.bool("loop") {
                both(on)
            }
            pb.play_range(p, q, speed)
        }
        "loop" => both(a.bool("on").context("loop needs on=true or on=false")?),
        "bypass" => {
            let v = pb.view();
            ensure!(["grades", "effects", "compositions"].iter().any(|k| a.get(k).is_some()), "bypass needs grades, effects or compositions (true: without them)");
            pb.set_bypass(a.bool("grades").unwrap_or(v.no_grades), a.bool("effects").unwrap_or(v.no_fx), a.bool("compositions").unwrap_or(v.no_comps))
        }
        "scrub" => {
            let on = a.bool("on").context("scrub needs on=true or on=false")?;
            pb.set_scrub(on);
            app.engine.source.set_scrub(on)
        }
        "check" => {
            let s = app.seq(a)?;
            ensure!(pb.in_window(), "playback is tested in the window of Pounce: open it");
            let secs = a.f64("seconds").unwrap_or(60.0);
            let end = s.duration();
            ensure!(end >= Time::SECOND * 3, "'{}' is too short for a test of playback, which takes 3 seconds at least", s.name);
            let len = s.rate.snap(Time::from_secs(secs)).min(end);
            let from = s.rate.snap_down(app.playhead(&s)).min(end - len).max(Time::ZERO);
            pb.set_sequence(s.id);
            pb.check(std::time::Duration::from_secs_f64(len.secs() + 2.0));
            pb.play_range(from, from + len, 1.0);
            extra["tests"] = json!([time_json(&s, from), time_json(&s, from + len)])
        }
        "checked" => {
            extra["running"] = json!(pb.checks());
            if let Some(d) = pb.check_done() {
                extra["done"] = json!((d * 100.0).round() / 100.0)
            }
            if let Some(r) = pb.checked() {
                extra["result"] = json!(r)
            }
        }
        "again" => ensure!(pb.again(), "nothing was played yet on this timeline"),
        "stop" if a.bool("back") == Some(true) => ensure!(pb.back(), "nothing was played yet on this timeline"),
        "stop" => pb.pause(),
        _ => {}
    }
    Ok(with(state(app), extra).into())
}
