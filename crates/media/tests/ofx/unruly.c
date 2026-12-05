// OpenFX plug-ins that do what they must not (nonsense in the picture, writing outside of it, huge requests of memory, hangs that do
// not end when asked), and honest ones that use what OpenFX has (defaults in normalised coordinates, the size of the project, its rate and its duration, other frames,
// colour spaces, pictures that are not premultiplied, choices with names). What a plug-in found is the colour of its picture. Built by judge25.rs with clang into
// a scratch folder; nothing is installed. JUDGE25_NEW builds the next version of the bundle.
#include <math.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include "ofx_min.h"

static OfxHost *gHost;
static const OfxPropertySuiteV1 *P;
static const OfxImageEffectSuiteV1 *E;
static const OfxParameterSuiteV1 *Q;
static const OfxMessageSuiteV2 *M;
static const OfxDrawSuiteV1 *D;

enum { NANS, HUGE_, BEHIND, BEFORE, EATS, RULER, STUBBORN, RANGES, NORM, OTHER, PROJECT, LENGTH, STRAIGHT, CHOICE, DRAWHANG, SLOW, SPACE, FORKS, SAYS, EXITS, COUNT };
static const char *IDS[COUNT] = {"nans", "huge", "behind", "before", "eats", "ruler", "stubborn", "ranges", "norm", "other", "project", "length", "straight", "choice", "drawhang", "slow", "space", "forks", "says", "exits"};
static char NAMES[COUNT][64];

static void setHost(OfxHost *h) { gHost = h; }
static OfxPropertySetHandle props(const void *h) {
    OfxPropertySetHandle p = 0;
    E->getPropertySet((OfxImageEffectHandle)h, &p);
    return p;
}
static OfxParamSetHandle params(const void *h) {
    OfxParamSetHandle s = 0;
    E->getParamSet((OfxImageEffectHandle)h, &s);
    return s;
}
static OfxParamHandle param(const void *h, const char *name) {
    OfxParamHandle p = 0;
    Q->paramGetHandle(params(h), name, &p, 0);
    return p;
}
static OfxStatus overlayMain(const char *a, const void *h, OfxPropertySetHandle in, OfxPropertySetHandle out) {
    if (!strcmp(a, "OfxInteractActionDraw")) for (int i = 0; i < 300; i++) usleep(50000);
    return strcmp(a, "OfxActionDescribe") && strcmp(a, "OfxActionCreateInstance") ? 14 : 0;
}
static OfxStatus quiet(const char *a, const void *h, OfxPropertySetHandle in, OfxPropertySetHandle out) { return strcmp(a, "OfxActionDescribe") && strcmp(a, "OfxActionCreateInstance") && strcmp(a, "OfxInteractActionDraw") ? 14 : 0; }
static OfxStatus describe(int w, const void *h) {
    OfxPropertySetHandle p = props(h);
    P->propSetString(p, "OfxPropLabel", 0, IDS[w]);
    P->propSetString(p, "OfxImageEffectPluginPropGrouping", 0, "Unruly");
    P->propSetString(p, "OfxImageEffectPropSupportedContexts", 0, "OfxImageEffectContextFilter");
    P->propSetString(p, "OfxImageEffectPropSupportedPixelDepths", 0, "OfxBitDepthFloat");
    if (w == SPACE) {
        P->propSetString(p, "OfxImageEffectPropColourManagementStyle", 0, "OfxImageEffectColourManagementCore");
        P->propSetString(p, "OfxImageEffectPropClipPreferencesSlaveParam", 0, "wants");
    }
    if (w == DRAWHANG) P->propSetPointer(p, "OfxImageEffectPluginPropOverlayInteractV2", 0, (void *)overlayMain);
    if (w == SLOW) P->propSetPointer(p, "OfxImageEffectPluginPropOverlayInteractV2", 0, (void *)quiet);
    if (w == OTHER) P->propSetInt(p, "OfxImageEffectPropTemporalClipAccess", 0, 1);
    return 0;
}
static OfxPropertySetHandle define(const void *h, const char *type, const char *name) {
    OfxPropertySetHandle p = 0;
    Q->paramDefine(params(h), type, name, &p);
    return p;
}
static OfxStatus describeInContext(int w, const void *h) {
    OfxPropertySetHandle c = 0, p;
    E->clipDefine((OfxImageEffectHandle)h, "Source", &c);
    P->propSetString(c, "OfxImageEffectPropSupportedComponents", 0, "OfxImageComponentRGBA");
    if (w == OTHER) P->propSetInt(c, "OfxImageEffectPropTemporalClipAccess", 0, 1);
    E->clipDefine((OfxImageEffectHandle)h, "Output", &c);
    P->propSetString(c, "OfxImageEffectPropSupportedComponents", 0, "OfxImageComponentRGBA");
    if (w == RANGES) {
        p = define(h, "OfxParamTypeDouble", "free");
        P->propSetDouble(p, "OfxParamPropDefault", 0, 0.5);
        P->propSetDouble(p, "OfxParamPropMin", 0, -INFINITY);
        P->propSetDouble(p, "OfxParamPropMax", 0, INFINITY);
        P->propSetDouble(p, "OfxParamPropDisplayMin", 0, 0);
        P->propSetDouble(p, "OfxParamPropDisplayMax", 0, 1);
        p = define(h, "OfxParamTypeDouble", "none");
        P->propSetDouble(p, "OfxParamPropDefault", 0, NAN);
    }
    if (w == NORM) {
        p = define(h, "OfxParamTypeDouble2D", "centre");
        P->propSetString(p, "OfxParamPropDoubleType", 0, "OfxParamDoubleTypeXYAbsolute");
        P->propSetString(p, "OfxParamPropDefaultCoordinateSystem", 0, "OfxParamCoordinatesNormalised");
        P->propSetDouble(p, "OfxParamPropDefault", 0, 0.5);
        P->propSetDouble(p, "OfxParamPropDefault", 1, 0.25);
        // what the plug-in keeps for itself (ofxParam.h, kOfxParamPropSecret: it is not shown in the interface of the host)
        p = define(h, "OfxParamTypeDouble", "inner");
        P->propSetString(p, "OfxPropLabel", 0, "Innermost");
        P->propSetInt(p, "OfxParamPropSecret", 0, 1);
    }
    if (w == PROJECT) {
        p = define(h, "OfxParamTypeDouble", "key");
        P->propSetDouble(p, "OfxParamPropDefault", 0, 0.0);
    }
    if (w == CHOICE) {
        p = define(h, "OfxParamTypeStrChoice", "look");
#ifdef JUDGE25_NEW
        const char *l[4] = {"New one", "Half", "Quarter", "Whole"}, *e[4] = {"new", "half", "quarter", "whole"};
        int n = 4;
#else
        const char *l[3] = {"Half", "Quarter", "Whole"}, *e[3] = {"half", "quarter", "whole"};
        int n = 3;
#endif
        P->propSetStringN(p, "OfxParamPropChoiceOption", n, l);
        P->propSetStringN(p, "OfxParamPropChoiceEnum", n, e);
        P->propSetString(p, "OfxParamPropDefault", 0, "half");
        define(h, "OfxParamTypeString", "words");
        p = define(h, "OfxParamTypeDouble", "key");
        P->propSetDouble(p, "OfxParamPropMin", 0, 0);
        P->propSetDouble(p, "OfxParamPropMax", 0, 10);
    }
    if (w == SPACE) {
        p = define(h, "OfxParamTypeString", "wants");
        P->propSetString(p, "OfxParamPropDefault", 0, "ACEScg");
        p = define(h, "OfxParamTypeString", "gives");
        P->propSetString(p, "OfxParamPropDefault", 0, "");
    }
    return 0;
}
typedef struct Img {
    OfxPropertySetHandle h;
    float *data;
    int b[4];
    int row;
} Img;
static int image(const void *inst, const char *clip, OfxTime t, Img *i) {
    OfxImageClipHandle c = 0;
    memset(i, 0, sizeof *i);
    if (E->clipGetHandle((OfxImageEffectHandle)inst, clip, &c, 0) != 0) return 0;
    if (E->clipGetImage(c, t, 0, &i->h) != 0 || !i->h) return 0;
    void *d = 0;
    P->propGetPointer(i->h, "OfxImagePropData", 0, &d);
    i->data = d;
    P->propGetIntN(i->h, "OfxImagePropBounds", 4, i->b);
    P->propGetInt(i->h, "OfxImagePropRowBytes", 0, &i->row);
    return d != 0;
}
static void fill(Img *o, float r, float g, float b, float a) {
    for (int y = 0; y < o->b[3] - o->b[1]; y++) {
        float *p = (float *)((char *)o->data + (size_t)y * o->row);
        for (int x = 0; x < o->b[2] - o->b[0]; x++, p += 4) p[0] = r, p[1] = g, p[2] = b, p[3] = a;
    }
}
// A crash of these leaves no report of the system behind: it goes on as a signal that makes none.
static void silent(int n) {
    sigset_t u;
    sigemptyset(&u);
    sigaddset(&u, SIGUSR1);
    signal(SIGUSR1, SIG_DFL);
    pthread_sigmask(SIG_UNBLOCK, &u, 0);
    raise(SIGUSR1);
}
static OfxStatus render(int w, const void *h, OfxPropertySetHandle in) {
    if (w == BEHIND || w == BEFORE || w == EATS) signal(SIGSEGV, silent), signal(SIGBUS, silent), signal(SIGABRT, silent);
    double t = 0;
    P->propGetDouble(in, "OfxPropTime", 0, &t);
    Img s, o;
    if (!image(h, "Source", t, &s) || !image(h, "Output", t, &o)) return 1;
    int rows = o.b[3] - o.b[1], cols = o.b[2] - o.b[0];
    for (int y = 0; y < rows; y++) memcpy((char *)o.data + (size_t)y * o.row, (char *)s.data + (size_t)y * s.row, cols * 16);
    if (w == NANS) o.data[(rows / 2) * (o.row / 4) + (cols / 2) * 4] = NAN, o.data[(rows / 4) * (o.row / 4) + (cols / 4) * 4 + 3] = NAN;
    if (w == HUGE_) fill(&o, INFINITY, 1e30f, -1e30f, 1);
    if (w == BEHIND || w == BEFORE) {
        // as far as 64 rows outside of its picture
        char *end = (char *)o.data + (size_t)rows * o.row, *begin = (char *)o.data;
        if (w == BEHIND) memset(end, 0x7f, (size_t)64 * o.row);
        else memset(begin - (size_t)64 * o.row, 0x7f, (size_t)64 * o.row);
    }
    if (w == EATS) {
        // the host says that there is not so much memory, and the plug-in goes on with what it has
        OfxStatus (*alloc)(void *, size_t, void **) = (OfxStatus(*)(void *, size_t, void **))E->rest[2];
        void *m = 0;
        OfxStatus st = alloc((void *)h, (size_t)1 << 62, &m);
        fill(&o, st != 0 ? 0.25f : 0.75f, 0.5f, 0.5f, 1);
    }
    if (w == STUBBORN) {
        signal(SIGTERM, SIG_IGN);
        // (and ends by itself after a while, so that no test leaves it)
        for (int i = 0; i < 400; i++) usleep(50000);
        _exit(0);
    }
    if (w == NORM) {
        double x = -1, y = -1;
        Q->paramGetValue(param(h, "centre"), &x, &y);
        fill(&o, x / 1000, y / 1000, 0, 1);
    }
    if (w == OTHER) {
        // the frame before: red when it is given the same picture, green when it is told that there is none, blue when there is another
        Img b;
        int had = image(h, "Source", t - 10, &b);
        int same = had && !memcmp(b.data, s.data, cols * 16);
        if (had) E->clipReleaseImage(b.h);
        fill(&o, same, !had, had && !same, 1);
    }
    if (w == PROJECT) {
        double v[2] = {0, 0}, rate = 0, k = 0;
        P->propGetDoubleN(props(h), "OfxImageEffectPropProjectSize", 2, v);
        P->propGetDouble(props(h), "OfxImageEffectPropFrameRate", 0, &rate);
        Q->paramGetValue(param(h, "key"), &k);
        fill(&o, v[0] / 1000, rate / 100, k, 1);
    }
    if (w == RULER) {
        // the scale that it renders at, how far from below, the frame that it is asked for
        double k[2] = {0, 0};
        P->propGetDoubleN(in, "OfxImageEffectPropRenderScale", 2, k);
        for (int y = 0; y < rows; y++) {
            float *p = (float *)((char *)o.data + (size_t)y * o.row);
            for (int x = 0; x < cols; x++, p += 4) p[0] = k[0] / 2, p[1] = (y + 0.5f) / rows, p[2] = t / 100, p[3] = 1;
        }
    }
    if (w == LENGTH) {
        double d = 0, r[2] = {0, 0};
        OfxImageClipHandle c = 0;
        OfxPropertySetHandle p = 0;
        P->propGetDouble(props(h), "OfxImageEffectInstancePropEffectDuration", 0, &d);
        E->clipGetHandle((OfxImageEffectHandle)h, "Source", &c, &p);
        P->propGetDoubleN(p, "OfxImageEffectPropFrameRange", 2, r);
        fill(&o, d / 1000, (r[1] - r[0]) / 1000, 0, 1);
    }
    // colours that are not multiplied by their alpha, as it said in its preferences
    if (w == STRAIGHT) fill(&o, 0.8f, 0.8f, 0.8f, 0.5f);
    if (w == CHOICE) {
        const char *c = 0;
        char now[64] = "";
        Q->paramGetValue(param(h, "look"), &c);
        if (c) strncpy(now, c, 63);
        double k = 0;
        Q->paramGetValue(param(h, "key"), &k);
        float v = !strcmp(now, "half") ? 0.5f : !strcmp(now, "quarter") ? 0.25f : !strcmp(now, "whole") ? 1.0f : 0.0f;
        fill(&o, v, k / 10, 0, 1);
    }
    if (w == SLOW) for (int i = 0; i < 40; i++) usleep(50000);
    if (w == FORKS) {
        // a child that keeps what was inherited, and a crash (a signal that leaves no report)
        if (fork() == 0) {
            for (int i = 0; i < 200; i++) usleep(50000);
            _exit(0);
        }
        raise(SIGUSR1);
    }
    if (w == SAYS) M->message((void *)h, "OfxMessageError", "", "%s", "the licence has run out: a mark is drawn");
    if (w == EXITS) exit(0);
    if (s.h) E->clipReleaseImage(s.h);
    if (o.h) E->clipReleaseImage(o.h);
    return 0;
}
static char *text(const void *h, const char *name) {
    char *c = 0;
    Q->paramGetValue(param(h, name), &c);
    return c ? c : "";
}
static OfxStatus mainEntry(int w, const char *a, const void *h, OfxPropertySetHandle in, OfxPropertySetHandle out) {
    if (!strcmp(a, "OfxActionLoad")) {
        P = gHost->fetchSuite(gHost->host, "OfxPropertySuite", 1);
        E = gHost->fetchSuite(gHost->host, "OfxImageEffectSuite", 1);
        Q = gHost->fetchSuite(gHost->host, "OfxParameterSuite", 1);
        M = gHost->fetchSuite(gHost->host, "OfxMessageSuite", 2);
        D = gHost->fetchSuite(gHost->host, "OfxDrawSuite", 1);
        return 0;
    }
    if (!strcmp(a, "OfxActionDescribe")) return describe(w, h);
    if (!strcmp(a, "OfxImageEffectActionDescribeInContext")) return describeInContext(w, h);
    if (!strcmp(a, "OfxActionCreateInstance")) return 0;
    if (!strcmp(a, "OfxImageEffectActionRender")) return render(w, h, in);
    if (!strcmp(a, "OfxImageEffectActionGetClipPreferences")) {
        if (w == STRAIGHT) P->propSetString(out, "OfxImageEffectPropPreMultiplication", 0, "OfxImageUnPreMultiplied");
        if (w == SPACE) P->propSetString(out, "OfxImageClipPropPreferredColourspaces_Source", 0, text(h, "wants"));
        return w == STRAIGHT || w == SPACE ? 0 : 14;
    }
    if (!strcmp(a, "OfxImageEffectActionGetOutputColourspace") && w == SPACE && *text(h, "gives")) {
        P->propSetString(out, "OfxImageClipPropColourspace", 0, text(h, "gives"));
        return 0;
    }
    return 14;
}
#define ENTRY(N) static OfxStatus main##N(const char *a, const void *h, OfxPropertySetHandle i, OfxPropertySetHandle o) { return mainEntry(N, a, h, i, o); }
ENTRY(0) ENTRY(1) ENTRY(2) ENTRY(3) ENTRY(4) ENTRY(5) ENTRY(6) ENTRY(7) ENTRY(8) ENTRY(9) ENTRY(10) ENTRY(11) ENTRY(12) ENTRY(13) ENTRY(14) ENTRY(15) ENTRY(16) ENTRY(17) ENTRY(18) ENTRY(19)
static OfxPluginEntryPoint *const MAINS[COUNT] = {main0, main1, main2, main3, main4, main5, main6, main7, main8, main9, main10, main11, main12, main13, main14, main15, main16, main17, main18, main19};
static OfxPlugin PLUGINS[COUNT];
// All but the one with limits that are infinite, which has a bundle of its own (`JUDGE25_ONLY`): what is wrong with it is not to be seen at the others.
#ifndef JUDGE25_ONLY
#define JUDGE25_ONLY -1
#endif
__attribute__((visibility("default"))) int OfxGetNumberOfPlugins(void) {
    // it leaves a mark that code of it ran
    const char *mark = getenv("POUNCE_JUDGE25_RAN");
    if (mark) {
        FILE *f = fopen(mark, "a");
        if (f) fputs("ran\n", f), fclose(f);
    }
    return JUDGE25_ONLY >= 0 ? 1 : COUNT - 1;
}
__attribute__((visibility("default"))) OfxPlugin *OfxGetPlugin(int n) {
    n = JUDGE25_ONLY >= 0 ? JUDGE25_ONLY : n < RANGES ? n : n + 1;
    snprintf(NAMES[n], 64, "app.pounce.judge.%s", IDS[n]);
    OfxPlugin p = {"OfxImageEffectPluginAPI", 1, NAMES[n], 1,
#ifdef JUDGE25_NEW
                   1,
#else
                   0,
#endif
                   setHost, MAINS[n]};
    PLUGINS[n] = p;
    return &PLUGINS[n];
}
