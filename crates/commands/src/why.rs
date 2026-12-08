//! Where a value comes from (G-48): the levels from the default to what is used, with the evidence of automatic ones. The Inspector's Why
//! and `param_get why=true` show the same chain.
use crate::tools::objects;
use crate::tools::params::{Target, key_time, to_read, with_sets};
use pn_base::*;
use pn_model::params::value_json;
use pn_model::*;
use serde_json::{Value, json};

/// One level that has something to say about a value, from the weakest to the strongest.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Origin {
    /// default, detected, project, camera_rule, media, track, object, keyframe, disabled, link
    pub level: &'static str,
    pub value: Value,
    /// Where it can be changed.
    pub address: String,
    /// Why, for automatic values.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub evidence: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    /// This level decides.
    pub used: bool,
}
fn at(level: &'static str, value: Value, address: impl Into<String>) -> Origin {
    Origin { level, value, address: address.into(), evidence: String::new(), confidence: None, used: false }
}
/// Address of a target as the commands accept it.
pub fn address(seq: &Sequence, t: &Target) -> String {
    let edge = |h: &bool| if *h { "head" } else { "tail" };
    match t {
        Target::Clip(i) => format!("clip:{i}"),
        Target::Node(c, n) => format!("node:{c}/{n}"),
        Target::Fx(i) => format!("fx:{i}"),
        Target::Title(i) => format!("title:{i}"),
        Target::Generator(i) => format!("generator:{i}"),
        Target::Transition(c, h) => format!("transition:{c}.{}", edge(h)),
        Target::Window(i) => format!("window:{i}"),
        Target::Track(i) => format!("track:{}", seq.track_label(*i)),
        Target::Master => "master".into(),
        Target::Bus(i) => format!("bus:{i}"),
        Target::Send(i) => format!("send:{i}"),
        Target::Vca(i) | Target::Group(i) => format!("group:{i}"),
        Target::Media(i) => format!("media:{i}"),
        Target::Project => "project".into(),
        Target::Timeline(i) => format!("timeline:{i}"),
        Target::Marker(i) => format!("marker:{i}"),
        Target::Bin(i) => format!("bin:{i}"),
        Target::Still(i) => format!("still:{i}"),
        Target::Trim(i, t) => super::tools::params::trim_address(seq, *i, t),
        Target::Job(i) => format!("job:{i}"),
        Target::Comp(i) => format!("comp:{i}"),
        Target::CompNode(c, n) => format!("comp:{c}/{n}"),
    }
}
/// The chain of one parameter; None when the target has no such parameter. The last level with `used` is where the value comes from.
pub fn explain(p: &Project, seq: &Sequence, t: &Target, id: &str, time: Time) -> Option<Vec<Origin>> {
    let addr = address(seq, t);
    let mut v = match t {
        Target::Media(m) if matches!(id, "color_space" | "range") => detected(p, *m, id)?,
        Target::Media(m) if matches!(id, "mode" | "lut" | "lut_input" | "lut_output" | "lut_mix" | "look" | "look_mix") => pipeline(p, *m, id)?,
        t if objects::table(t).is_some_and(|s| s.find(id).is_some()) => own(p, seq, t, id)?,
        _ => param(p, seq, t, id, time)?,
    };
    if !v.iter().any(|o| o.used) {
        if let Some(o) = v.last_mut() {
            o.used = true
        }
    }
    for o in &mut v {
        if o.address.is_empty() {
            o.address = format!("{addr}.{id}")
        }
    }
    Some(v)
}
fn own(p: &Project, seq: &Sequence, t: &Target, id: &str) -> Option<Vec<Origin>> {
    let s = objects::table(t)?;
    let d = s.def(id)?;
    let (cur, def) = (objects::get(p, Some(seq), t, id)?, objects::default_of(p, t, d));
    let mut v = vec![at("default", if matches!(t, Target::Timeline(_)) && matches!(id, "rate" | "size") { Value::Null } else { def.clone() }, "")];
    if matches!(t, Target::Timeline(_)) && matches!(id, "rate" | "size") {
        // new timelines take them from the project (or from their first clip)
        v[0] = at("project", def.clone(), format!("project.{id}"));
    }
    if cur != def {
        v.push(at("object", cur, ""));
    }
    Some(v)
}
fn detected(p: &Project, m: Id, id: &str) -> Option<Vec<Origin>> {
    let m = p.media.get(&m)?;
    let mut v = vec![];
    if id == "color_space" {
        v.push(at("default", json!("rec709"), ""));
        if !m.info.color_space.is_empty() {
            v.push(Origin { evidence: m.info.color_reason.clone(), confidence: Some(m.info.color_confidence), ..at("detected", json!(m.info.color_space), "") });
        }
        if !m.color_space_override.is_empty() {
            v.push(at("media", json!(m.color_space_override), ""));
        }
    } else {
        let tag = m.info.video.first().map(|s| s.tags.full_range);
        let name = |full: bool| json!(if full { "full" } else { "video" });
        v.push(at("default", name(false), ""));
        if let Some(full) = tag {
            v.push(Origin { evidence: "range flag of the video stream".into(), ..at("detected", name(full), "") });
        }
        if m.info.range_hint >= 0 {
            v.push(Origin { evidence: format!("{}: the flag of this camera is known to be wrong", m.info.camera()), ..at("detected", name(m.info.range_hint == 1), "") });
        }
        if let Some(r) = m.range_override {
            v.push(at("media", name(r), ""));
        }
    }
    Some(v)
}
/// Pipeline of a media item: project, rule of its camera, media item.
fn pipeline(p: &Project, m: Id, id: &str) -> Option<Vec<Origin>> {
    let m = p.media.get(&m)?;
    let rule = p.rule_of(m);
    let val = |c: &ColorPipeline| -> Value {
        match id {
            "mode" => serde_json::to_value(c.mode).unwrap_or_default(),
            "lut" => json!(c.lut),
            "lut_input" => json!(c.lut_input),
            "lut_output" => json!(c.lut_output),
            "lut_mix" => pn_model::params::num(c.lut_mix),
            "look" => json!(c.look),
            _ => pn_model::params::num(c.look_mix),
        }
    };
    // the look is inherited by itself, everything else with the mode
    let says = |c: &ColorPipeline| if id.starts_with("look") { !c.look.is_empty() } else { c.mode != PipelineMode::Inherit };
    let mut v = vec![Origin { used: true, ..at("project", val(&p.color.defaults), format!("project.{id}")) }];
    if let Some(r) = rule {
        let used = says(&r.pipeline);
        v.push(Origin { used, evidence: r.matches.clone(), ..at("camera_rule", val(&r.pipeline), "project") });
    }
    if says(&m.pipeline) {
        v.push(Origin { used: true, ..at("media", val(&m.pipeline), "") });
    }
    let last = v.iter().rposition(|o| o.used);
    v.iter_mut().enumerate().for_each(|(i, o)| o.used = Some(i) == last);
    Some(v)
}
fn param(p: &Project, seq: &Sequence, t: &Target, id: &str, time: Time) -> Option<Vec<Origin>> {
    let kt = key_time(p, seq, t, Some(time)).unwrap_or(time);
    let addr = address(seq, t);
    let mut draft = to_read(p, seq.id, t);
    let mut out = None;
    let r = with_sets(&mut draft, seq.id, t, |ps, s| {
        let Some(i) = s.find(id).filter(|_| out.is_none()) else { return Ok(()) };
        let d = &s.defs[i];
        // (in the number that is spoken, G-52a)
        let json_of = |x: &[f32; 4]| pn_model::spoken::show_value(s.id, d, &value_json(d, x));
        // (of subtitles: what lies under their own values)
        let under = crate::tools::params::under(seq, t).filter(|u| u.find(id).is_some());
        let usual = under.as_ref().map_or(d.def, |u| u.get(s, i, kt));
        let words = under.as_ref().map_or("", |u| u.text(id));
        let mut v = vec![at("default", if d.ty == ParamType::Str { json!(words) } else { json_of(&usual) }, "")];
        if let Some(x) = ps.find(id) {
            let off = ps.is_off(id);
            match x.keys.as_ref().filter(|k| !k.is_empty()) {
                Some(k) => {
                    // the keyframes around the playhead decide
                    let n = k.partition_point(|x| x.t <= kt);
                    for k in [n.checked_sub(1).and_then(|i| k.get(i)), k.get(n)].into_iter().flatten() {
                        v.push(Origin { used: !off, ..at("keyframe", json_of(&k.v), format!("{addr}.{id}@{:.4}", k.t.secs())) });
                    }
                }
                None if d.ty == ParamType::Str => v.push(at("object", json!(x.text.as_deref().unwrap_or("")), "")),
                None => v.push(at("object", json_of(&x.v), "")),
            }
            if off {
                v.iter_mut().for_each(|o| o.used = false);
                v.push(Origin { used: true, ..at("disabled", v[0].value.clone(), "") });
            }
        }
        // a parameter that is not set is found by the application: the number in use, and from what
        if d.auto && (ps.is_default(id) || ps.is_off(id)) {
            let found = crate::tools::params::automatic(&std::sync::Arc::new(p.clone()), &std::sync::Arc::new(seq.clone()), t, d);
            if let Some(a) = found {
                let x = json_of(&[a.value, 0.0, 0.0, 0.0]);
                if ps.is_off(id) {
                    if let Some(o) = v.last_mut() {
                        o.value = x.clone();
                    }
                }
                let evidence = if d.id == "fit" {
                    format!("scaling of timeline:{}", seq.id)
                } else if a.measured {
                    let of = if a.stale { "of what the clip showed before its last edits: fx(op=measure) looks again" } else { "where the effect stands (fx op=measure)" };
                    format!("0.75 x {:.2}: what is bright in the clip, {of}; light of less than {} of white counts less, the darker the less", a.value / pn_model::found_light::SHARE, pn_model::found_light::DIM)
                } else if a.headroom > 1.0 {
                    format!(
                        "{} x {:.2}: the clip holds light up to {:.1} x white",
                        d.def[0],
                        pn_render::automatic::white(a.headroom),
                        a.headroom
                    )
                } else {
                    "a picture for a display".into()
                };
                v.push(Origin { used: true, evidence, ..at("automatic", x, "") });
                if ps.is_off(id) {
                    let n = v.len() - 2;
                    v[n].used = false;
                }
            }
        }
        out = Some(v);
        Ok(())
    });
    r.ok()?;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{App, Ctx};
    #[test]
    fn chains() {
        let app = App::new(pn_engine::Engine::new());
        let call = |tool: &str, args: Value| app.call(&Ctx::none(), tool, args).unwrap().json;
        call("timeline", json!({"op": "create", "name": "T", "rate": "25"}));
        let c = call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4"}, "mode": "append"}));
        let c = c["video"][0].as_str().unwrap().to_string();
        let why = |id: &str| call("param_get", json!({"target": format!("{c}.{id}"), "at": "1", "why": true}))["why"][id].clone();
        assert_eq!(why("opacity"), json!([{"level": "default", "value": 100, "address": format!("{c}.opacity"), "used": true}]));
        call("param_set", json!({"target": c, "values": {"opacity": 50}}));
        assert_eq!(why("opacity")[1], json!({"level": "object", "value": 50, "address": format!("{c}.opacity"), "used": true}));
        call("param_set", json!({"target": c, "values": {"opacity": {"keys": [{"t": 0, "v": 0}, {"t": 2, "v": 80}]}}}));
        let w = why("opacity");
        assert_eq!((w[1]["level"].as_str(), w[2]["value"].as_f64(), w[2]["used"].as_bool()), (Some("keyframe"), Some(80.0), Some(true)));
        call("param_set", json!({"target": c, "values": {"opacity": {"enabled": false}}}));
        let w = why("opacity");
        assert_eq!(w.as_array().unwrap().last().unwrap()["level"], "disabled");
        assert_eq!(call("param_get", json!({"target": format!("{c}.opacity"), "at": "1"}))["params"][0]["value"], 100);
        assert_eq!(why("fade_in")[0]["level"], "default");
    }
}
