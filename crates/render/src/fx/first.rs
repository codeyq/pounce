//! What the first use of a transition or an effect would have to make on the thread that draws, made ahead: the launch runs each of them once, at
//! its defaults, on pictures of a few pixels. The graphics processor has next to nothing to do; what takes time is the compiler, in the background.
use super::*;

/// The pictures are tiny and everything else is as at a timeline of 1080 lines: what decides about a pipeline is decided as there.
const TINY: (u32, u32) = (64, 36);

/// Effects that do nothing at their defaults: one parameter, and what it is put to.
const TOUCHED: [(&str, &str, [f32; 4]); 4] = [
    ("lens_distortion", "amount", [30.0, 0.0, 0.0, 0.0]),
    ("corner_pin", "top_left", [0.1, 0.12, 0.0, 0.0]),
    ("camera_shake", "motion_blur", [50.0, 0.0, 0.0, 0.0]),
    ("color_space_transform", "out_space", [0.0; 4]),
];
/// Dissolves and wipes are what people put on first.
const FIRST: [&str; 3] = ["cross_dissolve", "wipe", "dip_to_color"];

/// What the size of the pictures decides: a path of any length, blocks of any size, and the pictures of a chosen LUT or space.
fn sizes() -> Result<()> {
    for mode in 0..3 {
        for edge in 0..4 {
            blurs::M.ahead("bl_path", &[mode, edge, 0], None)?;
            for over in [false, true] {
                blurs::M.ahead("bl_path", &[mode, edge, 1], Some(over))?
            }
        }
    }
    for linear in 0..2 {
        transitions::M.ahead("tr_cells", &[linear, 0], None)?
    }
    // (effects that go by the depth of a recording have none of it here)
    for kernel in ["dp_pair", "dp_line", "dp_guided", "dp_at", "dp_prep", "dp_prep_half", "dp_comp", "dp_haze"] {
        depth::M.ahead(kernel, &[], None)?
    }
    for mode in 0..2 {
        depth::M.ahead("dp_show", &[mode], None)?;
        depth::M.ahead("dp_coc", &[mode], None)?
    }
    depth::M.ahead("dp_gather", &[0, blur::Edge::Mirror as i32], None)?;
    light::M.ahead("li_rays", &[0], None)?;
    // (nor are there other moments of a clip)
    for mode in 0..4 {
        time::M.ahead("tm_add", &[mode], None)?
    }
    for mode in 0..5 {
        time::M.ahead("tm_map", &[mode], None)?
    }
    for mode in 0..2 {
        time::M.ahead("tm_displace", &[mode], None)?
    }
    for kernel in ["tm_begin", "tm_end", "tm_dim"] {
        time::M.ahead(kernel, &[], None)?
    }
    // (a long way of a shutter is seen by what is larger than these pictures)
    distort::M.ahead("ds_proj", &[2, blur::Edge::Mirror as i32], None)?;
    for over in [None, Some(false), Some(true)] {
        distort::M.ahead("ds_proj", &[3, blur::Edge::Mirror as i32], over)?
    }
    // (a key whose matte is softened has a picture of it)
    matte::M.ahead("mk_matte", &[], None)?;
    for over in [false, true] {
        matte::M.ahead("mk_comp", &[0, 0, 0], Some(over))?;
        color::M.ahead("cl_xform", &[], Some(over))?;
        color::M.ahead("cl_ocio", &[], Some(over))?;
        (0..2).try_for_each(|i| color::M.ahead("cl_lut", &[i], Some(over)))?
    }
    // what goes by what is found in a recording, or by other moments of it, has nothing of that here
    let plain: [(&'static Module, &[&str]); 6] = [
        (&repair::M, &["rp_spike", "rp_off", "rp_gone", "rp_small", "rp_level", "rp_stamps", "rp_hole", "rp_chain", "rp_both", "rp_both_masks", "rp_under", "rp_none", "rp_seam", "rp_down", "rp_up", "rp_told", "rp_heal", "rp_show", "rp_match", "rp_vote", "rp_take", "rp_gap", "rp_fill", "rp_finer", "rp_dead", "rp_patch", "rp_between", "rp_mix"]),
        (&surface::M, &["sf_clear", "sf_cell", "sf_hidden"]),
        (&sky::M, &["sk_made", "sk_weigh", "sk_half", "sk_air", "sk_lay"]),
        (&face::M, &["fc_warp", "fc_show", "fc_retouch", "fc_copy"]),
        (&relight::M, &["rl_begin", "rl_grow", "rl_relax", "rl_normal"]),
        (&enlarge::M, &["en_slopes", "en_up", "en_miss", "en_back", "en_crisp", "en_tile", "en_mix", "en_cut", "en_edges"]),
    ];
    for (m, list) in plain {
        list.iter().try_for_each(|k| m.ahead(k, &[], None))?
    }
    ["fl_hand", "fl_there", "fl_join"].iter().try_for_each(|k| flow::M.ahead(k, &[], None))?;
    spatial::M.ahead("sp_luma", &[], None)?;
    (0..2).try_for_each(|i| repair::M.ahead("rp_warp", &[i], None))?;
    (0..5).try_for_each(|i| surface::M.ahead("sf_lay", &[i], None))?;
    (0..3).try_for_each(|i| relight::M.ahead("rl_shade", &[i], None))?;
    Ok(())
}
pub(crate) fn warm() -> Result<()> {
    let q = &gpu().background;
    let s = Arc::new(Sequence::default());
    let plan = Plan::build(&Arc::new(Project::default()), &s, Time::ZERO, &RenderOpts::new(s.width, s.height));
    let none = |_: &Need| None;
    let env = Env { plan: &plan, frames: &none, q, below: None };
    let tex = || q.texture(TINY.0, TINY.1, fmt::RGBA16F);
    let (a, b, out) = (tex(), tex(), tex());
    let kinds = schemas::TRANSITIONS.iter().map(|s| s.id).filter(|id| *id != "audio_fade");
    let rest = kinds.clone().filter(|id| !FIRST.contains(id));
    for kind in FIRST.into_iter().chain(rest) {
        // a transition does not do the same in all of its course
        for progress in [0.1, 0.5, 0.9] {
            let mut cmd = q.cmd("first use");
            let mut info = RenderInfo::default();
            let tr = Transition { kind: kind.into(), dur: Time::SECOND, ..Default::default() };
            // with something under or over it, and as all that is seen
            for frame in [None, Some((out.clone(), true))] {
                let sides = Sides { a: Some(&a), b: Some(&b), matte: Some(&a), seed: 1 };
                let made = transition(&mut cmd, &env, &tr, progress, sides, frame, &mut info)?;
                if !made.ptr_eq(&out) {
                    Renderer::global().draw_flat(&mut cmd, &plan, &made, &out, &mut info)?
                }
            }
            cmd.commit().wait()?;
        }
    }
    // a map that is shown
    let mut cmd = q.cmd("first use");
    Renderer::global().as_mask(&mut cmd, &env, crate::compose::Picture { tex: a.clone(), shown: false }, &mut RenderInfo::default())?;
    cmd.commit().wait()?;
    for s in schemas::VIDEO_FX {
        let mut f = Effect::new(1, s.id);
        if let Some((_, id, v)) = TOUCHED.iter().find(|t| t.0 == s.id) {
            f.params.set(s, id, *v, None)?
        }
        // camera footage is seen in its own space, and the picture a person sees in that of the display
        for space in [plan.out, space("slog3-sgamut3cine")] {
            let layer = Layer { clip: Arc::new(Clip { id: 1, ..Clip::default() }), src_space: space, ..Layer::flat(&plan) };
            let near = (s.flags & schemas::fx_flags::TEMPORAL != 0).then(|| vec![(-1, b.clone()), (1, b.clone())]);
            let mut cmd = q.cmd("first use");
            let mut info = RenderInfo::default();
            for frame in [None, Some((out.clone(), true))] {
                // (only what works on the finished picture ends in the frame itself)
                if frame.is_none() || space == plan.out {
                    apply(&Renderer::global(), &mut cmd, &env, &layer, &f, &a, space, near.clone(), frame, &mut info)?;
                }
            }
            cmd.commit().wait()?;
        }
    }
    sizes()
}
