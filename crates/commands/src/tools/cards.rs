//! Capture cards as commands (`capture op=cards|deck|batch`): plug-ins bring their inputs (`pn_media::card`), which are then sources like cameras; a deck or a camera behind one is driven, and a
//! list of places of its tape is recorded.
use super::*;
use crate::doors::Door;
use pn_engine::deck::{self, Item};
use pn_engine::capture::Plan;
use pn_media::card;

fn known() -> Value {
    json!({"plugins": card::plugins(), "inputs": card::known(), "folder": with_tilde(&card::folder().to_string_lossy())})
}
/// The person, with the switch on, and the permission that macOS has for cameras.
fn theirs(app: &App, c: &Ctx, what: &str) -> Result<()> {
    app.through(Door::Capture)?;
    ensure!(crate::doors::person(app, c), "only the person at this Mac {what}, in the window; an agent cannot, nor ask for it. Nothing was opened");
    crate::permit::device(app, c, crate::permit::Thing::Camera, app.engine.capture.fakes().is_some())
}
pub(super) fn cards(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    Ok(match a.str("action").unwrap_or("state") {
        "state" => known(),
        "look" => {
            theirs(app, c, "looks for capture cards")?;
            ensure!(pn_media::ofx::available(), "plug-ins cannot be loaded here");
            let (_, not) = card::look();
            let mut o = known();
            if !not.is_empty() {
                o["problems"] = json!(not.iter().map(|(f, why)| json!({"plugin": f, "problem": why})).collect::<Vec<_>>())
            }
            o
        }
        // (code of another maker, as for the outputs: `device op=video_out`)
        x @ ("allow" | "refuse") => {
            ensure!(crate::doors::person(app, c), "only the person at this Mac says which plug-in of a video card is run: in the settings. Nothing was done");
            let p = card::allow(a.need("id")?.trim(), x == "allow")?;
            if !p.allowed {
                end_of(app, &format!("{}{}/", card::PREFIX, pn_media::allowed::name(&p.file)))
            }
            ensure!(x == "refuse" || p.allowed, "{} cannot be allowed: {}", p.file, p.why);
            known()
        }
        x => bail!("action: look, allow, refuse or state, not {x}"),
    })
}
/// What is open of the inputs of a plug-in ends; what was recorded of them stays.
fn end_of(app: &App, inputs: &str) {
    let e = &app.engine;
    if e.decks.now().is_some_and(|d| d.0.starts_with(inputs)) {
        e.decks.end()
    }
    if e.live_in.status().is_some_and(|s| s.source.starts_with(inputs)) {
        e.live_in.stop();
    }
    if e.capture.busy() && e.capture.status().sources.iter().any(|s| s.source.starts_with(inputs)) {
        let _ = e.capture.stop();
    }
}
fn source(a: &Args) -> Result<String> {
    let s = a.need("source")?.trim().to_string();
    ensure!(card::known().iter().any(|i| i.id == s), "'{s}' is no input of a capture card that is known: capture(op=cards) says which are");
    Ok(s)
}
/// A frame of a tape as its time code.
fn tc(rate: FrameRate, n: i64) -> String {
    rate.timecode(n, rate.has_drop_frame())
}
pub(super) fn deck(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let d = &app.engine.decks;
    let said = |x: &card::Deck, rate: FrameRate| json!({"does": if x.does == "ask" { "nothing" } else { x.does }, "timecode": x.timecode.map(|t| tc(rate, t))});
    match a.str("action").unwrap_or("state") {
        "state" => Ok(match d.now() {
            None => json!({"open": false}),
            Some((id, r, rate)) => {
                let mut o = match r {
                    Ok(x) => said(&x, rate),
                    Err(e) => json!({"error": format!("{e:#}")}),
                };
                (o["open"], o["source"]) = (json!(true), json!(id));
                o
            }
        }),
        "end" => {
            ensure!(crate::doors::person(app, c), "the person at this Mac lets a deck go, in the window. Nothing was done");
            d.end();
            Ok(json!({"open": false}))
        }
        x if card::DECK[1..].contains(&x) => {
            theirs(app, c, "drives a deck")?;
            let id = source(a)?;
            ensure!(!d.batch().on || x == "stop", "a batch has the deck: capture(op=batch, action=stop) ends it");
            let to = match x {
                "cue" => {
                    let rate = d.tell(&id, "ask", 0)?.1;
                    let t = a.need("timecode")?;
                    rate.parse_timecode(t).with_context(|| format!("timecode: {t} is no time code at {rate}"))?.0
                }
                _ => 0,
            };
            if x == "stop" {
                d.stop_batch()
            }
            let (s, rate) = d.tell(&id, x, to)?;
            let mut o = said(&s, rate);
            (o["open"], o["source"]) = (json!(true), json!(id));
            Ok(o)
        }
        x => bail!("action: {}, end or state, not {x}", card::DECK[1..].join(", ")),
    }
}
pub(super) fn batch(app: &App, c: &Ctx, a: &Args, base: impl FnOnce(FrameRate) -> Plan) -> Result<Value> {
    let d = &app.engine.decks;
    match a.str("action").unwrap_or("state") {
        "state" => {}
        "stop" => {
            ensure!(d.batch().on, "no batch is being recorded");
            crate::doors::ends_recording(app, c, "")?;
            d.stop_batch()
        }
        "start" => {
            theirs(app, c, "records a tape")?;
            let id = source(a)?;
            let x = card::known().into_iter().find(|i| i.id == id).context("the input is gone")?;
            ensure!(x.deck, "there is no deck behind {}", x.name);
            let rate = x.formats.first().context("the input has no pictures")?.2;
            let mut items: Vec<Item> = match (a.get("list").and_then(Value::as_array), a.str("path")) {
                (Some(l), None) => {
                    let one = |(i, v): (usize, &Value)| -> Result<Item> {
                        let t = |k: &str| -> Result<i64> {
                            let s = v[k].as_str().with_context(|| format!("list {}: {k} is a time code", i + 1))?;
                            Ok(rate.parse_timecode(s).with_context(|| format!("list {}: {s} is no time code at {rate}", i + 1))?.0)
                        };
                        Ok(Item { name: v["name"].as_str().map_or_else(|| format!("{:03}", i + 1), |n| n.trim().to_string()), reel: v["reel"].as_str().unwrap_or("").trim().into(), from: t("in")?, to: t("out")? })
                    };
                    l.iter().enumerate().map(one).collect::<Result<_>>()?
                }
                (None, Some(f)) => {
                    let f = abs_path(f);
                    let b = pn_base::bounded::read(&f, 4 << 20).with_context(|| format!("{} cannot be read", f.display()))?;
                    deck::list(&String::from_utf8_lossy(&b), rate).with_context(|| format!("{}", f.display()))?
                }
                _ => bail!("batch takes list ([{{name, in, out, reel}}]) or path (a table, an ALE or an EDL)"),
            };
            let handles = a.i64("handles").unwrap_or(0);
            ensure!((0..=250).contains(&handles), "handles: 0 to 250 frames");
            let preroll = a.f64("preroll").unwrap_or(5.0);
            ensure!((0.0..=30.0).contains(&preroll), "preroll: 0 to 30 seconds");
            for x in &mut items {
                ensure!(x.to > x.from, "'{}' ends before it begins", x.name);
                (x.from, x.to) = ((x.from - handles).max(0), x.to + handles);
                ensure!(rate.from_frame(x.to - x.from).secs() <= 6.0 * 3600.0, "'{}' is longer than six hours", x.name)
            }
            d.start(&app.engine, &id, items, base(rate), rate.to_frame_round(Time::from_secs(preroll)))?
        }
        "tape" => {
            ensure!(crate::doors::person(app, c), "the person at this Mac puts a tape into a deck, and says so in the window. Nothing was done");
            d.tape_is_in()?
        }
        x => bail!("action: start, stop, tape (the one that it waits for is in) or state, not {x}"),
    }
    let b = d.batch();
    let rate = card::known().into_iter().find(|i| i.id == b.source).and_then(|i| i.formats.first().map(|f| f.2)).unwrap_or(FrameRate::new(25, 1));
    let one = |x: &deck::Done| {
        let mut o = json!({"name": x.item.name, "reel": x.item.reel, "in": tc(rate, x.item.from), "out": tc(rate, x.item.to)});
        if x.error.is_empty() {
            (o["path"], o["media"], o["repeated"]) = (json!(x.path), json!(mid(x.media)), json!(x.repeated))
        } else {
            o["error"] = json!(x.error)
        }
        o
    };
    Ok(json!({"on": b.on, "number": b.n, "of": b.of, "does": b.does, "reel": b.reel, "done": b.done.iter().map(one).collect::<Vec<_>>()}))
}
