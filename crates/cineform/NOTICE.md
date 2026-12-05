# The CineForm decoder

This folder (`crates/cineform`) is a decoder of CineForm written in Rust after the decoder of GoPro's CineForm SDK
(https://github.com/gopro/cineform-sdk, commit 11574d0295771edccadd17af14af74a539f924c7). The SDK is offered under the Apache License 2.0 or the MIT
licence; Pounce takes it under the MIT licence. The codebooks in `src/tables.rs` are those of the SDK's `Common/table9.inc`, `table17.inc` and
`table18.inc`, unchanged; the rest follows `Codec/decoder.c`, `Codec/spatial.c`, `Codec/InvertHorizontalStrip16s.c` and `Codec/codebooks.c` of it.

Copyright 2017 GoPro, Inc.

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"),
to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense,
and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
