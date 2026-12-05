Reference vectors of CineForm, and what GoPro's SDK decodes of them.

- `sdk422.mov` (192×108, coded 192×112, two pictures), `sdk444.mov` and `sdk4444.mov` (128×72): made by the SDK's encoder
  (https://github.com/gopro/cineform-sdk, commit 11574d0, `CFHD_EncodeSample`, quality FILMSCAN1, one picture a group) from synthetic pictures, written
  to AVI and rewrapped as MOV by `ffmpeg -c copy`.
- `sdk422g2.mov` (160×96): made by the SDK's encoder with `CFHD_ENCODING_FLAGS_YUV_2FRAME_GOP` from five pictures: two groups of two (a sample
  with both, and a sample that stands for the second), the header of the sequence that the encoder writes first left out.
  `sdk422g2.2.*.ref` and `sdk422g2.3.*.ref` are the two pictures of the second group (YU64 output).
- `sdk422i.mov` (160×96, two pictures): made by the SDK's encoder with `CFHD_ENCODING_FLAGS_YUV_INTERLACED` (the last level holds the fields; its
  references are of YU64 output).
- `sdk422p.mov` (160×96, one picture): the same, of a picture whose fields are far apart in stripes, so that three bands have tables of peaks.
  `sdk422p.full.ref` is of YU64 output; there is no reference at half size.
- `ff422.mov` (192×108) and `ff4444.mov` (128×72): made by ffmpeg 8.0's `cfhd` encoder from `testsrc2`.
- `*.full.ref` and `*.half.ref`: the first picture as the SDK's decoder (`CFHD_DecodeSample` at `CFHD_DECODED_RESOLUTION_FULL` and `_HALF`, output
  v210, RG48 or b64a, each sample decoded twice and the second result kept) gives it, as planes of 16-bit little-endian samples: Y, Cb, Cr at 10 bits,
  or R, G, B, A at 12 bits (the SDK's 16-bit outputs shifted down by four).

The SDK leaves the alpha of the bottom row companded in its b64a output (its other rows are expanded); the tests leave that row out. Its decoder
of a band with a table of peaks writes zeros past the end of the band, into the first values of the next one when that was decoded first; the
test of `sdk422p` leaves out the corner that those values make.
