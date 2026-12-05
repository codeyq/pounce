//! The law of faders: decibels and the way of the cap (ui-spec C-37). Faders in the window and on a control surface have the same.

/// dB → position.
pub const FADER: [(f32, f32); 12] = [
    (12.0, 1.0),
    (6.0, 0.875),
    (0.0, 0.75),
    (-5.0, 0.64),
    (-10.0, 0.53),
    (-15.0, 0.43),
    (-20.0, 0.34),
    (-30.0, 0.215),
    (-40.0, 0.13),
    (-50.0, 0.07),
    (-60.0, 0.03),
    (-70.0, 0.0),
];
/// Silence.
pub const FADER_MIN: f32 = -70.0;
pub fn fader_pos(db: f32) -> f32 {
    table(&FADER, db)
}
pub fn fader_db(pos: f32) -> f32 {
    let mut rev = FADER;
    rev.iter_mut().for_each(|x| *x = (x.1, x.0));
    table(&rev, pos)
}
/// Between the rows of a table that falls.
pub fn table(t: &[(f32, f32)], x: f32) -> f32 {
    if x >= t[0].0 {
        return t[0].1;
    }
    for w in t.windows(2) {
        if x >= w[1].0 {
            return w[1].1 + (w[0].1 - w[1].1) * (x - w[1].0) / (w[0].0 - w[1].0);
        }
    }
    t[t.len() - 1].1
}
