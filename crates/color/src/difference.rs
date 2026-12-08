//! How far two colours are apart, as it is seen: CIEDE2000 (CIE 142-2001, ISO/CIE 11664-6; Sharma, Wu and Dalal 2005). Held against numbers of an implementation that was
//! written separately (commands `difference_tests`).
/// CIEDE2000 of two colours in L*a*b*, kL = kC = kH = 1.
pub fn de2000(a: [f64; 3], b: [f64; 3]) -> f64 {
    const K: f64 = 6103515625.0; // 25^7
    let (c1, c2) = (a[1].hypot(a[2]), b[1].hypot(b[2]));
    let cm = (c1 + c2) / 2.0;
    let g = 0.5 * (1.0 - (cm.powi(7) / (cm.powi(7) + K)).sqrt());
    let (a1, a2) = (a[1] * (1.0 + g), b[1] * (1.0 + g));
    let (c1, c2) = (a1.hypot(a[2]), a2.hypot(b[2]));
    let h = |x: f64, y: f64| if x == 0.0 && y == 0.0 { 0.0 } else { y.atan2(x).to_degrees().rem_euclid(360.0) };
    let (h1, h2) = (h(a1, a[2]), h(a2, b[2]));
    let (dl, dc) = (b[0] - a[0], c2 - c1);
    let mut dh = h2 - h1;
    if c1 * c2 == 0.0 {
        dh = 0.0
    } else if dh > 180.0 {
        dh -= 360.0
    } else if dh < -180.0 {
        dh += 360.0
    }
    let dhh = 2.0 * (c1 * c2).sqrt() * (dh / 2.0).to_radians().sin();
    let (lm, cm) = ((a[0] + b[0]) / 2.0, (c1 + c2) / 2.0);
    let hm = if c1 * c2 == 0.0 {
        h1 + h2
    } else if (h1 - h2).abs() <= 180.0 {
        (h1 + h2) / 2.0
    } else if h1 + h2 < 360.0 {
        (h1 + h2 + 360.0) / 2.0
    } else {
        (h1 + h2 - 360.0) / 2.0
    };
    let t = 1.0 - 0.17 * (hm - 30.0).to_radians().cos() + 0.24 * (2.0 * hm).to_radians().cos() + 0.32 * (3.0 * hm + 6.0).to_radians().cos()
        - 0.20 * (4.0 * hm - 63.0).to_radians().cos();
    let dt = 30.0 * (-((hm - 275.0) / 25.0).powi(2)).exp();
    let rc = 2.0 * (cm.powi(7) / (cm.powi(7) + K)).sqrt();
    let sl = 1.0 + 0.015 * (lm - 50.0).powi(2) / (20.0 + (lm - 50.0).powi(2)).sqrt();
    let (sc, sh) = (1.0 + 0.045 * cm, 1.0 + 0.015 * cm * t);
    let rt = -(2.0 * dt).to_radians().sin() * rc;
    ((dl / sl).powi(2) + (dc / sc).powi(2) + (dhh / sh).powi(2) + rt * (dc / sc) * (dhh / sh)).max(0.0).sqrt()
}
