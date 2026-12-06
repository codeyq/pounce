//! Pictures of DNx with alpha, as the renderer takes those of ProRes 4444: 4:4:4 of 16 bits and a plane of alpha ('s4as').
use crate::*;

/// Alpha as a picture of RGB keeps it: 16 bits beside codes, a half float beside light.
pub fn kept(a: u16, codes: bool) -> u16 {
    if codes { a } else { half::f16::from_f32(a as f32 / 65535.0).to_bits() }
}
/// A picture of Y'CbCr and its alpha. Colours of 4:2:2 lie over every second sample of luma (Rec. ITU-R BT.709): between them they are the mean.
pub fn picture(
    d: &[u8],
    x: &pn_dnx::Info,
    full_range: bool,
    threads: usize,
    wrong: impl Fn(pn_dnx::Error) -> AnyError,
) -> Result<(NewPixelBuffer, pn_dnx::Report)> {
    let (w, h, n) = (x.width as usize, x.height as usize, if x.bits == 8 { 1 } else { 2 });
    let quarter = x.chroma == pn_dnx::Chroma::C420;
    let half = quarter || x.chroma == pn_dnx::Chroma::C422;
    let cw = if half { w.div_ceil(2) } else { w };
    let (mut y, mut c) = (vec![0u8; w * h * n], vec![0u8; cw * 2 * h * n]);
    let mut pb = PixelBuffer::new(x.width, x.height, pn_gpu::fourcc(b"s4as"))?;
    let report = pb.map_write_all(|planes| {
        let [luma, chroma, alpha] = planes else { bail!("the buffer has other planes") };
        let mut out = pn_dnx::Planes { luma: &mut y, luma_stride: w * n, chroma: &mut c, chroma_stride: cw * 2 * n };
        let report =
            pn_dnx::decode_with_alpha(d, &mut out, &mut pn_dnx::Alpha { data: &mut *alpha.0, stride: alpha.1 }, threads).map_err(&wrong)?;
        // (of 8 bits as of 16: the largest code of the full range is the largest one)
        let wide = |s: &[u8], k: usize| match (n, full_range) {
            (1, true) => s[k] as u16 * 257,
            (1, false) => (s[k] as u16) << 8,
            _ => u16::from_le_bytes([s[k * 2], s[k * 2 + 1]]),
        };
        for (l, (to, from)) in luma.0.chunks_mut(luma.1).zip(y.chunks(w * n)).enumerate() {
            to[..w * 2].as_chunks_mut::<2>().0.iter_mut().enumerate().for_each(|(k, o)| *o = wide(from, k).to_le_bytes());
            let colours = &c[if quarter { l / 2 } else { l } * cw * 2 * n..][..cw * 2 * n];
            for (k, o) in chroma.0[l * chroma.1..][..w * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
                for part in 0..2 {
                    let at = |i: usize| wide(colours, i.min(cw - 1) * 2 + part);
                    let v = match (half, k % 2) {
                        (false, _) => at(k),
                        (true, 0) => at(k / 2),
                        _ => ((at(k / 2) as u32 + at(k / 2 + 1) as u32 + 1) / 2) as u16,
                    };
                    o[part * 2..part * 2 + 2].copy_from_slice(&v.to_le_bytes());
                }
            }
        }
        Ok(report)
    })??;
    Ok((pb, report))
}
