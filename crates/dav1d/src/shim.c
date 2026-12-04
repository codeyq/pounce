// What Pounce needs of dav1d, in types that have one form for C and Rust.
#include <stdlib.h>
#include <string.h>
#include "dav1d/dav1d.h"

typedef struct {
    Dav1dContext *c;
    Dav1dData in;
} PnDecoder;
typedef struct {
    const uint8_t *plane[3];
    size_t stride[2];
    int64_t tag;
    uint32_t width, height, bits, layout, matrix, full, siting;
} PnPicture;

PnDecoder *pn_dav1d_open(uint32_t threads, uint32_t limit) {
    PnDecoder *d = calloc(1, sizeof(*d));
    if (!d) return NULL;
    Dav1dSettings s;
    dav1d_default_settings(&s);
    s.n_threads = (int)threads;
    s.all_layers = 0;
    s.frame_size_limit = limit;
    s.logger.callback = NULL;
    if (dav1d_open(&d->c, &s) < 0) {
        free(d);
        return NULL;
    }
    return d;
}
// Pictures that are under way at a time.
uint32_t pn_dav1d_delay(uint32_t threads) {
    Dav1dSettings s;
    dav1d_default_settings(&s);
    s.n_threads = (int)threads;
    const int n = dav1d_get_frame_delay(&s);
    return n < 1 ? 1 : (uint32_t)n;
}
// 0: all of it went in. 1: pictures are to be taken first. 2: it makes no sense, and is let go of.
int pn_dav1d_push(PnDecoder *d) {
    if (!d->in.sz) return 0;
    const int r = dav1d_send_data(d->c, &d->in);
    if (r == DAV1D_ERR(EAGAIN)) return 1;
    if (d->in.sz) dav1d_data_unref(&d->in);
    return r < 0 ? 2 : 0;
}
// A sample (a copy of it is made), with a number that its picture will have. What was sent before is over (`pn_dav1d_push`).
int pn_dav1d_send(PnDecoder *d, const uint8_t *data, size_t n, int64_t tag) {
    if (d->in.sz || !n) return 2;
    uint8_t *to = dav1d_data_create(&d->in, n);
    if (!to) return 2;
    memcpy(to, data, n);
    d->in.m.timestamp = tag;
    return pn_dav1d_push(d);
}
// 0: a picture. 1: there is none (asked again without something sent between, those under way come). 2: one was lost.
int pn_dav1d_get(PnDecoder *d, Dav1dPicture **out) {
    Dav1dPicture *p = calloc(1, sizeof(*p));
    if (!p) return 2;
    const int r = dav1d_get_picture(d->c, p);
    if (r == 0) {
        *out = p;
        return 0;
    }
    free(p);
    return r == DAV1D_ERR(EAGAIN) ? 1 : 2;
}
void pn_dav1d_describe(const Dav1dPicture *p, PnPicture *o) {
    for (int i = 0; i < 3; i++) o->plane[i] = p->data[i];
    for (int i = 0; i < 2; i++) o->stride[i] = p->stride[i] < 0 ? 0 : (size_t)p->stride[i];
    o->tag = p->m.timestamp;
    o->width = (uint32_t)p->p.w;
    o->height = (uint32_t)p->p.h;
    o->bits = (uint32_t)p->p.bpc;
    o->layout = p->p.layout;
    o->matrix = p->seq_hdr->mtrx;
    o->full = p->seq_hdr->color_range;
    o->siting = p->seq_hdr->chr;
}
void pn_dav1d_unref(Dav1dPicture *p) {
    dav1d_picture_unref(p);
    free(p);
}
void pn_dav1d_close(PnDecoder *d) {
    if (d->in.sz) dav1d_data_unref(&d->in);
    dav1d_close(&d->c);
    free(d);
}
