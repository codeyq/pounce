//! Scripted automation: text commands that target widgets by path and are replayed as input events.
//!
//! ```text
//! click inspector/Zoom            press and release
//! dblclick P | rclick P | hover P
//! drag P dx dy [steps]            press at the center, move, release
//! dragto P Q                      drag from one widget to another
//! press P | release               keep a button down between commands
//! scroll P dx dy                  precise scroll gesture
//! wheel P notches                 mouse wheel
//! pinch P amount
//! smartzoom P                     double tap with two fingers
//! fling P dx dy                   scroll gesture that rolls out (momentum) by as much again
//! swipe P left|right|up|down      three fingers
//! force P                         press harder than a click, release
//! touch P tap|double|hold         a finger on a display that feels it
//! touch P drag dx dy              one finger; touch P scroll dx dy, touch P pinch 0.2: two; touch P swipe left|right: three
//! touch P pen dx dy [from to]     a pen, and how hard it is pressed at the beginning and at the end (0 to 1)
//! type some text                  text input to the focused editor
//! set P value                     focus a field, replace its text, Return
//! key cmd+shift+z
//! keydown b | keyup b            hold a key while other lines run (quasimodes, held keys)
//! focus P                         keyboard focus without a press
//! command edit.undo               application command
//! mouse x y | down x y | up x y   raw pointer, in the window it is in
//! window KEY | window main        move the raw pointer to another window
//! mods shift+alt                  hold modifiers (empty = none)
//! wait 0.5                        let time pass (seconds)
//! ```
use super::input::*;
use super::{Id, Ui};
use pn_base::{Result, Vec2, bail, ensure, vec2};

/// One replay step: events to deliver in a frame, seconds to advance, optional focus request.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    pub events: Vec<Event>,
    pub dt: f32,
    pub focus: Option<Id>,
    /// The widget that a press or a wheel of it is meant for.
    pub on: Option<Id>,
}
fn ev(e: Event) -> Step {
    Step { events: vec![e], dt: 1.0 / 120.0, focus: None, on: None }
}

/// Modifiers by name: `shift+alt`.
fn mods(s: &str) -> Option<Mods> {
    Shortcut::parse(&format!("{s}+a")).map(|k| k.mods)
}
/// Translate one script line into steps using the automation tree of the last frame.
pub fn steps(ui: &Ui, line: &str) -> Result<Vec<Step>> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return Ok(vec![]);
    }
    let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    // Widgets of another window: the pointer goes there first.
    let window = std::cell::Cell::new(ui.input.win);
    let meant = std::cell::Cell::new(None);
    let at = |p: &str| -> Result<Vec2> {
        let Some(n) = ui.tree().find(p) else { bail!("no widget '{p}'") };
        window.set(n.win);
        meant.set(meant.get().or(Some(n.id)));
        ensure!(!n.visible.is_empty(), "widget '{p}' is scrolled out of view");
        Ok(n.center())
    };
    let mv = |p: Vec2, from: Vec2| Event::MouseMove { pos: p, delta: p - from };
    let cur = ui.input.mouse;
    let click = |p: Vec2, b: MouseButton, n: u32| {
        let mut v = vec![ev(mv(p, cur))];
        for i in 1..=n {
            v.push(ev(Event::MouseDown { pos: p, button: b, clicks: i }));
            v.push(ev(Event::MouseUp { pos: p, button: b }));
        }
        v
    };
    let nums = |s: &str| -> Result<Vec<f32>> {
        s.split_whitespace().map(|x| x.parse::<f32>().map_err(|_| pn_base::anyhow!("not a number: {x}"))).collect()
    };
    // Path followed by numbers.
    let path_nums = |s: &str, min: usize| -> Result<(String, Vec<f32>)> {
        let mut words: Vec<&str> = s.split_whitespace().collect();
        let mut n = vec![];
        while let Some(v) = words.last().and_then(|w| w.parse::<f32>().ok()) {
            if words.len() == 1 {
                break;
            }
            n.insert(0, v);
            words.pop();
        }
        ensure!(n.len() >= min, "'{line}': expected {min} numbers after the path");
        Ok((words.join(" "), n))
    };
    let drag = |a: Vec2, b: Vec2, n: usize| {
        let mut v = vec![ev(mv(a, cur)), ev(Event::MouseDown { pos: a, button: MouseButton::Left, clicks: 1 })];
        let mut last = a;
        for i in 1..=n {
            let p = a + (b - a) * (i as f32 / n as f32);
            v.push(ev(mv(p, last)));
            last = p;
        }
        v.push(ev(Event::MouseUp { pos: b, button: MouseButton::Left }));
        v
    };
    let key = |s: &str| -> Result<Vec<Step>> {
        let Some(k) = Shortcut::parse(s) else { bail!("unknown key '{s}'") };
        Ok(vec![
            ev(Event::Key { key: k.key, mods: k.mods, repeat: false }),
            ev(Event::KeyUp { key: k.key, mods: Mods::NONE }),
            ev(Event::Mods(Mods::NONE)),
        ])
    };
    let mut out = match verb {
        "click" => click(at(rest)?, MouseButton::Left, 1),
        "dblclick" => click(at(rest)?, MouseButton::Left, 2),
        "tripleclick" => click(at(rest)?, MouseButton::Left, 3),
        "rclick" => click(at(rest)?, MouseButton::Right, 1),
        "hover" => vec![ev(mv(at(rest)?, cur))],
        "press" => {
            let p = at(rest)?;
            vec![ev(mv(p, cur)), ev(Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 })]
        }
        "release" => vec![ev(Event::MouseUp { pos: cur, button: MouseButton::Left })],
        "drag" => {
            let (p, n) = path_nums(rest, 2)?;
            let (n, steps) = if n.len() >= 3 { (&n[..2], n[2] as usize) } else { (&n[..], 4) };
            let a = at(&p)?;
            drag(a, a + vec2(n[0], n[1]), steps.max(1))
        }
        "dragto" => {
            let Some((p, q)) = rest.split_once(" -> ").or_else(|| rest.split_once(' ')) else { bail!("dragto needs two paths") };
            drag(at(p.trim())?, at(q.trim())?, 8)
        }
        "scroll" => {
            let (p, n) = path_nums(rest, 2)?;
            ensure!(n[0] != 0.0 || n[1] != 0.0, "a scroll by 0 0 moves nothing");
            let p = at(&p)?;
            let e = |d: Vec2, phase| Event::Scroll { pos: p, delta: d, precise: true, phase };
            vec![
                ev(mv(p, cur)),
                ev(e(vec2(0.0, 0.0), Phase::Began)),
                ev(e(vec2(n[0], n[1]), Phase::Changed)),
                ev(e(vec2(0.0, 0.0), Phase::Ended)),
            ]
        }
        "wheel" => {
            let (p, n) = path_nums(rest, 1)?;
            ensure!(n[0] != 0.0, "a wheel that does not turn moves nothing");
            let p = at(&p)?;
            vec![ev(mv(p, cur)), ev(Event::Scroll { pos: p, delta: vec2(0.0, n[0] * 48.0), precise: false, phase: Phase::None })]
        }
        "pinch" => {
            let (p, n) = path_nums(rest, 1)?;
            ensure!(n[0] != 0.0, "a pinch by 0 changes nothing");
            let p = at(&p)?;
            vec![ev(mv(p, cur)), ev(Event::Magnify { pos: p, amount: n[0] })]
        }
        "smartzoom" => {
            let p = at(rest)?;
            vec![ev(mv(p, cur)), ev(Event::SmartZoom { pos: p })]
        }
        "fling" => {
            let (p, n) = path_nums(rest, 2)?;
            let p = at(&p)?;
            let e = |d: Vec2, phase| Event::Scroll { pos: p, delta: d, precise: true, phase };
            let d = vec2(n[0], n[1]);
            let mut v = vec![ev(mv(p, cur)), ev(e(vec2(0.0, 0.0), Phase::Began)), ev(e(d, Phase::Changed)), ev(e(vec2(0.0, 0.0), Phase::Ended))];
            // half, a quarter, … and the rest
            v.extend([0.5, 0.25, 0.125, 0.125].map(|k| ev(e(d * k, Phase::Momentum))));
            v.push(ev(e(vec2(0.0, 0.0), Phase::MomentumEnded)));
            v
        }
        "swipe" => {
            let Some((p, dir)) = rest.rsplit_once(' ') else { bail!("swipe needs a path and left, right, up or down") };
            let p = at(p.trim())?;
            let delta = match dir {
                // the signs of the system
                "left" => vec2(1.0, 0.0),
                "right" => vec2(-1.0, 0.0),
                "up" => vec2(0.0, 1.0),
                "down" => vec2(0.0, -1.0),
                _ => bail!("swipe left, right, up or down, not '{dir}'"),
            };
            vec![ev(mv(p, cur)), ev(Event::Swipe { pos: p, delta })]
        }
        "force" => {
            let p = at(rest)?;
            vec![
                ev(mv(p, cur)),
                ev(Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 }),
                ev(Event::Pressure { stage: 1, pressure: 0.6 }),
                ev(Event::Pressure { stage: 2, pressure: 0.9 }),
                ev(Event::Pressure { stage: 1, pressure: 0.2 }),
                ev(Event::Pressure { stage: 0, pressure: 0.0 }),
                ev(Event::MouseUp { pos: p, button: MouseButton::Left }),
            ]
        }
        "touch" => {
            let kinds = ["tap", "double", "hold", "drag", "scroll", "pinch", "swipe", "pen"];
            let words: Vec<&str> = rest.split_whitespace().collect();
            let Some(i) = words.iter().rposition(|w| kinds.contains(w)).filter(|i| *i > 0) else { bail!("touch needs a path and one of {}", kinds.join(", ")) };
            let (p, kind) = (at(&words[..i].join(" "))?, words[i]);
            let left = words.get(i + 1).copied().unwrap_or("");
            let n = if kind == "swipe" { vec![] } else { nums(&words[i + 1..].join(" "))? };
            let least = match kind {
                "drag" | "scroll" | "pen" => 2,
                "pinch" => 1,
                _ => 0,
            };
            ensure!(n.len() >= least && !(least > 0 && n[..least].iter().all(|x| *x == 0.0)), "'{line}': {kind} needs {least} numbers that are not 0");
            let touch = |id: u64, pos: Vec2, phase: TouchPhase, pressure: Option<f32>| Event::Touch { id, pos, phase, pressure };
            let one = |e: Vec<Event>, dt: f32| Step { events: e, dt, focus: None, on: None };
            const N: usize = 8;
            // fingers from places, moved to others together
            let go = |from: &[Vec2], to: &dyn Fn(usize, f32) -> Vec2| {
                let all = |phase: TouchPhase, k: f32| from.iter().enumerate().map(|(i, _)| touch(i as u64 + 1, to(i, k), phase, None)).collect::<Vec<_>>();
                let mut v = vec![one(all(TouchPhase::Began, 0.0), 1.0 / 60.0)];
                v.extend((1..=N).map(|i| one(all(TouchPhase::Moved, i as f32 / N as f32), 1.0 / 60.0)));
                // (it stands still before it goes up: nothing rolls on)
                v.push(one(vec![], 0.1));
                v.push(one(all(TouchPhase::Moved, 1.0), 0.1));
                v.push(one(all(TouchPhase::Ended, 1.0), 1.0 / 60.0));
                v
            };
            let tap = |held: f32| vec![one(vec![touch(1, p, TouchPhase::Began, None)], held), one(vec![touch(1, p, TouchPhase::Ended, None)], 1.0 / 60.0)];
            match kind {
                "tap" => tap(0.05),
                "double" => [tap(0.05), tap(0.05)].concat(),
                "hold" => {
                    let mut v = tap(0.05);
                    v.insert(1, one(vec![], super::touch::HOLD as f32 + 0.05));
                    v
                }
                "drag" => go(&[p], &|_, k| p + vec2(n[0], n[1]) * k),
                "scroll" => {
                    let side = [vec2(-20.0, 0.0), vec2(20.0, 0.0)];
                    go(&side, &|i, k| p + side[i] + vec2(n[0], n[1]) * k)
                }
                "pinch" => {
                    let side = [vec2(-40.0, 0.0), vec2(40.0, 0.0)];
                    go(&side, &|i, k| p + side[i] * (1.0 + n[0] * k))
                }
                "swipe" => {
                    let d = match left {
                        "left" => -120.0,
                        "right" => 120.0,
                        _ => bail!("swipe left or right, not '{left}'"),
                    };
                    let side = [vec2(-30.0, 0.0), vec2(0.0, 0.0), vec2(30.0, 0.0)];
                    go(&side, &|i, k| p + side[i] + vec2(d, 0.0) * k)
                }
                _ => {
                    let (a, b) = (n.get(2).copied().unwrap_or(1.0), n.get(3).or(n.get(2)).copied().unwrap_or(1.0));
                    ensure!([a, b].iter().all(|x| (0.0..=1.0).contains(x)), "'{line}': a pen is pressed with 0 to 1");
                    let pen = |phase, k: f32| one(vec![touch(1, p + vec2(n[0], n[1]) * k, phase, Some(a + (b - a) * k))], 1.0 / 60.0);
                    let mut v = vec![pen(TouchPhase::Began, 0.0)];
                    v.extend((1..=2 * N).map(|i| pen(TouchPhase::Moved, i as f32 / (2 * N) as f32)));
                    v.push(pen(TouchPhase::Ended, 1.0));
                    v
                }
            }
        }
        "type" => vec![ev(Event::Text(rest.into()))],
        "set" => {
            let Some((p, v)) = rest.rsplit_once(' ') else { bail!("set needs a path and a value") };
            let Some(n) = ui.tree().find(p) else { bail!("no widget '{p}'") };
            let mut v_steps = vec![Step { events: vec![], dt: 1.0 / 120.0, focus: Some(n.id), on: None }];
            // a number that has the focus is being typed into already; a timecode opens with Enter
            v_steps.extend(key("enter")?.into_iter().take(1).filter(|_| n.role == super::Role::Timecode));
            v_steps.push(ev(Event::Edit(crate::text::edit::EditCmd::SelectAll)));
            v_steps.push(ev(Event::Text(v.into())));
            v_steps.extend(key("enter")?);
            v_steps
        }
        "key" => key(rest)?,
        // Modifiers of a held key stay down with it; a bare modifier works too (keydown shift).
        "keydown" | "keyup" => {
            let down = verb == "keydown";
            match (Shortcut::parse(rest), mods(rest)) {
                (Some(k), _) if down => vec![ev(Event::Key { key: k.key, mods: k.mods, repeat: false })],
                (Some(k), _) => vec![ev(Event::KeyUp { key: k.key, mods: Mods::NONE }), ev(Event::Mods(Mods::NONE))],
                (None, Some(m)) => vec![ev(Event::Mods(if down { ui.input.mods.with(m) } else { ui.input.mods.without(m) }))],
                _ => bail!("unknown key '{rest}'"),
            }
        }
        "focus" => {
            let Some(n) = ui.tree().find(rest) else { bail!("no widget '{rest}'") };
            vec![Step { events: vec![], dt: 1.0 / 120.0, focus: Some(n.id), on: None }]
        }
        "command" => vec![ev(Event::Command(rest.into()))],
        "mods" => vec![ev(Event::Mods(if rest.is_empty() { Mods::NONE } else { mods(rest).unwrap_or_default() }))],
        "mouse" | "down" | "up" => {
            let n = nums(rest)?;
            ensure!(n.len() == 2, "{verb} needs x y");
            let p = vec2(n[0], n[1]);
            match verb {
                "mouse" => vec![ev(mv(p, cur))],
                "down" => vec![ev(mv(p, cur)), ev(Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 })],
                _ => vec![ev(Event::MouseUp { pos: p, button: MouseButton::Left })],
            }
        }
        "window" => {
            let Some(w) = (if rest == "main" { Some(super::WindowId::MAIN) } else { ui.window_named(rest) }) else {
                bail!("no window '{rest}'")
            };
            vec![ev(Event::Window(w))]
        }
        "wait" => {
            let n = nums(rest)?;
            let secs = n.first().copied().unwrap_or(0.1).clamp(0.0, 60.0);
            let frames = (secs * 60.0).ceil().max(1.0) as usize;
            vec![Step { events: vec![], dt: secs / frames as f32, focus: None, on: None }; frames]
        }
        _ => bail!("unknown command '{verb}'"),
    };
    for st in &mut out {
        if st.events.iter().any(|e| matches!(e, Event::MouseDown { .. } | Event::Scroll { .. } | Event::Magnify { .. })) {
            st.on = meant.get();
        }
    }
    if window.get() != ui.input.win {
        out.insert(0, ev(Event::Window(window.get())));
    }
    Ok(out)
}
