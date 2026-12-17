//! Whether a picture is that of a recording as it is stored: for who takes the coded picture over instead of making it (out-smart-copy).
//!
//! The rule is a positive one: everything that a picture is made of is named here, field by field and without `..`, and has to be what does nothing. A field
//! that is new does not compile until somebody has decided here, and a parameter that is new counts as one that does something as soon as it is not what it
//! is by itself.
use crate::*;

/// A frame of a recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Recorded {
    pub clip: Id,
    pub media: Id,
    pub path: String,
    pub stream: u32,
    /// Where in it.
    pub t: Time,
}
fn unset(s: &'static ParamSchema, v: &ParamSet) -> bool {
    !v.has_links() && s.defs.iter().all(|d| v.is_default(d.id) || !v.animated(d.id) && v.text(d.id).is_empty() && v.value(s, d.id, Time::ZERO) == d.def)
}
fn no_grade(g: &Option<Arc<Grade>>, o: &RenderOpts) -> bool {
    o.bypass_grades || g.as_ref().is_none_or(|g| g.nodes.is_empty() || g.nodes.iter().all(|n| !n.enabled))
}
impl Plan {
    /// The frame of a recording that is all that is seen, with nothing done to it.
    pub fn as_recorded(&self) -> Option<Recorded> {
        let Plan { project: _ /* its colours: the stages and `ends` */, seq, t, opts, out: _, working: _, drt: _, peak: _ /* the stages */, ends, items, texts: _ /* which items there are */, needs, wishes, over, pair, window } = self;
        if pair.is_some() || window.is_some() {
            return None;
        }
        // that a picture is asked for that is a picture, as a recording has one
        let RenderOpts {
            w,
            h,
            quality: _, // how it is made, if it is made
            exact: _,
            live: _,
            marks: _, // over the finished picture
            bypass_grades: _, // the grades
            raw,
            proxy,
            optimised,
            decode,
            transparent,
            only,
            bypass_fx: _, // the clip
            bypass_comps: _,
            key,
            roi,
            cut,
            hide_subtitles: _, // which items there are
            subtitles_of: _,
            hide_watermark: _,
            output: _, // the stages
            peak_nits: _,
            unfinished, // it is no picture of its own
            beyond: _, // `ends`
            parts: _,   // who renders asks nobody
            look: _,    // it is another timeline
            eye,
            target,     // trims of clips and of the timeline are of a target
        } = opts;
        let asked = target.is_empty() && *eye == 0 && !*unfinished && !*raw && !*proxy && !*optimised && *decode == 1 && !*transparent && only.is_none() && key.is_none() && roi.is_none() && cut.is_none() && over.is_none() && wishes.is_empty();
        // what is done to all of it. (The ends of a log are those of the file that the recording is copied into: who copies asks whether it goes beyond them. Of the timeline the plan has made what is seen: tracks, titles, effects are items of it.)
        let whole = no_grade(&seq.grade, opts) && ends.as_ref().is_none_or(|e| e.only_log()) && sizing::output_of(seq, *t).is_none() && unset(schemas::output_sizing(), &seq.sizing);
        // (what lies below it is covered: it is opaque and fills the picture)
        let (Some(Item::Layer(l)), true) = (items.last(), asked && whole) else { return None };
        let Layer { clip, media, stand_in, content, seq_t: _, local_t, opacity, blend, grade, graded: _ /* the grade */, pipeline, src_space: _ /* the stages */, near, woven, echoes, stages, comps, notes, sharp, mattes, kept_node, deep } = l;
        let Content::Frame { need, blend: None } = content else { return None };
        let alone = *opacity == 1.0 && *blend == 0 && near.is_empty() && woven.is_empty() && echoes.is_empty() && stages.is_none() && comps.is_empty() && notes.is_empty() && sharp.is_none() && mattes.is_empty() && stand_in.is_none() && kept_node.is_none() && deep.is_none();
        let st = self.stages(l);
        let Stages { node: _, convert, out } = st;
        let ColorPipeline { mode: _ /* the stages */, lut: _, lut_input: _, lut_output: _, lut_mix: _, look, look_mix: _, hdr: _, late_blue: _ } = pipeline;
        let light = !convert && out == OutStage::None && !self.compresses(l) && look.is_empty() && no_grade(grade, opts);
        let m = media.as_ref()?;
        if !(alone && light && neutral_media(m) && neutral_clip(clip)) {
            return None;
        }
        let Need { clip: _, media: _, path, stream, t, step, frame: _, speed, still, end: _ /* a picture behind it is no picture of it */, decode, levels, scale, view } = needs.get(*need)?;
        let v = m.info.video.get(*stream as usize)?;
        let geo = geometry(clip, *local_t, v.width as f64, v.height as f64, seq, *w, *h);
        let read = *step == 0 && *speed == 1.0 && !*still && *decode == Decode::default() && levels.is_none() && *scale == 1 && *view == Default::default() && *path == m.path;
        (read && geo.identity && (v.width, v.height) == (*w, *h)).then(|| Recorded { clip: clip.id, media: m.id, path: path.clone(), stream: *stream, t: *t })
    }
}
fn neutral_media(m: &MediaItem) -> bool {
    let MediaItem {
        id: _,
        name: _,
        path: _, // Need
        info,
        bin: _,
        label: _,
        flags: _,
        rating: _,
        notes: _,
        keywords: _,
        mark_in: _,
        mark_out: _,
        sound_in: _,
        sound_out: _,
        color_space_override, // a person says what it is: it is proved like everything (the code values), and only what the file says is told to others
        range_override,
        exposure,
        pipeline: _, // Layer::pipeline
        channel_mode: _,
        channel_order: _,
        proxy_path: _, // Need, stand_in
        order: _,
        transcripts: _,
        fields: _,
        good: _,
        limit: _,
        decode,
        original: _,
        original_in: _,
        photo: _, // of a photo that is in no album
        measured: _, // of its sound
        seen: _,
        synced: _,
        offline,
        proxy_gone: _,
        grades: _, // those of clips are in the clips
        default_grade: _,
        mattes: _, // of grades
        grew: _, // what it became is in `info`
        growing: _, // what it holds now is in `info`
        by_ai: _, // what is said of it, never seen
        eye_beside: _, fisheye_beside: _, fov_beside: _, curve_beside: _, processor_beside: _, // always empty: `decode` has them
        hdr_beside: _, // always empty: `pipeline` has it
        hdrs_beside: _, // always empty: the grades have it
        fisheye_set_aside: _, // of an opening: said in its notes
        replaced,
    } = m;
    color_space_override.is_empty() && range_override.is_none() && *exposure == 0.0 && *decode == Decode::default() && !offline && replaced.is_none() && !info.is_still()
}
fn neutral_clip(c: &Clip) -> bool {
    let Clip {
        id: _,
        link: _,
        kind,
        media: _,
        sequence: _,
        stream: _,
        angle: _,
        connected: _,
        comp: _,
        runs: _,
        name: _,
        enabled: _, // which items there are
        off_with: _,
        label: _,
        flags: _,
        note: _,
        role: _,
        keys_go: _,
        keys_from: _,
        start: _, // Need::t
        dur: _,
        src_in: _,
        speed,
        reverse,
        freeze,
        preserve_pitch: _,
        retime: _, // at its own speed there is one frame at a time (`Content::Frame`)
        flow: _,
        remap,
        key_origin: _,
        video,
        fx,
        grade: _, // Layer::grade
        versions: _,
        group: _,
        way: _,      // of what effects go by, which it has not
        by_frame: _, // of what is turned in space and of effects, which it has not
        gen_params: _,
        generator: _,
        stabilization,
        audio: _,
        afx: _,
        channel_mode: _,
        channel_order: _,
        fade_in: _, // opacity
        fade_out: _,
        fade_in_part: _,
        fade_out_part: _,
        life: _,
        head: _, // items
        tail: _,
        markers: _,
        words: _,
        others: _,
        hdrs_beside: _, // always empty: the grades have it
        looked: _, // what somebody looked at, never seen
        shares_beside: _, // always empty: `shared` has it
        angle_grade: _,
        input,
        burn: _, // what a render writes over it: whoever writes a movie asks which of its frames have something (`Framing::bare`)
        grade_off: _,
        takes: _,
        shared: _,
        take: _,
        conform_lock: _,
        by_ai: _,
        trims: _, // of a target, and there is none
        data: _,  // of titles
    } = c;
    *kind == ClipKind::Media
        && *speed == 1.0
        && !*reverse
        && !*freeze
        && remap.is_empty()
        && unset(schemas::clip_video(), video)
        && fx.iter().all(|f| !f.enabled)
        && stabilization.is_none()
        && *input == Default::default()
}
