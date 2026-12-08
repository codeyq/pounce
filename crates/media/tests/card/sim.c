/* A capture card that is none, with a deck that is none: what Pounce's side of pounce_card.h is tried with. Every picture says the number of its frame in its first 24 blocks of 8 columns
   (white: a bit that is set), over a grey ramp. Inputs: 0 SDI with a deck (4:2:0), 1 HDMI (4:2:2), 2 one that crashes after ten pictures, 3 one whose deck never answers, 4 one whose signal ends. */
#include <signal.h>
#include <unistd.h>
#include "../../include/pounce_card.h"
#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define W 320
#define H 180
typedef struct {
    uint32_t input;
    pounce_card_format f;
    pounce_card_sink sink;
    pthread_t thread;
    atomic_int stop;
    pthread_mutex_t lock;
    uint32_t does;
    int64_t at, cue;
} opened_t;
static const char *why = "";

static uint32_t inputs(void) { return 5; }
static int32_t input(uint32_t n, pounce_card_input *o) {
    static const char *names[] = {"Sim SDI", "Sim HDMI", "Sim Crash", "Sim Hang", "Sim Ends"};
    if (n >= 5) return 1;
    strlcpy(o->name, names[n], sizeof o->name);
    o->has_deck = n == 0 || n == 3;
    o->formats = 2;
    o->format[0] = (pounce_card_format){W, H, 25, 1};
    o->format[1] = (pounce_card_format){W, H, 30000, 1001};
    return 0;
}
static void *run(void *p) {
    opened_t *o = p;
    static const int rows = H;
    uint8_t *y = malloc(W * rows), *c = malloc(W * rows), *v = malloc(W * rows * 2);
    uint64_t dur = 1000000000ull * o->f.rate_den / o->f.rate_num, next = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    for (int n = 0; !atomic_load(&o->stop); n++) {
        pthread_mutex_lock(&o->lock);
        int64_t at = o->at;
        switch (o->does) {
            case POUNCE_DECK_PLAY: case POUNCE_DECK_RECORD: o->at++; break;
            case POUNCE_DECK_REWIND: o->at -= 25; break;
            case POUNCE_DECK_FORWARD: o->at += 25; break;
            case POUNCE_DECK_CUE: {
                int64_t d = o->cue - o->at;
                o->at += d > 40 ? 40 : d < -40 ? -40 : d;
                if (o->at == o->cue) o->does = POUNCE_DECK_STOP;
            }
        }
        if (o->at < 0) o->at = 0;
        pthread_mutex_unlock(&o->lock);
        int64_t shown = o->input == 0 || o->input == 3 ? at : n;
        for (int r = 0; r < H; r++)
            for (int x = 0; x < W; x++) y[r * W + x] = x < 192 ? ((shown >> (x / 8)) & 1 ? 235 : 16) : (uint8_t)(16 + (x - 192) * 219 / 127);
        for (int r = 0; r < H / 2; r++)
            for (int x = 0; x < W; x += 2) { c[r * W + x] = 100; c[r * W + x + 1] = 160; }
        pounce_card_picture pic = {.host_ns = next, .timecode = o->input == 0 || o->input == 3 ? shown : -1, .width = W, .height = H, .layout = POUNCE_CARD_420V, .plane = {y, c}, .row = {W, W}};
        if (o->input == 1) {
            for (int r = 0; r < H; r++)
                for (int x = 0; x < W; x += 2) {
                    uint8_t *q = v + (r * W + x) * 2;
                    q[0] = 100; q[1] = y[r * W + x]; q[2] = 160; q[3] = y[r * W + x + 1];
                }
            pic.layout = POUNCE_CARD_2VUY; pic.plane[0] = v; pic.plane[1] = 0; pic.row[0] = W * 2;
        }
        o->sink.picture(o->sink.to, &pic);
        if (o->input == 2 && n == 10) { signal(SIGUSR1, SIG_DFL); kill(getpid(), SIGUSR1); } /* (it ends as by a crash, and leaves no report of the system) */
        if (o->input == 4 && n == 10) { o->sink.ended(o->sink.to, "no signal"); break; }
        next += dur;
        uint64_t now = clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
        if (next > now) usleep((useconds_t)((next - now) / 1000)); else if (now - next > 5 * dur) next = now;
    }
    free(y); free(c); free(v);
    return 0;
}
static void *open_(uint32_t n, const pounce_card_format *f, const pounce_card_sink *s) {
    if (n >= 5 || f->width != W || f->height != H) { why = "no such input"; return 0; }
    opened_t *o = calloc(1, sizeof *o);
    o->input = n; o->f = *f; o->sink = *s; o->does = POUNCE_DECK_STOP; o->at = 90000;
    pthread_mutex_init(&o->lock, 0);
    pthread_create(&o->thread, 0, run, o);
    return o;
}
static void close_(void *p) {
    opened_t *o = p;
    atomic_store(&o->stop, 1);
    pthread_join(o->thread, 0);
    free(o);
}
static int32_t deck(void *p, uint32_t command, int64_t value, pounce_deck_state *now) {
    opened_t *o = p;
    if (o->input == 3) for (;;) pause();
    pthread_mutex_lock(&o->lock);
    int32_t r = 0;
    switch (command) {
        case POUNCE_DECK_ASK: break;
        case POUNCE_DECK_CUE: if (value > 180000) { why = "the tape is an hour and a half long"; r = 1; break; } o->cue = value; o->does = POUNCE_DECK_CUE; break;
        case POUNCE_DECK_STOP: case POUNCE_DECK_PLAY: case POUNCE_DECK_REWIND: case POUNCE_DECK_FORWARD: case POUNCE_DECK_RECORD: o->does = command; break;
        default: why = "it does not do that"; r = 1;
    }
    now->does = o->does; now->timecode = o->at;
    pthread_mutex_unlock(&o->lock);
    return r;
}
static const char *error(void) { return why; }
static const pounce_card card = {POUNCE_CARD_INTERFACE, sizeof(pounce_card), "Simulator", inputs, input, open_, close_, deck, error};
const pounce_card *pounce_card_plugin(uint32_t interface) {
#ifdef OLD
    static pounce_card old; old = card; old.interface = 7; return &old;
#else
    return interface == POUNCE_CARD_INTERFACE ? &card : 0;
#endif
}
