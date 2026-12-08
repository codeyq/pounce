// A video output that is none: the simulated driver of the tests (hw-video-io), written as a plug-in for a card would be. It takes frames at the pace of a device
// and writes each down in the folder POUNCE_SIM_CARD (frames.bin: a head, the pixels, the sound).
#include "pounce_video_out.h"
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static const PounceVideoMode MODES[] = {
    {192, 108, 25, 1, POUNCE_PROGRESSIVE}, {192, 108, 50, 1, POUNCE_PROGRESSIVE}, {192, 108, 25, 1, POUNCE_UPPER_FIRST},
    {192, 108, 25, 1, POUNCE_LOWER_FIRST}, {192, 108, 30000, 1001, POUNCE_PROGRESSIVE}, {1920, 1080, 25, 1, POUNCE_PROGRESSIVE},
    {1920, 1080, 25, 1, POUNCE_UPPER_FIRST}, {720, 576, 25, 1, POUNCE_UPPER_FIRST}, {192, 108, 25, 1, POUNCE_SEGMENTED},
    {3, 1, 0, 0, 9} /* what no device has: it is left out */};
#define N (sizeof MODES / sizeof MODES[0])
static const PounceVideoDevice DEVICES[] = {
    {"sdi", "Simulated SDI", MODES, N, 16, POUNCE_HDR_PQ | POUNCE_HDR_HLG},
    {"plain", "Simulated HDMI", MODES, N, 0, 0},
    {"busy", "Busy", MODES, N, 2, 0},
    {"crash", "Crashes", MODES, N, 2, 0},
    {"hang", "Hangs", MODES, N, 2, 0},
    {"fail", "Fails", MODES, N, 2, 0},
};
typedef struct {
    PounceVideoMode mode;
    char id[16];
    FILE *to;
    double began;
    uint64_t taken;
} Card;
typedef struct {
    uint64_t number;
    uint32_t row_bytes, width, height, sound_frames, sound_channels, primaries, transfer, matrix, full_range;
    float light[12];
    int32_t timecode[4];
    uint32_t drop_frame, size;
} Head;
static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec * 1e-9;
}
static uint32_t devices(const PounceVideoDevice **d) {
    *d = DEVICES;
    return sizeof DEVICES / sizeof DEVICES[0];
}
static void say(char *why, size_t room, const char *s) { snprintf(why, room, "%s", s); }
static void *open_it(const char *id, const PounceVideoMode *m, uint32_t channels, char *why, size_t room) {
    if (!strcmp(id, "busy")) {
        say(why, room, "another program uses it");
        return NULL;
    }
    Card *c = calloc(1, sizeof *c);
    c->mode = *m;
    snprintf(c->id, sizeof c->id, "%s", id);
    const char *dir = getenv("POUNCE_SIM_CARD");
    if (dir) {
        char p[1024];
        snprintf(p, sizeof p, "%s/frames.bin", dir);
        c->to = fopen(p, "wb");
        snprintf(p, sizeof p, "%s/open", dir);
        FILE *f = fopen(p, "w");
        fprintf(f, "%s %ux%u %u/%u %u %u", id, m->width, m->height, m->rate_num, m->rate_den, m->fields, channels);
        fclose(f);
    }
    return c;
}
static int32_t write_it(void *p, const PounceVideoFrame *f, char *why, size_t room) {
    Card *c = p;
    if (c->taken == 5 && !strcmp(c->id, "crash")) raise(SIGUSR1); // (a signal that leaves no report of a crash)
    if (c->taken == 5 && !strcmp(c->id, "hang")) for (;;) sleep(1);
    if (c->taken == 5 && !strcmp(c->id, "fail")) {
        say(why, room, "the cable was pulled out");
        return -1;
    }
    // it has room for two frames besides the one that it shows
    const double frame = (double)c->mode.rate_den / c->mode.rate_num;
    if (c->taken == 0) c->began = now();
    const double due = c->began + ((double)c->taken - 2) * frame, wait = due - now();
    if (wait > 0) usleep((useconds_t)(wait * 1e6));
    const int late = c->taken > 4 && wait < -3 * frame;
    if (late) c->began += -wait;
    c->taken++;
    if (c->to) {
        Head h = {f->number, f->row_bytes, c->mode.width, c->mode.height, f->sound_frames, f->sound_channels, f->primaries, f->transfer, f->matrix, f->full_range, {0}, {0}, f->drop_frame, f->size};
        memcpy(h.light, f->mastering, sizeof f->mastering);
        h.light[8] = f->max_luminance, h.light[9] = f->min_luminance, h.light[10] = f->max_cll, h.light[11] = f->max_fall;
        memcpy(h.timecode, f->timecode, sizeof h.timecode);
        fwrite(&h, sizeof h, 1, c->to);
        fwrite(f->pixels, f->row_bytes, c->mode.height, c->to);
        if (f->sound_frames) fwrite(f->sound, 4 * f->sound_channels, f->sound_frames, c->to);
        fflush(c->to);
    }
    return late;
}
static void close_it(void *p) {
    Card *c = p;
    if (c->to) fclose(c->to);
    const char *dir = getenv("POUNCE_SIM_CARD");
    if (dir) {
        char path[1024];
        snprintf(path, sizeof path, "%s/closed", dir);
        FILE *f = fopen(path, "w");
        fclose(f);
    }
    free(c);
}
static const PounceVideoOut OUT = {POUNCE_VIDEO_OUT_VERSION, devices, open_it, write_it, close_it};
const PounceVideoOut *pounce_video_out(uint32_t version) { return version == POUNCE_VIDEO_OUT_VERSION ? &OUT : NULL; }
