//! A slate that claps in front of somebody.
use super::people::*;
use pn_vision::frames::Picture;

/// A slate in front of people: its sticks stand open by `open` (0 to 1), it is at (dx, dy) from its place; `away`: down out of the picture.
pub fn scene(board: &Picture, back: &Picture, open: f32, d: [f32; 2], away: f32) -> Picture {
    let mut p = back.clone();
    let (bw, bh) = (board.w as i32, board.h as i32);
    let (x0, y0) = (430 + d[0].round() as i32, 250 + (d[1] + away * 400.0).round() as i32);
    let mut put = |x: i32, y: i32, c: [u8; 3]| {
        if (0..960).contains(&x) && (0..540).contains(&y) {
            let o = (y * 960 + x) as usize * 4;
            p.bgra[o..o + 3].copy_from_slice(&c)
        }
    };
    for y in 0..bh {
        for x in 0..bw {
            let o = (y * bw + x) as usize * 4;
            put(x0 + x, y0 + y, [board.bgra[o], board.bgra[o + 1], board.bgra[o + 2]]);
        }
    }
    // two sticks of 26 points over the board, striped; the upper one turns around the left end
    let a = -open * 0.55;
    let stripe = |u: i32| if (u / 36) % 2 == 0 { [245u8, 245, 245] } else { [20, 20, 20] };
    for u in 0..bw {
        for v in 0..26 {
            put(x0 + u, y0 - 26 + v, stripe(u));
            for q in 0..2 {
                // (twice as fine: turned pixels leave no holes)
                let (fu, fv) = (u as f32 + q as f32 * 0.5, v as f32 - 26.0);
                put(x0 + (fu * a.cos() - fv * a.sin()) as i32, y0 - 26 + (fu * a.sin() + fv * a.cos()) as i32, stripe(u + 18));
            }
        }
    }
    p
}
/// Who stands behind it: still, or swaying from one side to the other and back (drawn once for every place).
pub fn people(busy: bool) -> Vec<Picture> {
    let one = |i: usize| portrait(960, 540, &[Place { who: Person::cast(1), head: [0.15 + 0.004 * i as f32, 0.35 + 0.002 * i as f32], size: 0.18 }], 1.0);
    (0..if busy { 8 } else { 1 }).map(one).collect()
}
pub fn back(v: &[Picture], i: usize) -> &Picture {
    let n = 2 * v.len() - 1;
    &v[(i % n).min(n - 1 - i % n).min(v.len() - 1)]
}
/// Open and close in some pictures: 4 s at 25 a second; they are closed for the first time in picture `at`.
pub fn take(board: &Picture, at: usize, closing: usize, shake: f32, busy: bool) -> Vec<Picture> {
    let backs = people(busy);
    (0..100)
        .map(|i| {
            let x = i as f32;
            let opening = ((x - (at as f32 - 45.0)) / 12.0).clamp(0.0, 1.0);
            let open = if i >= at { 0.0 } else { opening * ((at - i) as f32 / closing as f32).min(1.0) };
            let away = ((x - (at as f32 + 18.0)) / 12.0).max(0.0);
            scene(board, back(&backs, i), open, [shake * (x * 0.23).sin(), shake * (x * 0.17).cos()], away)
        })
        .collect()
}
