// What Pounce needs of libvpx, in types that have one form for C and Rust.
#include <stdlib.h>
#include <string.h>
#include "vpx/vp8cx.h"
#include "vpx/vpx_encoder.h"

// (configure writes it into vpx_config.c, with the paths of the machine)
const char *vpx_codec_build_config(void) { return ""; }

typedef struct {
    int32_t speed, width, height, rate_num, rate_den, bits, matrix, full;
    // frames between key frames; 0: every frame is one
    int32_t key_every;
    // 0: constant quality (`quantizer`, 0 to 63); else kilobits a second on average; `constant`: at no moment more
    int32_t kilobits, quantizer, constant, b_frames;
    int32_t threads;
    // pictures of this moment: each is ready before the next one comes, and a key frame comes when it is asked for
    int32_t live;
} PnSettings;
typedef struct {
    vpx_codec_ctx_t c;
    int32_t bits, width, height;
    vpx_codec_iter_t iter;
} PnEncoder;

PnEncoder *pn_vpx_open(const PnSettings *s, int32_t *why) {
    PnEncoder *e = calloc(1, sizeof(*e));
    if (!e) return NULL;
    vpx_codec_iface_t *vp9 = vpx_codec_vp9_cx();
    vpx_codec_enc_cfg_t c;
    vpx_codec_err_t r = vpx_codec_enc_config_default(vp9, &c, 0);
    c.g_w = (unsigned)s->width;
    c.g_h = (unsigned)s->height;
    c.g_timebase.num = s->rate_den;
    c.g_timebase.den = s->rate_num;
    c.g_threads = (unsigned)s->threads;
    c.g_profile = s->bits > 8 ? 2 : 0;
    c.g_bit_depth = s->bits > 8 ? VPX_BITS_10 : VPX_BITS_8;
    c.g_input_bit_depth = (unsigned)s->bits;
    c.g_lag_in_frames = s->b_frames && s->key_every ? 25 : 0;
    c.kf_mode = VPX_KF_AUTO;
    c.kf_min_dist = 0;
    c.kf_max_dist = (unsigned)(s->key_every > 0 ? s->key_every : 0);
    if (s->kilobits > 0) {
        c.rc_end_usage = s->constant ? VPX_CBR : VPX_VBR;
        c.rc_target_bitrate = (unsigned)s->kilobits;
    } else {
        c.rc_end_usage = VPX_Q;
        c.rc_target_bitrate = 0;
    }
    if (s->live) {
        c.g_lag_in_frames = 0;
        c.kf_mode = VPX_KF_DISABLED;
        c.rc_end_usage = VPX_CBR;
        c.rc_min_quantizer = 2;
        c.rc_max_quantizer = 56;
        c.rc_undershoot_pct = c.rc_overshoot_pct = 50;
        c.rc_buf_initial_sz = 300;
        c.rc_buf_optimal_sz = 400;
        c.rc_buf_sz = 600;
    }
    if (r == VPX_CODEC_OK) r = vpx_codec_enc_init(&e->c, vp9, &c, s->bits > 8 ? VPX_CODEC_USE_HIGHBITDEPTH : 0);
    if (r != VPX_CODEC_OK) {
        *why = (int32_t)r;
        free(e);
        return NULL;
    }
    e->bits = s->bits;
    e->width = s->width;
    e->height = s->height;
    int tiles = 0;
    while (tiles < 6 && (s->width >> (tiles + 1)) >= 256 && (1 << (tiles + 1)) <= s->threads) tiles++;
    vpx_codec_control(&e->c, VP8E_SET_CPUUSED, s->speed);
    vpx_codec_control(&e->c, VP9E_SET_ROW_MT, 1);
    vpx_codec_control(&e->c, VP9E_SET_TILE_COLUMNS, tiles);
    vpx_codec_control(&e->c, VP9E_SET_FRAME_PARALLEL_DECODING, 1);
    vpx_codec_control(&e->c, VP8E_SET_ENABLEAUTOALTREF, c.g_lag_in_frames > 0);
    if (s->live) {
        vpx_codec_control(&e->c, VP9E_SET_AQ_MODE, 3);
        // a key frame has up to nine times what a picture has
        vpx_codec_control(&e->c, VP8E_SET_MAX_INTRA_BITRATE_PCT, 900);
    }
    if (s->kilobits <= 0) vpx_codec_control(&e->c, VP8E_SET_CQ_LEVEL, (unsigned)s->quantizer);
    // color_space of the header: 1 = BT.601, 2 = BT.709, 5 = BT.2020, 0 = not said
    const int space = s->matrix == 1 ? VPX_CS_BT_709 : s->matrix == 9 ? VPX_CS_BT_2020 : s->matrix == 6 || s->matrix == 5 ? VPX_CS_BT_601 : VPX_CS_UNKNOWN;
    vpx_codec_control(&e->c, VP9E_SET_COLOR_SPACE, space);
    vpx_codec_control(&e->c, VP9E_SET_COLOR_RANGE, s->full ? 1 : 0);
    return e;
}
// A picture: planes of one byte a sample at 8 bits and of two beyond, strides in bytes. It is copied. NULL: there are no more.
int32_t pn_vpx_send(PnEncoder *e, const uint8_t *y, const uint8_t *u, const uint8_t *v, int32_t y_stride, int32_t c_stride, int64_t pts) {
    vpx_codec_err_t r;
    e->iter = NULL;
    if (!y) {
        r = vpx_codec_encode(&e->c, NULL, 0, 1, 0, VPX_DL_GOOD_QUALITY);
    } else {
        vpx_image_t i;
        memset(&i, 0, sizeof(i));
        vpx_img_wrap(&i, e->bits > 8 ? VPX_IMG_FMT_I42016 : VPX_IMG_FMT_I420, (unsigned)e->width, (unsigned)e->height, 1, (unsigned char *)y);
        i.bit_depth = (unsigned)e->bits;
        i.planes[0] = (unsigned char *)y;
        i.planes[1] = (unsigned char *)u;
        i.planes[2] = (unsigned char *)v;
        i.stride[0] = y_stride;
        i.stride[1] = i.stride[2] = c_stride;
        r = vpx_codec_encode(&e->c, &i, pts, 1, 0, VPX_DL_GOOD_QUALITY);
    }
    return r == VPX_CODEC_OK ? 0 : -(int32_t)r;
}
// The same of this moment: it lasts as many frames as went by since the one before it.
int32_t pn_vpx_live(PnEncoder *e, const uint8_t *y, const uint8_t *u, const uint8_t *v, int32_t y_stride, int32_t c_stride, int64_t pts, int32_t lasts, int32_t key) {
    vpx_image_t i;
    memset(&i, 0, sizeof(i));
    e->iter = NULL;
    vpx_img_wrap(&i, VPX_IMG_FMT_I420, (unsigned)e->width, (unsigned)e->height, 1, (unsigned char *)y);
    i.planes[1] = (unsigned char *)u;
    i.planes[2] = (unsigned char *)v;
    i.stride[0] = y_stride;
    i.stride[1] = i.stride[2] = c_stride;
    return -(int32_t)vpx_codec_encode(&e->c, &i, pts, (unsigned long)lasts, key ? VPX_EFLAG_FORCE_KF : 0, VPX_DL_REALTIME);
}
// 0: a unit, until the next `send`. 1: none is there.
int32_t pn_vpx_unit(PnEncoder *e, const uint8_t **data, size_t *n, int64_t *pts, int32_t *key) {
    const vpx_codec_cx_pkt_t *p;
    while ((p = vpx_codec_get_cx_data(&e->c, &e->iter)) != NULL) {
        if (p->kind != VPX_CODEC_CX_FRAME_PKT) continue;
        *data = p->data.frame.buf;
        *n = p->data.frame.sz;
        *pts = p->data.frame.pts;
        *key = (p->data.frame.flags & VPX_FRAME_IS_KEY) != 0;
        return 0;
    }
    return 1;
}
void pn_vpx_close(PnEncoder *e) {
    vpx_codec_destroy(&e->c);
    free(e);
}
