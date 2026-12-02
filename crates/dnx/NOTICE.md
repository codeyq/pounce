# The DNxHD and DNxHR decoder

This folder (`crates/dnx`) is licensed under the GNU Lesser General Public License, version 2.1 or (at your option) any later version. The text is in
[LICENSE](LICENSE). The license of the rest of Pounce (MIT with the Commons Clause) does not apply to it. There is no warranty.

It is a rewriting in Rust, made after these files of FFmpeg 8.0 (`libavcodec`): `dnxhddata.c`, `dnxhddata.h`, `dnxhddec.c`, `dnxhdenc.c`, `dnxhd_parser.c`,
`simple_idct.c`, `simple_idct_template.c`, `idctdsp.c`, `bit_depth_template.c`, `aarch64/idctdsp_init_aarch64.c`, `aarch64/simple_idct_neon.S`. The tables are those
of `dnxhddata.c` in another order; decoding, dequantisation and the inverse transform give the same samples.

`src/alpha.rs` is not after FFmpeg: it was written for Pounce after SMPTE ST 2019-1:2016 and its amendment 1:2023. The license of the folder is its license, too.

- Copyright (c) 2001 Michael Niedermayer
- Copyright (c) 2007 SmartJog S.A., Baptiste Coudurier
- Copyright (c) 2008 Baptiste Coudurier
- Copyright (c) 2008 Mans Rullgard
- Copyright (c) 2011 MirriAd Ltd
- Copyright (c) 2015 Christophe Gisquet
- Copyright (c) 2017 Matthieu Bouron
- Copyright (c) 2026 codeyq (the rewriting)

Changed: rewritten in Rust on 25 November 2026 and since. This is not FFmpeg and not part of it; FFmpeg is at https://ffmpeg.org.

To use Pounce with a changed decoder, change this folder and build Pounce as [DEVELOPING](../../docs/DEVELOPING.md) says. You may change Pounce for your own use for
that, and look into how it works to mend such changes.
