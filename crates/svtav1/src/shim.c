// What Pounce needs of SVT-AV1, in types that have one form for C and Rust.
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include "EbSvtAv1Enc.h"

// An encoder is made by one thread at a time: the library counts the ports of its threads in tables that all encoders share (rate_control_ports, pic_mgr_ports,
// enc_dec_ports, tpl_ports of enc_handle.c), which the next one that is opened writes anew. Two at once, with different numbers of threads, get queues of nobody or of
// each other: they fall, or wait for ever.
static pthread_mutex_t opening = PTHREAD_MUTEX_INITIALIZER;

typedef struct {
    int32_t preset, width, height, rate_num, rate_den, bits, primaries, transfer, matrix, full;
    // frames between key frames; 0: every frame is one
    int32_t key_every;
    // 0: constant quality (`quantizer`, 1 to 63); else bits a second on average; `constant`: at no moment more
    int32_t bitrate, quantizer, constant, b_frames;
    int32_t threads;
    // 0 in all of them: not said. Primaries red, green, blue, white (x, y) in 1/65536, light in 1/256 and 1/16384 (AV1 specification, 6.7.4)
    uint16_t display[8];
    uint32_t master_max, master_min;
    uint16_t max_cll, max_fall;
} PnSettings;
typedef struct {
    EbComponentType *h;
    EbSvtAv1EncConfiguration c;
    EbBufferHeaderType *out;
    // (with low delay it waits for a unit whenever it is asked for one: it is asked for as many as pictures went in)
    int64_t sent, got;
    // it was told that there are no more pictures; its last unit came
    int32_t ended, over;
} PnEncoder;

static void let_go(PnEncoder *e) {
    if (e->out) svt_av1_enc_release_out_buffer(&e->out);
    e->out = NULL;
}
// Ends it, whatever it has in hand: the pictures that went in are encoded and taken out (it cannot be told to stop), then it goes. That may take long; another thread
// may do it, when nobody else uses it any more.
void pn_svt_close(PnEncoder *e) {
    if (!e) return;
    let_go(e);
    if (e->h) {
        if (e->sent && !e->ended) {
            EbBufferHeaderType h;
            memset(&h, 0, sizeof(h));
            h.size = sizeof(h);
            h.flags = EB_BUFFERFLAG_EOS;
            h.pic_type = EB_AV1_INVALID_PICTURE;
            // (an error stands for a picture before it: the end is taken all the same)
            svt_av1_enc_send_picture(e->h, &h);
            e->ended = 1;
        }
        // a unit that is broken is not the last one
        while (e->ended && !e->over) {
            const EbErrorType r = svt_av1_enc_get_packet(e->h, &e->out, 1);
            e->over = r == EB_NoErrorEmptyQueue || (e->out && (e->out->flags & EB_BUFFERFLAG_EOS));
            let_go(e);
        }
        svt_av1_enc_deinit(e->h);
        svt_av1_enc_deinit_handle(e->h);
    }
    free(e);
}
static PnEncoder *open_one(const PnSettings *s, int32_t *why) {
    PnEncoder *e = calloc(1, sizeof(*e));
    if (!e) return NULL;
    EbErrorType r = svt_av1_enc_init_handle(&e->h, &e->c);
    if (r != EB_ErrorNone) {
        *why = (int32_t)r;
        e->h = NULL;
        pn_svt_close(e);
        return NULL;
    }
    EbSvtAv1EncConfiguration *c = &e->c;
    c->enc_mode = (int8_t)s->preset;
    c->source_width = (uint32_t)s->width;
    c->source_height = (uint32_t)s->height;
    c->frame_rate_numerator = (uint32_t)s->rate_num;
    c->frame_rate_denominator = (uint32_t)s->rate_den;
    c->encoder_bit_depth = (uint32_t)s->bits;
    c->encoder_color_format = EB_YUV420;
    c->color_primaries = (EbColorPrimaries)s->primaries;
    c->transfer_characteristics = (EbTransferCharacteristics)s->transfer;
    c->matrix_coefficients = (EbMatrixCoefficients)s->matrix;
    c->color_range = s->full ? EB_CR_FULL_RANGE : EB_CR_STUDIO_RANGE;
    c->chroma_sample_position = EB_CSP_VERTICAL;
    c->intra_period_length = s->key_every > 0 ? s->key_every - 1 : 0;
    c->intra_refresh_type = SVT_AV1_KF_REFRESH;
    c->pred_structure = s->key_every == 0 ? ALL_INTRA : s->constant || !s->b_frames ? LOW_DELAY : RANDOM_ACCESS;
    if (s->bitrate > 0) {
        c->rate_control_mode = s->constant ? SVT_AV1_RC_MODE_CBR : SVT_AV1_RC_MODE_VBR;
        c->target_bit_rate = (uint32_t)s->bitrate;
    } else {
        c->rate_control_mode = SVT_AV1_RC_MODE_CQP_OR_CRF;
        c->qp = (uint32_t)s->quantizer;
    }
    c->level_of_parallelism = (uint32_t)s->threads;
    if (s->master_max) {
        struct EbSvtAv1ChromaPoints *p[4] = {&c->mastering_display.r, &c->mastering_display.g, &c->mastering_display.b, &c->mastering_display.white_point};
        for (int i = 0; i < 4; i++) {
            p[i]->x = __builtin_bswap16(s->display[i * 2]);
            p[i]->y = __builtin_bswap16(s->display[i * 2 + 1]);
        }
        c->mastering_display.max_luma = __builtin_bswap32(s->master_max);
        c->mastering_display.min_luma = __builtin_bswap32(s->master_min);
    }
    if (s->max_cll || s->max_fall) {
        c->content_light_level.max_cll = __builtin_bswap16(s->max_cll);
        c->content_light_level.max_fall = __builtin_bswap16(s->max_fall);
    }
    r = svt_av1_enc_set_parameter(e->h, c);
    if (r == EB_ErrorNone) r = svt_av1_enc_init(e->h);
    if (r != EB_ErrorNone) {
        *why = (int32_t)r;
        pn_svt_close(e);
        return NULL;
    }
    return e;
}
PnEncoder *pn_svt_open(const PnSettings *s, int32_t *why) {
    pthread_mutex_lock(&opening);
    PnEncoder *e = open_one(s, why);
    pthread_mutex_unlock(&opening);
    return e;
}
// The sequence header, as a whole unit.
int32_t pn_svt_header(PnEncoder *e, uint8_t *to, size_t room, size_t *n) {
    EbBufferHeaderType *h = NULL;
    EbErrorType r = svt_av1_enc_stream_header(e->h, &h);
    if (r != EB_ErrorNone || !h) return -1;
    *n = h->n_filled_len;
    const int ok = h->n_filled_len <= room;
    if (ok) memcpy(to, h->p_buffer, h->n_filled_len);
    svt_av1_enc_stream_header_release(h);
    return ok ? 0 : -1;
}
// A picture: planes of one byte a sample at 8 bits and of two beyond, strides in samples. It is copied. NULL: there are no more.
int32_t pn_svt_send(PnEncoder *e, const uint8_t *y, const uint8_t *u, const uint8_t *v, uint32_t y_stride, uint32_t c_stride, int64_t pts) {
    EbBufferHeaderType h;
    memset(&h, 0, sizeof(h));
    h.size = sizeof(h);
    EbSvtIOFormat io;
    memset(&io, 0, sizeof(io));
    if (y) {
        io.luma = (uint8_t *)y;
        io.cb = (uint8_t *)u;
        io.cr = (uint8_t *)v;
        io.y_stride = y_stride;
        io.cb_stride = io.cr_stride = c_stride;
        h.p_buffer = (uint8_t *)&io;
        const uint32_t deep = e->c.encoder_bit_depth > 8 ? 2 : 1;
        h.n_filled_len = e->c.source_width * e->c.source_height * 3 / 2 * deep;
        h.pts = pts;
        h.pic_type = EB_AV1_INVALID_PICTURE;
        e->sent++;
    } else {
        h.flags = EB_BUFFERFLAG_EOS;
        h.pic_type = EB_AV1_INVALID_PICTURE;
        e->ended = 1;
    }
    return svt_av1_enc_send_picture(e->h, &h) == EB_ErrorNone ? 0 : -1;
}
// 0: a unit, until the next call. 1: none is there. 2: there are no more. Less: it failed. `done`: no more pictures come, and it is waited for.
int32_t pn_svt_unit(PnEncoder *e, int32_t done, const uint8_t **data, size_t *n, int64_t *pts, int32_t *key) {
    let_go(e);
    if (e->over) return done ? 2 : 1;
    if (!done && e->c.pred_structure == LOW_DELAY && e->got >= e->sent) return 1;
    const EbErrorType r = svt_av1_enc_get_packet(e->h, &e->out, done ? 1 : 0);
    if (e->out && (e->out->flags & EB_BUFFERFLAG_EOS)) e->over = 1;
    if (r == EB_NoErrorEmptyQueue) return 1;
    if (r != EB_ErrorNone || !e->out) return -1;
    if (e->out->flags & EB_BUFFERFLAG_ERROR_MASK) return -2;
    if (e->out->n_filled_len == 0 && (e->out->flags & EB_BUFFERFLAG_EOS)) return 2;
    e->got++;
    *data = e->out->p_buffer;
    *n = e->out->n_filled_len;
    *pts = e->out->pts;
    *key = e->out->pic_type == EB_AV1_KEY_PICTURE;
    return 0;
}
