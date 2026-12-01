//! Color math on the CPU: what grade compilation and LUT handling are made of.
use crate::harness::*;
use pn_base::*;
use pn_color::*;
use std::hint::black_box;

pub fn add(s: &mut Suite) {
    for (id, space) in [("slog3", "slog3-sgamut3cine"), ("nlog", "nlog"), ("applelog", "applelog"), ("dlogm", "dlogm"), ("pq", "pq")] {
        s.add(Weight::Cpu, format!("color.transfer.{id}"), "f64 reference decode + encode of one value", move |c| {
            ensure!(find_space(space).is_some(), "color space {space} is gone");
            let tf = pn_color::space(space).tf;
            let mut k = 0u32;
            c.cpu(|| {
                k = k.wrapping_add(7919);
                let v = (k & 1023) as f64 / 1023.0;
                tf.encode(tf.decode(black_box(v)))
            });
            Ok(())
        });
    }
    s.add(Weight::Cpu, "color.drt", "display rendering of one pixel, f64 reference", |c| {
        let d = DrtParams::new(Drt::Pounce, pn_color::space("davinci-intermediate").gamut, pn_color::space("rec709-g24"), 100.0);
        c.cpu(|| d.apply(black_box([0.18, 0.25, 0.1])));
        Ok(())
    });
    s.add(Weight::Cpu, "color.drt_params", "display rendering parameters (per layer and frame)", |c| {
        let (w, o) = (pn_color::space("davinci-intermediate"), pn_color::space("rec709-g24"));
        c.cpu(|| DrtParams::new(Drt::Pounce, w.gamut, o, 100.0));
        Ok(())
    });
    s.add(Weight::Cpu, "color.gamut_matrix", "gamut conversion matrix (per layer and frame)", |c| {
        c.cpu(|| black_box(pn_color::space("slog3-sgamut3cine").gamut).to(Gamut::Rec2020));
        Ok(())
    });
    s.add(Weight::Cpu, "color.space_lookup", "color space by id", |c| {
        c.cpu(|| pn_color::space(black_box("slog3-sgamut3cine")));
        Ok(())
    });
    s.add(Weight::Cpu, "color.curve.luma", "bake a 4-point luma curve to 1024 samples", |c| {
        let p = [[0.0, 0.0], [0.3, 0.27], [0.6, 0.64], [1.0, 1.0]];
        c.cpu(|| bake_curve(&p, 1024, false, None));
        Ok(())
    });
    s.add(Weight::Cpu, "color.curve.hue", "bake a 6-point periodic hue curve to 512 samples", |c| {
        let p = [[0.05, 0.6], [0.2, 0.5], [0.4, 0.45], [0.55, 0.5], [0.7, 0.55], [0.9, 0.5]];
        c.cpu(|| bake_curve(&p, 512, true, Some(0.5)));
        Ok(())
    });
    for n in [33usize, 65] {
        s.add(Weight::Cpu, format!("color.lut.parse{n}"), format!("parse a {n}³ .cube file"), move |c| {
            let text = Lut::from_fn(n, "bench", |v| v.map(|x| x.powf(0.8))).to_cube();
            c.param("bytes", text.len());
            c.cpu(|| parse_cube(&text).map(|l| l.n));
            Ok(())
        });
    }
    s.add(Weight::Cpu, "color.lut.sample", "tetrahedral sample of one value, f32 reference", |c| {
        let l = Lut::from_fn(33, "bench", |v| v.map(|x| x.powf(0.8)));
        c.cpu(|| l.sample(black_box([0.3, 0.5, 0.7])));
        Ok(())
    });
    s.add(Weight::Cpu, "color.look.builtin", "generate a built-in look LUT", |c| {
        c.cpu(|| looks::builtin(black_box("teal_orange")));
        Ok(())
    });
}
