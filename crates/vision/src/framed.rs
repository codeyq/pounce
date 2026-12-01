//! What a reframed picture holds of its subject: for choosing the subject of a reframing, and for saying honestly how well it worked.
use crate::geom::*;
use crate::reframe::{Interest, Kind, ReframePath, Sighting};
use serde::{Deserialize, Serialize};

/// The subject of one sighting: what it is about before what merely catches the eye, larger before smaller, near `point` when one was given.
pub fn subject(s: &Sighting, point: Option<[f32; 2]>) -> Option<&Interest> {
    let rank = |k: Kind| match k {
        Kind::Object => 3,
        Kind::Face => 2,
        Kind::Person => 1,
        Kind::Salient => 0,
    };
    let away = |i: &Interest| point.map_or(0.0, |p| { let c = i.bounds.center(); (c[0] - p[0]).hypot(c[1] - p[1]) });
    s.interests.iter().max_by(|a, b| rank(a.kind).cmp(&rank(b.kind)).then((a.weight * a.bounds.area() - away(a)).total_cmp(&(b.weight * b.bounds.area() - away(b)))))
}
/// Leaves only what belongs to the wanted subject: a kind, or what lies at a point.
pub fn only(seen: &[Sighting], kind: Option<Kind>, point: Option<[f32; 2]>) -> Vec<Sighting> {
    seen.iter()
        .map(|s| {
            let mut v: Vec<Interest> = s.interests.iter().filter(|i| kind.is_none_or(|k| i.kind == k)).copied().collect();
            if let Some(p) = point {
                // what is at the point before what is only near it
                let hit = v.iter().any(|i| i.bounds.contains(p));
                v.retain(|i| if hit { i.bounds.contains(p) } else { i.bounds.scaled(1.4).contains(p) });
            }
            Sighting { frame: s.frame, interests: v }
        })
        .collect()
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Held {
    /// Sightings that show a subject.
    pub samples: usize,
    /// Mean share of the subject's box that is inside of the frame.
    pub visible: f64,
    /// Share of the sightings with the middle of the subject inside of the safe area (the inner 80 % of the frame).
    pub centred: f64,
    /// Share of the sightings in which the subject is wider or higher than the frame: it cannot all be shown.
    pub too_large: f64,
}
/// How much of the subject the planned crops hold.
pub fn held(path: &ReframePath, seen: &[Sighting]) -> Held {
    let mut h = Held::default();
    for s in seen {
        let (Some(i), Some(c)) = (subject(s, None), path.at(s.frame)) else { continue };
        let b = i.bounds;
        let (x0, y0) = (c.center[0] - c.width * 0.5, c.center[1] - c.height * 0.5);
        let crop = Box2::new(x0 as f32, y0 as f32, c.width as f32, c.height as f32);
        let part = b.intersect(&crop);
        let share = if b.area() > 1e-9 { (part.w.max(0.0) * part.h.max(0.0) / b.area()) as f64 } else { 0.0 };
        let m = b.center().map(|v| v as f64);
        let inside = |v: f64, c: f64, w: f64| (v - c).abs() <= w * 0.4 + 1e-9;
        h.samples += 1;
        h.visible += share.clamp(0.0, 1.0);
        h.centred += (inside(m[0], c.center[0], c.width) && inside(m[1], c.center[1], c.height)) as u8 as f64;
        h.too_large += (b.w as f64 > c.width * 1.02 || b.h as f64 > c.height * 1.02) as u8 as f64;
    }
    let n = h.samples.max(1) as f64;
    Held { samples: h.samples, visible: h.visible / n, centred: h.centred / n, too_large: h.too_large / n }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reframe::ReframeOptions;
    fn walker(n: i64) -> Vec<Sighting> {
        // a person crosses the picture while something shiny stands at the left
        (0..n)
            .map(|i| {
                let x = 0.15 + 0.7 * i as f32 / n as f32;
                Sighting {
                    frame: i * 5,
                    interests: vec![
                        Interest { kind: Kind::Person, bounds: Box2::centered([x, 0.55], 0.10, 0.6), weight: 0.9 },
                        Interest { kind: Kind::Salient, bounds: Box2::centered([0.1, 0.2], 0.2, 0.2), weight: 1.0 },
                    ],
                }
            })
            .collect()
    }
    #[test]
    fn a_walker_stays_in_the_safe_area() {
        let seen = walker(40);
        for aspect in [9.0 / 16.0, 1.0, 0.8] {
            let o = ReframeOptions { aspect, ..Default::default() };
            let p = ReframePath::plan(&seen, 0, 195, &[], 16.0 / 9.0, &o).unwrap();
            let h = held(&p, &seen);
            println!("{aspect:.2}: {h:?}");
            assert!(h.centred >= 0.98 && h.visible >= 0.95 && h.too_large == 0.0, "{aspect}: {h:?}");
        }
    }
    #[test]
    fn another_subject_can_be_chosen() {
        let seen = walker(40);
        let shiny = only(&seen, Some(Kind::Salient), None);
        let o = ReframeOptions { aspect: 9.0 / 16.0, ..Default::default() };
        let p = ReframePath::plan(&shiny, 0, 195, &[], 16.0 / 9.0, &o).unwrap();
        assert!(held(&p, &shiny).centred >= 0.98);
        let c = p.at(190).unwrap();
        assert!(c.center[0] < 0.35, "it stays with what was chosen: {c:?}");
        // a point picks what is there
        let at = only(&seen[..1], None, Some([0.1, 0.2]));
        assert!(at[0].interests.len() == 1 && at[0].interests[0].kind == Kind::Salient);
        // what is wider than the frame is said to be
        let wide = vec![Sighting { frame: 0, interests: vec![Interest { kind: Kind::Salient, bounds: Box2::new(0.05, 0.3, 0.9, 0.5), weight: 1.0 }] }];
        let p = ReframePath::plan(&wide, 0, 10, &[], 16.0 / 9.0, &o).unwrap();
        let h = held(&p, &wide);
        assert!(h.too_large == 1.0 && h.visible < 0.6 && h.centred == 1.0, "{h:?}");
    }
}
