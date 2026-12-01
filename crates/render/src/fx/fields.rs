//! Interlaced frames: one of the two woven fields as a full picture (motion adaptive).
use super::*;
use pn_media::VideoFrame;

pub(super) static M: Module = Module::new("fx.fields", &[include_str!("fields.metal")]);

/// The field of `f` that `w` asks for as a frame of its own. `near`: the frames before and after; without both only the field itself is used.
pub(crate) fn progressive(
    cmd: &mut Cmd,
    env: &Env,
    l: &Layer,
    f: &FrameRef,
    w: &Woven,
    near: Option<(FrameRef, FrameRef)>,
) -> Result<FrameRef> {
    let mut c = Ctx::new(cmd, env, l.local_t, l.src_space);
    let pair = w.how == crate::plan::Weave::Pair;
    let near = near.filter(|(a, b)| {
        a.layout == f.layout && b.layout == f.layout && a.planes.len() == f.planes.len() && b.planes.len() == f.planes.len()
    });
    // row 0 belongs to the top field
    let kept = (w.top_first == w.later) as u8 as f32;
    let mut planes = vec![];
    for (i, t) in f.planes.iter().enumerate() {
        let (p, n) = near.as_ref().map_or((t, t), |(p, n)| (&p.planes[i], &n.planes[i]));
        // 0 this field alone, 1 with what lies around, 2 both fields at once, 3 the second field of another frame
        let modes = [if w.how == crate::plan::Weave::Blend { 2 } else if pair { near.is_some() as i32 * 3 } else { near.is_some() as i32 }];
        planes.push(c.pass(&M, "fd_weave").modes(&modes).ins(&[t, p, n]).u(&[[kept, w.later as u8 as f32, 0.0, 0.0]]).like(t)?)
    }
    cmd.keep(f.clone());
    let VideoFrame { pb, index, pts, dur, crop, layout, color, concealed, .. } = &**f;
    Ok(Arc::new(VideoFrame {
        pb: pb.clone(),
        index: *index,
        pts: *pts,
        dur: *dur,
        crop: *crop,
        layout: *layout,
        color: *color,
        planes,
        concealed: *concealed,
    }))
}
