/*
 * pounce_card.h: plug-ins that bring the inputs of a capture card, and the deck or camera behind them, into Pounce. Interface 1.
 *
 * A plug-in is a dynamic library (arm64, macOS, .dylib). It lies in the folder Capture Cards (Settings, Capture cards, Show folder) and exports one function,
 * pounce_card_plugin. Pounce loads it in a process of its own, after the person has switched on Screen and camera recording and allowed exactly that file; one that
 * has changed is asked about again. A plug-in that crashes or does not answer ends with that process and nothing else.
 *
 * Every function is called on one thread. The functions of a sink may be called on any. Text is UTF-8 and ends with 0. This file may be copied into a plug-in of any licence.
 */
#ifndef POUNCE_CARD_H
#define POUNCE_CARD_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

#define POUNCE_CARD_INTERFACE 1u
#define POUNCE_CARD_FORMATS 32u

/* A size, and a rate of rate_num / rate_den pictures per second (25/1, 30000/1001). */
typedef struct pounce_card_format {
    uint32_t width, height;
    uint32_t rate_num, rate_den;
} pounce_card_format;

typedef struct pounce_card_input {
    char name[64];
    uint32_t has_deck;                                /* 1: deck() drives what is behind this input */
    uint32_t formats;                                 /* how many of format[] there are; the first is the usual one */
    pounce_card_format format[POUNCE_CARD_FORMATS];
} pounce_card_input;

/* How the pixels of a picture lie: BT.709, video levels, 8 bits. */
enum {
    POUNCE_CARD_420V = 1,                             /* plane 0: Y. plane 1: Cb Cr of two columns and two lines */
    POUNCE_CARD_2VUY = 2                              /* plane 0: Cb Y Cr Y of two columns */
};

typedef struct pounce_card_picture {
    uint64_t host_ns;                                 /* when it was there: clock_gettime_nsec_np(CLOCK_UPTIME_RAW) */
    int64_t timecode;                                 /* frames since 00:00:00:00, counted at the rate of the format; -1: none */
    uint32_t width, height;
    uint32_t layout;
    uint32_t reserved;
    const void *plane[2];                             /* read until the function returns */
    uint32_t row[2];                                  /* bytes from one line to the next */
} pounce_card_picture;

/* What an open input tells. */
typedef struct pounce_card_sink {
    void *to;                                         /* goes along with every call */
    void (*picture)(void *to, const pounce_card_picture *picture);
    void (*ended)(void *to, const char *why);         /* it has ended by itself: the cable, the card */
} pounce_card_sink;

/* What a deck or a camera is told to do, and what it does. */
enum {
    POUNCE_DECK_ASK = 0,                              /* told: nothing, only asked. does: nothing (no tape, not there) */
    POUNCE_DECK_STOP = 1,
    POUNCE_DECK_PLAY = 2,
    POUNCE_DECK_REWIND = 3,
    POUNCE_DECK_FORWARD = 4,
    POUNCE_DECK_CUE = 5,                              /* goes to the frame `value` and stops there */
    POUNCE_DECK_RECORD = 6                            /* of a camera: begins to record; STOP ends it */
};

typedef struct pounce_deck_state {
    uint32_t does;                                    /* one of the above */
    uint32_t reserved;
    int64_t timecode;                                 /* where it is; -1: not known */
} pounce_deck_state;

typedef struct pounce_card {
    uint32_t interface;                               /* POUNCE_CARD_INTERFACE */
    uint32_t size;                                    /* sizeof(pounce_card) */
    const char *name;
    uint32_t (*inputs)(void);
    int32_t (*input)(uint32_t n, pounce_card_input *out);                                           /* 0: it is there */
    void *(*open)(uint32_t n, const pounce_card_format *format, const pounce_card_sink *sink);      /* 0: it cannot be opened */
    void (*close)(void *opened);                                                                    /* no call of the sink after it returns */
    int32_t (*deck)(void *opened, uint32_t command, int64_t value, pounce_deck_state *now);         /* 0: it was told. May be 0 where no input has a deck */
    const char *(*error)(void);                                                                     /* why the last call failed; may return 0 */
} pounce_card;

/* The one function of a plug-in. `interface`: what Pounce speaks. 0: the plug-in does not. What it returns stays as long as the process. */
__attribute__((visibility("default"))) const pounce_card *pounce_card_plugin(uint32_t interface);

#ifdef __cplusplus
}
#endif
#endif
