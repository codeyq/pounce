//! Channel formats of tracks: how the channels of a file become the two of the mix. The matrices are ITU-R BS.775: centre and surrounds
//! 3 dB down, LFE left out, so no channel is lost and nothing gets louder than on its own loudspeaker.
use crate::source::{ChannelMap, channel_map};
use pn_model::ChannelFormat;

/// Channels in the order of a track's format; "" = the file's own.
fn layout(f: ChannelFormat) -> &'static str {
    match f {
        ChannelFormat::Surround51 => "l r c lfe ls rs",
        ChannelFormat::Surround71 => "l r c lfe lss rss lrs rrs",
        _ => "",
    }
}
/// The map of a clip with `channels` channels. `mode` is the clip's own choice of channels, which wins over the track.
pub(crate) fn map(channels: usize, mode: u8, file: &str, f: ChannelFormat) -> ChannelMap {
    if mode != 0 {
        return channel_map(channels, mode, file);
    }
    match f {
        ChannelFormat::Stereo | ChannelFormat::Ambisonic => channel_map(channels, 0, file),
        ChannelFormat::Mono => channel_map(channels, 3, file),
        ChannelFormat::Adaptive if channels > 2 => ChannelMap::Matrix((0..channels).map(|c| if c % 2 == 0 { [1.0, 0.0] } else { [0.0, 1.0] }).collect()),
        ChannelFormat::Adaptive => channel_map(channels, 0, ""),
        f => {
            let l = layout(f);
            let names: Vec<&str> = l.split(' ').collect();
            if channels < 3 {
                return channel_map(channels, 0, file);
            }
            // a file with fewer channels has the first ones, one with more keeps its rest out of the mix
            let full = channel_map(names.len(), 0, l);
            match full {
                ChannelMap::Matrix(m) => ChannelMap::Matrix((0..channels).map(|c| m.get(c).copied().unwrap_or([0.0; 2])).collect()),
                m => m,
            }
        }
    }
}
/// `map` of a source whose channels were put into another order (`Clip::channel_order`): what its places do, done to the channels that stand there.
pub(crate) fn ordered(channels: usize, mode: u8, file: &str, f: ChannelFormat, order: &[u8]) -> ChannelMap {
    put(map(channels, mode, file, f), channels, order)
}
/// How much of every channel of its recording a clip has on the left and on the right; `None`: it is two sides already.
pub fn of_clip(p: &pn_model::Project, c: &pn_model::Clip, f: ChannelFormat) -> Option<Vec<[f32; 2]>> {
    let m = p.media_item(c.media).filter(|_| c.kind == pn_model::ClipKind::Media)?;
    let n = crate::recorded::count(m, c.stream);
    let mode = if c.channel_mode == 0 { m.channel_mode } else { c.channel_mode };
    let order = if c.channel_order.is_empty() { &m.channel_order } else { &c.channel_order };
    let layout = m.sound_layout(c.stream);
    Some(gains(&ordered(n, mode, &layout, f, order), n))
}
/// Whether a file with that many channels has something on a pair (from 0) of a track that keeps its channels. What a clip chose for itself, and what is
/// stereo or mono, is L and R.
pub(crate) fn on_pair(channels: usize, mode: u8, f: ChannelFormat, pair: usize) -> bool {
    pair == 0 || mode == 0 && channels > 2 && 2 * pair < channels.min(f.channels())
}
/// The same of a source that may be a sound field, which is decoded for every pair of its track.
pub(crate) fn on_pair_of(channels: usize, mode: u8, layout: &str, f: ChannelFormat, pair: usize) -> bool {
    on_pair(channels, mode, f, pair) || mode == 0 && crate::sound_field::of(layout, channels).is_some() && 2 * pair < f.channels()
}
/// The same for one pair (from 0) of a track that keeps its channels: nothing is folded into it.
pub(crate) fn of_pair(channels: usize, mode: u8, file: &str, f: ChannelFormat, order: &[u8], pair: usize) -> ChannelMap {
    if mode != 0 || channels < 3 {
        return if pair == 0 { ordered(channels, mode, file, f, order) } else { ChannelMap::Matrix(vec![[0.0; 2]; channels]) };
    }
    let at = |p: usize| match (p / 2 == pair && p < f.channels(), p % 2) {
        (false, _) => [0.0; 2],
        (_, 0) => [1.0, 0.0],
        _ => [0.0, 1.0],
    };
    put(ChannelMap::Matrix((0..channels).map(at).collect()), channels, order)
}
fn put(places: ChannelMap, channels: usize, order: &[u8]) -> ChannelMap {
    let at = |place: usize| match order.get(place) {
        Some(0) => None,
        Some(n) => Some(*n as usize - 1),
        None => Some(place),
    };
    if (0..channels).all(|p| at(p) == Some(p)) {
        return places;
    }
    let mut m = vec![[0.0f32; 2]; channels];
    for (p, g) in gains(&places, channels).into_iter().enumerate() {
        if let Some(c) = at(p).filter(|c| *c < channels) {
            m[c][0] += g[0];
            m[c][1] += g[1];
        }
    }
    ChannelMap::Matrix(m)
}
/// (left, right) of every channel.
fn gains(m: &ChannelMap, channels: usize) -> Vec<[f32; 2]> {
    (0..channels)
        .map(|c| {
            let mut x = vec![0.0f32; channels];
            x[c] = 1.0;
            let (mut l, mut r) = ([0.0f32], [0.0f32]);
            m.apply(&x, channels, &mut l, &mut r);
            [l[0], r[0]]
        })
        .collect()
}
/// The matrix of a format for a file with that many channels: (left, right) of every channel.
pub fn matrix(channels: usize, f: ChannelFormat) -> Vec<[f32; 2]> {
    gains(&map(channels, 0, "", f), channels)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pairs_are_not_folded() {
        use ChannelFormat::*;
        let of = |n: usize, f, order: &[u8], k| gains(&of_pair(n, 0, "", f, order, k), n);
        assert_eq!(of(6, Surround51, &[], 0), [[1., 0.], [0., 1.], [0., 0.], [0., 0.], [0., 0.], [0., 0.]]);
        assert_eq!(of(6, Surround51, &[], 1), [[0., 0.], [0., 0.], [1., 0.], [0., 1.], [0., 0.], [0., 0.]]);
        assert_eq!(of(8, Surround71, &[], 3)[6..], [[1., 0.], [0., 1.]]);
        assert_eq!(of(8, Surround51, &[], 3), [[0.0; 2]; 8], "5.1 has no fourth pair");
        // the third channel is made by the first one of the file
        assert_eq!(of(6, Surround51, &[2, 3, 1], 1)[0], [1., 0.]);
        // stereo is L and R, and so is what the clip chose
        assert_eq!((of(2, Surround51, &[], 0), of(2, Surround51, &[], 1)), (vec![[1., 0.], [0., 1.]], vec![[0.0; 2]; 2]));
        assert_eq!(gains(&of_pair(6, 2, "", Surround51, &[], 0), 6), gains(&ordered(6, 2, "", Surround51, &[]), 6));
        assert!(on_pair(6, 0, Surround51, 2) && !on_pair(6, 0, Surround51, 3) && !on_pair(8, 0, Surround51, 3) && on_pair(8, 0, Surround71, 3));
        assert!(!on_pair(2, 0, Surround51, 1) && !on_pair(6, 1, Surround51, 1) && on_pair(1, 3, Surround51, 0));
    }
    #[test]
    fn downmix_coefficients_are_exact() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        use ChannelFormat::*;
        assert_eq!(matrix(6, Surround51), [[1., 0.], [0., 1.], [h, h], [0., 0.], [h, 0.], [0., h]]);
        assert_eq!(matrix(8, Surround71), [[1., 0.], [0., 1.], [h, h], [0., 0.], [h, 0.], [0., h], [h, 0.], [0., h]]);
        assert_eq!(matrix(6, Stereo), matrix(6, Surround51));
        assert_eq!(matrix(2, Mono), [[0.5, 0.5]; 2]);
        assert_eq!(matrix(1, Mono), [[1.0, 1.0]]);
        assert_eq!(matrix(6, Mono)[2], [h, h]);
        assert_eq!(matrix(4, Adaptive), [[1., 0.], [0., 1.], [1., 0.], [0., 1.]]);
        // stereo and mono files are themselves on every track
        for f in pn_model::CHANNEL_FORMATS.into_iter().filter(|f| *f != Mono) {
            assert_eq!(matrix(2, f), [[1., 0.], [0., 1.]], "{f:?}");
            assert_eq!(matrix(1, f), [[1., 1.]], "{f:?}");
        }
        // eight channels on a 5.1 track: the last two have no place; four: the first four
        assert_eq!(matrix(8, Surround51)[6..], [[0., 0.], [0., 0.]]);
        assert_eq!(matrix(4, Surround51), matrix(6, Surround51)[..4]);
        // a file that says otherwise is overruled by the track, the clip's own choice overrules both
        assert!(matches!(map(6, 0, "l c r ls rs lfe", Surround51), ChannelMap::Matrix(m) if m[1] == [0., 1.]));
        assert!(matches!(map(6, 2, "", Surround51), ChannelMap::Both(1)));
    }
}
