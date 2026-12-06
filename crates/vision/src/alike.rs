//! Which photographs belong together: taken one after the other with one camera, of the same thing, in the same light.
//!
//! Only neighbours in time are compared, so a thousand photographs cost a thousand comparisons, and a set is always a stretch of the row.

/// What is known of a photograph. All of them are in the order in which they were taken.
#[derive(Clone, Debug, Default)]
pub struct Shot {
    /// Seconds; None = the file does not say it.
    pub time: Option<i64>,
    pub camera: String,
    /// Light that the camera let in, in stops: log2(seconds x ISO / aperture²).
    pub exposure: Option<f64>,
    /// White balance as shot.
    pub kelvin: Option<f64>,
    /// How bright the picture came out, in stops.
    pub bright: f64,
    /// `search::Entry::print`: unit length.
    pub print: Vec<f32>,
}
impl Shot {
    /// Seconds, aperture and ISO as `exposure`.
    pub fn stops(seconds: f64, aperture: f64, iso: f64) -> Option<f64> {
        let h = seconds * iso / (aperture * aperture);
        (h.is_finite() && h > 0.0).then(|| h.log2())
    }
}
/// Photographs that belong together, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub from: usize,
    /// The first that is none of them.
    pub to: usize,
    /// The longest pause between two of them; None = not all files say when they were taken.
    pub pause_s: Option<i64>,
    /// How alike the two neighbours are that are least alike, 0..1.
    pub alike: f32,
}
/// Pauses in seconds, and how alike two photographs have to be that are no further apart.
const NEAR: [(i64, f32); 3] = [(3, 0.50), (60, 0.62), (900, 0.75)];
/// After a longer pause people are others, however alike the photos are: in the same clothes before the same wall the next one stands there.
const SITTING: i64 = 60;
/// Without times only the pictures speak.
const UNTIMED: f32 = 0.75;
/// Stops by which the light of a scene may differ from one photograph to the next, and from the first of a set.
const LIGHT: [f64; 2] = [1.0, 1.5];
/// Stops that it may differ by besides, where nothing of the camera was changed and the photos are seconds apart: who comes into the picture, or a door that opens, is no
/// other light.
const STAYS: [f64; 2] = [0.6, 0.4];
/// Mireds of the white balance as shot: daylight and lamps are 150 apart and more, what an automatic does within a burst is a tenth of it.
const WHITE: f64 = 80.0;

/// Light of the scene itself: what came out, less what the camera let in.
fn scene(s: &Shot) -> Option<f64> {
    s.exposure.map(|e| s.bright - e)
}
/// Nothing of the camera was changed between them, and not more than so many seconds went by.
fn untouched(a: &Shot, b: &Shot, seconds: i64) -> bool {
    a.exposure.zip(b.exposure).is_some_and(|(x, y)| (x - y).abs() < 0.06) && a.time.zip(b.time).is_some_and(|(x, y)| (y - x).abs() <= seconds)
}
fn same_light(a: &Shot, b: &Shot, most: f64) -> bool {
    let light = scene(a).zip(scene(b)).is_none_or(|(x, y)| (x - y).abs() <= most);
    let white = a.kelvin.zip(b.kelvin).is_none_or(|(x, y)| (1e6 / x.max(1.0) - 1e6 / y.max(1.0)).abs() <= WHITE);
    light && white
}
/// Stretches of photographs that belong together, of two and more. `strict`: 0..1, 0.5 = as usual; more wants them more alike. `people`: somebody is in it (asked only
/// where it matters).
pub fn sets(shots: &[Shot], strict: f32, people: &dyn Fn(usize) -> bool) -> Vec<Set> {
    let more = (strict.clamp(0.0, 1.0) - 0.5) * 0.4;
    let mut out: Vec<Set> = vec![];
    let mut i = 0;
    while i < shots.len() {
        let (mut to, mut alike, mut pause) = (i + 1, 1f32, Some(0i64));
        while to < shots.len() {
            let (a, b) = (&shots[to - 1], &shots[to]);
            let gap = a.time.zip(b.time).map(|(x, y)| (y - x).abs());
            let want = match gap {
                Some(g) => NEAR.iter().find(|n| g <= n.0).map(|n| n.1),
                None => Some(UNTIMED),
            };
            let Some(want) = want.map(|w| (w + more).clamp(0.05, 0.98)) else { break };
            let s = crate::search::alike(&a.print, &b.print);
            // (the first one holds the set together: many small steps do not lead to another scene)
            let first = crate::search::alike(&shots[i].print, &b.print);
            let near = LIGHT[0] + if untouched(a, b, 3) { STAYS[0] } else { 0.0 };
            let all = LIGHT[1] + if untouched(&shots[i], b, 10) { STAYS[1] } else { 0.0 };
            if a.camera != b.camera || s < want || first < want - 0.2 || !same_light(a, b, near) || !same_light(&shots[i], b, all) {
                break;
            }
            if gap.is_some_and(|g| g > SITTING) && (people(to - 1) || people(to)) {
                break;
            }
            alike = alike.min(s);
            pause = pause.zip(gap).map(|(p, g)| p.max(g));
            to += 1;
        }
        if to - i > 1 {
            out.push(Set { from: i, to, pause_s: pause, alike });
        }
        i = to;
    }
    out
}
/// Stops that each photograph of a set needs to come out like `like`, where the camera changed its exposure and the picture shows that it did: a picture
/// that stayed as bright was taken in other light, and is left as it is.
pub fn evened(set: &[Shot], like: usize) -> Vec<f64> {
    let Some(r) = set.get(like) else { return vec![0.0; set.len()] };
    set.iter()
        .map(|s| {
            let Some((e, r_e)) = s.exposure.zip(r.exposure) else { return 0.0 };
            let (by, seen) = (e - r_e, s.bright - r.bright);
            // a third of a stop is the smallest step of a camera; the numbers in a file are rounded by up to a twentieth
            if by.abs() < 0.1 || seen / by < 0.4 { 0.0 } else { -(by * 100.0).round() / 100.0 }
        })
        .collect()
}
/// The photograph of a set that the others are evened to: the one of middle exposure, so that none has to go far.
pub fn middle(set: &[Shot]) -> usize {
    let mut at: Vec<usize> = (0..set.len()).filter(|i| set[*i].exposure.is_some()).collect();
    at.sort_by(|a, b| set[*a].exposure.unwrap_or(0.0).total_cmp(&set[*b].exposure.unwrap_or(0.0)).then(a.cmp(b)));
    at.get(at.len().saturating_sub(1) / 2).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Pictures of a scene: the more `off`, the less alike to `off` = 0.
    fn print(scene: usize, off: f32) -> Vec<f32> {
        let mut v = vec![0f32; 16];
        v[scene] = (1.0 - off * off).sqrt();
        v[15] = off;
        v
    }
    fn shot(time: i64, scene: usize) -> Shot {
        Shot { time: Some(time), camera: "Z f".into(), exposure: Some(0.0), kelvin: Some(5500.0), bright: -2.5, print: print(scene, 0.1) }
    }
    fn found(s: &[Shot]) -> Vec<(usize, usize)> {
        sets(s, 0.5, &|_| false).iter().map(|s| (s.from, s.to)).collect()
    }
    #[test]
    fn a_burst_is_a_set_and_a_single_photo_is_none() {
        let s: Vec<Shot> = [(0, 0), (0, 0), (1, 0), (40, 1), (90, 2), (91, 2)].map(|(t, n)| shot(t, n)).to_vec();
        assert_eq!(found(&s), [(0, 3), (4, 6)]);
        assert_eq!(sets(&s, 0.5, &|_| false)[0].pause_s, Some(1));
    }
    #[test]
    fn the_same_thing_much_later_is_another_set() {
        let s: Vec<Shot> = [0, 1, 5000, 5001].map(|t| shot(t, 0)).to_vec();
        assert_eq!(found(&s), [(0, 2), (2, 4)]);
    }
    /// Two people in the same clothes before the same wall, ten minutes apart: the photos are alike, and each is of somebody else. A thing is the same thing.
    #[test]
    fn who_comes_minutes_later_is_somebody_else() {
        let s: Vec<Shot> = [0, 1, 609, 610].map(|t| shot(t, 0)).to_vec();
        let of = |people: &dyn Fn(usize) -> bool| sets(&s, 0.5, people).iter().map(|s| (s.from, s.to)).collect::<Vec<_>>();
        assert_eq!(of(&|_| true), [(0, 2), (2, 4)]);
        assert_eq!(of(&|_| false), [(0, 4)]);
    }
    #[test]
    fn another_camera_or_other_light_ends_it() {
        let mut s = vec![shot(0, 0); 4];
        s[2].camera = "A7R V".into();
        s[3].camera = "A7R V".into();
        assert_eq!(found(&s), [(0, 2), (2, 4)]);
        // the sun goes: as much exposure, two stops darker
        let mut s = vec![shot(0, 0); 4];
        (s[2].bright, s[3].bright) = (-4.5, -4.5);
        assert_eq!(found(&s), [(0, 2), (2, 4)]);
        // into a room with lamps
        let mut s = vec![shot(0, 0); 4];
        (s[2].kelvin, s[3].kelvin) = (Some(2900.0), Some(2900.0));
        assert_eq!(found(&s), [(0, 2), (2, 4)]);
    }
    /// A door opens, somebody comes into the picture: seconds apart and nothing of the camera was changed, so it is the same light. Twice as much is another.
    #[test]
    fn who_comes_into_the_picture_is_no_other_light() {
        let mut s = vec![shot(0, 0), shot(1, 0), shot(2, 0), shot(3, 0)];
        (s[1].bright, s[2].bright, s[3].bright) = (-1.45, -0.9, -0.95);
        assert_eq!(found(&s), [(0, 4)]);
        // minutes later it is
        (s[1].time, s[2].time, s[3].time) = (Some(40), Some(41), Some(42));
        assert_eq!(found(&s)[0], (1, 4));
        // and where the camera let in more light for it
        let mut s = vec![shot(0, 0), shot(1, 0)];
        (s[1].exposure, s[1].bright) = (Some(0.5), -0.7);
        assert!(found(&s).is_empty(), "{:?}", found(&s))
    }
    /// The camera lets in two stops more and the picture is two stops brighter: the light of the scene is what it was.
    #[test]
    fn an_exposure_that_jumps_does_not_end_it() {
        let mut s = vec![shot(0, 0); 4];
        (s[2].exposure, s[2].bright) = (Some(2.0), -0.5);
        assert_eq!(found(&s), [(0, 4)]);
    }
    #[test]
    fn small_steps_do_not_lead_to_another_scene() {
        let s: Vec<Shot> = (0..8).map(|i| {
            let a = i as f32 * 0.35;
            let mut v = vec![0f32; 16];
            (v[0], v[1]) = (a.cos(), a.sin());
            Shot { print: v, ..shot(i, 0) }
        }).collect();
        assert!(found(&s).iter().all(|(a, b)| b - a < 5), "{:?}", found(&s));
    }
    #[test]
    fn without_times_the_pictures_speak() {
        let mut s = vec![shot(0, 0), shot(0, 0), shot(0, 1)];
        s.iter_mut().for_each(|s| s.time = None);
        assert_eq!(found(&s), [(0, 2)]);
        assert_eq!(sets(&s, 0.5, &|_| false)[0].pause_s, None);
    }
    #[test]
    fn what_the_camera_changed_is_taken_back_and_what_the_light_did_is_not() {
        let mut s = vec![shot(0, 0); 5];
        (s[1].exposure, s[1].bright) = (Some(0.67), -1.9);
        (s[2].exposure, s[2].bright) = (Some(-1.0), -3.3);
        // a cloud: the automatic made up for it, the picture is as bright as before
        (s[3].exposure, s[3].bright) = (Some(1.0), -2.5);
        s[4].exposure = None;
        assert_eq!(middle(&s), 0);
        assert_eq!(evened(&s, 0), [0.0, -0.67, 1.0, 0.0, 0.0]);
        assert_eq!(middle(&[]), 0);
    }
}
