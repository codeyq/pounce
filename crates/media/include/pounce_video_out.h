/* Pounce: a plug-in for a video output (an SDI or HDMI card, or any other device that shows pictures). Version 1.
 *
 * A plug-in is one dynamic library (Name.dylib) that exports pounce_video_out. It lies in
 *     ~/Library/Application Support/Pounce/Video Outputs
 * and is used after the person at the Mac has allowed it (Settings > Connections > Video outputs). A library that changes is asked for again.
 *
 * It is loaded by a process of its own: one that crashes or hangs takes nothing with it. Everything is called on one thread of that process, one call after the
 * other. Nothing of a device is opened before `open`.
 *
 * This file belongs to Pounce and may be used in plug-ins without any condition. What a plug-in needs of the maker of a card comes from that maker.
 */
#ifndef POUNCE_VIDEO_OUT_H
#define POUNCE_VIDEO_OUT_H
#include <stddef.h>
#include <stdint.h>

#define POUNCE_VIDEO_OUT_VERSION 1u

/* PounceVideoMode.fields */
#define POUNCE_PROGRESSIVE 0u
#define POUNCE_UPPER_FIRST 1u
#define POUNCE_LOWER_FIRST 2u
#define POUNCE_SEGMENTED 3u /* a progressive picture, carried as two fields (PsF) */

/* PounceVideoDevice.hdr: what it can tell the display of */
#define POUNCE_HDR_PQ 1u
#define POUNCE_HDR_HLG 2u

typedef struct {
    uint32_t width, height;      /* 1920, 1080 */
    uint32_t rate_num, rate_den; /* whole frames a second: 25/1, 30000/1001; of two fields: frames, not fields */
    uint32_t fields;
} PounceVideoMode;

typedef struct {
    const char *id;   /* UTF-8; the same one every time that the same device is there */
    const char *name; /* UTF-8; as people know it */
    const PounceVideoMode *modes;
    uint32_t mode_count;
    uint32_t channels; /* of sound, at most; 0: none */
    uint32_t hdr;
} PounceVideoDevice;

typedef struct {
    uint32_t size;      /* of this struct: later versions may be longer */
    uint32_t row_bytes; /* from one row to the next */
    uint64_t number;    /* of this frame: 0, 1, 2, ... */
    /* Y'CbCr 4:2:2 of 10 bits, packed as "v210" (six pixels in four words of 32 bits, little endian: Cb Y Cr, Y Cb Y, Cr Y Cb, Y Cr Y, each from bit 0, 10, 20 on);
     * rows from above to below, both fields of a frame woven */
    const uint8_t *pixels;
    /* 48000 samples a second, 32 bits, channels interleaved; as many as this frame is long (of 30000/1001: 1601 and 1602 in turn) */
    const int32_t *sound;
    uint32_t sound_frames;
    uint32_t sound_channels;
    /* what the codes mean, by the numbers of ITU-T H.273: primaries 1 (BT.709), 5, 6 (BT.601), 9 (BT.2020); transfer 1 (SDR), 16 (PQ), 18 (HLG); matrix 1, 6, 9 */
    uint32_t primaries, transfer, matrix;
    uint32_t full_range; /* 0: black 64, white 940; 1: black 4, white 1019 */
    /* HDR (SMPTE ST 2086, CTA-861.3): red, green, blue, white (x, y each) of the display that the picture is graded on, its luminance in cd/m2; the brightest pixel and
     * the brightest mean of a frame; all 0 where it is not known */
    float mastering[8];
    float max_luminance, min_luminance;
    float max_cll, max_fall;
    int32_t timecode[4]; /* hours, minutes, seconds, frames; -1 each: none */
    uint32_t drop_frame;
} PounceVideoFrame;

typedef struct {
    uint32_t version; /* POUNCE_VIDEO_OUT_VERSION */
    /* The devices that are there now; what it points at stays until the next call. */
    uint32_t (*devices)(const PounceVideoDevice **devices);
    /* Opens a device: what stands for it, or NULL and why (UTF-8, at most `room` bytes with the 0 at the end). */
    void *(*open)(const char *id, const PounceVideoMode *mode, uint32_t channels, char *why, size_t room);
    /* The next frame. It returns when the device has taken it (which is when there is room for it: the device sets the pace; at most two seconds); the frame is the
     * plug-in's until then. 0: taken; 1: taken, and the device had to show an earlier one for longer; below 0: it failed, and why. */
    int32_t (*write)(void *output, const PounceVideoFrame *frame, char *why, size_t room);
    void (*close)(void *output);
} PounceVideoOut;

/* The plug-in, or NULL where it does not know this version. */
__attribute__((visibility("default"))) const PounceVideoOut *pounce_video_out(uint32_t version);
#endif
