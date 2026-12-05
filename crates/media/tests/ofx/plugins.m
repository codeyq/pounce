// OpenFX plug-ins for Pounce's tests, written for them (one bundle): an inversion with Metal and without, every kind of parameter, colour
// management of 1.5, an overlay drawn with the draw suite and moved by the pen, a copy (speed), and plug-ins that crash, hang, fail or need
// what Pounce does not give; whole numbers of 8 and 16 bits, generators, transitions, second pictures, and one that writes down what it hears of its
// parameters. The one that crashes ends by a signal that leaves no report of the system behind. Built by the tests with clang into their own scratch folder; nothing is installed.
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <time.h>
#include <unistd.h>
#include "ofx_min.h"

static OfxHost *gHost;
static const OfxPropertySuiteV1 *P;
static const OfxImageEffectSuiteV1 *E;
static const OfxParameterSuiteV1 *Q;
static const OfxMessageSuiteV2 *M;
static const OfxDrawSuiteV1 *D;

enum { INVERT, PARAMS, CRASH, HANG, COLOUR, OVERLAY, COPY, SECOND, FAILS, BYTES, SHORTS, CONVERT, MAKES, WIPE, THIRD, ALPHA, PAINTS, HEARS, WORKS, CLAIMS, OPAQUE, COUNT };
static const char *IDS[COUNT] = {"app.pounce.test.invert", "app.pounce.test.params", "app.pounce.test.crash", "app.pounce.test.hang", "app.pounce.test.colour",
                                 "app.pounce.test.overlay", "app.pounce.test.copy", "app.pounce.test.second", "app.pounce.test.fails",
                                 "app.pounce.test.bytes", "app.pounce.test.shorts", "app.pounce.test.convert", "app.pounce.test.makes", "app.pounce.test.wipe", "app.pounce.test.third",
                                 "app.pounce.test.alpha", "app.pounce.test.paints", "app.pounce.test.hears",
                                 "app.pounce.test.works", "app.pounce.test.claims", "app.pounce.test.opaque"};

static void setHost(OfxHost *h) { gHost = h; }
static OfxStatus load(int which) {
    P = gHost->fetchSuite(gHost->host, "OfxPropertySuite", 1);
    E = gHost->fetchSuite(gHost->host, "OfxImageEffectSuite", 1);
    Q = gHost->fetchSuite(gHost->host, "OfxParameterSuite", 1);
    M = gHost->fetchSuite(gHost->host, "OfxMessageSuite", 2);
    if (which == OVERLAY) D = gHost->fetchSuite(gHost->host, "OfxDrawSuite", 1);
    return P && E && Q && M ? kOfxStatOK : kOfxStatFailed;
}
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
static OfxStatus overlayMain(const char *action, const void *handle, OfxPropertySetHandle in, OfxPropertySetHandle out);

static OfxStatus describe(int which, const void *h) {
    OfxPropertySetHandle p = props(h);
    P->propSetString(p, "OfxPropLabel", 0, IDS[which] + 16);
    P->propSetString(p, "OfxImageEffectPluginPropGrouping", 0, "Pounce tests");
    const char *context = which == SECOND || which == THIRD ? "OfxImageEffectContextGeneral"
                          : which == MAKES                  ? "OfxImageEffectContextGenerator"
                          : which == WIPE                   ? "OfxImageEffectContextTransition"
                          : which == PAINTS                 ? "OfxImageEffectContextPaint"
                                                            : "OfxImageEffectContextFilter";
    P->propSetString(p, "OfxImageEffectPropSupportedContexts", 0, context);
    // (it is an effect as well, with a parameter of its own)
    if (which == WIPE) P->propSetString(p, "OfxImageEffectPropSupportedContexts", 1, "OfxImageEffectContextFilter");
    P->propSetString(p, "OfxImageEffectPropSupportedPixelDepths", 0, which == BYTES ? "OfxBitDepthByte" : which == SHORTS ? "OfxBitDepthShort" : "OfxBitDepthFloat");
    if (which == CONVERT) {
        P->propSetString(p, "OfxImageEffectPropSupportedPixelDepths", 1, "OfxBitDepthByte");
        P->propSetInt(p, "OfxImageEffectPropMultipleClipDepths", 0, 1);
        P->propSetString(p, "OfxImageEffectPropClipPreferencesSlaveParam", 0, "out");
    }
    if (which == INVERT || which == COPY) P->propSetString(p, "OfxImageEffectPropMetalRenderSupported", 0, "true");
    if (which == COLOUR) P->propSetString(p, "OfxImageEffectPropColourManagementStyle", 0, "OfxImageEffectColourManagementCore");
    if (which == OVERLAY) P->propSetPointer(p, "OfxImageEffectPluginPropOverlayInteractV1", 0, (void *)overlayMain);
    return kOfxStatOK;
}
static OfxPropertySetHandle define(const void *h, const char *type, const char *name) {
    OfxPropertySetHandle p = 0;
    Q->paramDefine(params(h), type, name, &p);
    return p;
}
static OfxStatus describeInContext(int which, const void *h, OfxPropertySetHandle in) {
    OfxPropertySetHandle c = 0;
    char *context = 0;
    P->propGetString(in, "OfxImageEffectPropContext", 0, &context);
    int between = context && !strcmp(context, "OfxImageEffectContextTransition");
    if (between) {
        E->clipDefine((OfxImageEffectHandle)h, "SourceFrom", &c);
        E->clipDefine((OfxImageEffectHandle)h, "SourceTo", &c);
    } else if (which != MAKES) {
        E->clipDefine((OfxImageEffectHandle)h, "Source", &c);
        if (which == ALPHA) P->propSetString(c, "OfxImageEffectPropSupportedComponents", 0, "OfxImageComponentAlpha");
    }
    E->clipDefine((OfxImageEffectHandle)h, "Output", &c);
    if (which == SECOND || which == THIRD) E->clipDefine((OfxImageEffectHandle)h, "Matte", &c);
    if (which == THIRD) E->clipDefine((OfxImageEffectHandle)h, "Shadow", &c);
    OfxPropertySetHandle p;
    switch (which) {
    case INVERT:
        p = define(h, "OfxParamTypeDouble", "amount");
        P->propSetDouble(p, "OfxParamPropDefault", 0, 1.0);
        P->propSetDouble(p, "OfxParamPropMin", 0, 0.0);
        P->propSetDouble(p, "OfxParamPropMax", 0, 1.0);
        P->propSetString(p, "OfxPropLabel", 0, "Amount");
        break;
    case PARAMS: {
        define(h, "OfxParamTypeGroup", "group");
        define(h, "OfxParamTypePage", "page");
        define(h, "OfxParamTypePushButton", "button");
        p = define(h, "OfxParamTypeDouble", "d");
        P->propSetDouble(p, "OfxParamPropDefault", 0, 0.25);
        P->propSetDouble(p, "OfxParamPropMin", 0, -10);
        P->propSetDouble(p, "OfxParamPropMax", 0, 10);
        P->propSetString(p, "OfxParamPropParent", 0, "group");
        p = define(h, "OfxParamTypeInteger", "i");
        P->propSetInt(p, "OfxParamPropDefault", 0, 3);
        P->propSetInt(p, "OfxParamPropMin", 0, -100);
        P->propSetInt(p, "OfxParamPropMax", 0, 100);
        p = define(h, "OfxParamTypeBoolean", "b");
        P->propSetInt(p, "OfxParamPropDefault", 0, 1);
        p = define(h, "OfxParamTypeChoice", "c");
        const char *opts[3] = {"zero", "one", "two"};
        P->propSetStringN(p, "OfxParamPropChoiceOption", 3, opts);
        P->propSetInt(p, "OfxParamPropDefault", 0, 2);
        p = define(h, "OfxParamTypeStrChoice", "s");
        const char *labels[2] = {"Alpha", "Beta"}, *enums[2] = {"alpha", "beta"};
        P->propSetStringN(p, "OfxParamPropChoiceOption", 2, labels);
        P->propSetStringN(p, "OfxParamPropChoiceEnum", 2, enums);
        P->propSetString(p, "OfxParamPropDefault", 0, "beta");
        p = define(h, "OfxParamTypeRGBA", "rgba");
        double c4[4] = {0.1, 0.2, 0.3, 0.4};
        P->propSetDoubleN(p, "OfxParamPropDefault", 4, c4);
        p = define(h, "OfxParamTypeDouble2D", "xy");
        double c2[2] = {5, 6};
        P->propSetDoubleN(p, "OfxParamPropDefault", 2, c2);
        p = define(h, "OfxParamTypeInteger2D", "ixy");
        int i2[2] = {7, 8};
        P->propSetIntN(p, "OfxParamPropDefault", 2, i2);
        p = define(h, "OfxParamTypeDouble3D", "xyz");
        double c3[3] = {1, 2, 3};
        P->propSetDoubleN(p, "OfxParamPropDefault", 3, c3);
        p = define(h, "OfxParamTypeString", "text");
        P->propSetString(p, "OfxParamPropDefault", 0, "hello");
        p = define(h, "OfxParamTypeDouble", "two words");
        break;
    }
    case CONVERT: {
        p = define(h, "OfxParamTypeChoice", "out");
        const char *opts[2] = {"float", "byte"};
        P->propSetStringN(p, "OfxParamPropChoiceOption", 2, opts);
        break;
    }
    case MAKES: {
        p = define(h, "OfxParamTypeRGBA", "colour");
        double c4[4] = {0.5, 0.25, 0.125, 1};
        P->propSetDoubleN(p, "OfxParamPropDefault", 4, c4);
        define(h, "OfxParamTypePushButton", "grey");
        break;
    }
    case WIPE:
        if (between) {
            define(h, "OfxParamTypeDouble", "Transition");
            define(h, "OfxParamTypeBoolean", "reverse");
        } else
            define(h, "OfxParamTypeDouble", "lift");
        break;
    case HEARS:
        define(h, "OfxParamTypeDouble", "a");
        define(h, "OfxParamTypeDouble", "b");
        p = define(h, "OfxParamTypePushButton", "zero");
        P->propSetString(p, "OfxPropLabel", 0, "Back to Zero");
        break;
    case COLOUR: {
        p = define(h, "OfxParamTypeChoice", "mode");
        const char *opts[5] = {"pass", "square", "grey", "whole", "half"};
        P->propSetStringN(p, "OfxParamPropChoiceOption", 5, opts);
        break;
    }
    case OVERLAY:
        p = define(h, "OfxParamTypeDouble2D", "centre");
        double c[2] = {16, 16};
        P->propSetDoubleN(p, "OfxParamPropDefault", 2, c);
        P->propSetString(p, "OfxParamPropDoubleType", 0, "OfxParamDoubleTypeXYAbsolute");
        p = define(h, "OfxParamTypeDouble", "size");
        P->propSetDouble(p, "OfxParamPropDefault", 0, 4);
        define(h, "OfxParamTypePushButton", "home");
        break;
    }
    return kOfxStatOK;
}
typedef struct Img {
    OfxPropertySetHandle h;
    void *data;
    int bounds[4];
    int row;
} Img;
static int image(const void *inst, const char *clip, OfxTime t, Img *i) {
    OfxImageClipHandle c = 0;
    if (E->clipGetHandle((OfxImageEffectHandle)inst, clip, &c, 0) != kOfxStatOK) return 0;
    if (E->clipGetImage(c, t, 0, &i->h) != kOfxStatOK) return 0;
    P->propGetPointer(i->h, "OfxImagePropData", 0, &i->data);
    P->propGetIntN(i->h, "OfxImagePropBounds", 4, i->bounds);
    P->propGetInt(i->h, "OfxImagePropRowBytes", 0, &i->row);
    return 1;
}
static float *px(Img *i, int x, int y) { return (float *)((char *)i->data + (size_t)(y - i->bounds[1]) * i->row) + 4 * (x - i->bounds[0]); }

// What it heard of its parameters: the name, who changed it (U a person, P itself), the value.
static char heard[4096];
static void hears(const void *inst, OfxPropertySetHandle in) {
    char *name = 0, *why = 0;
    P->propGetString(in, "OfxPropName", 0, &name);
    P->propGetString(in, "OfxPropChangeReason", 0, &why);
    double v = 0;
    int person = why && !strcmp(why, "OfxChangeUserEdited");
    if (!strcmp(name, "zero")) {
        Q->paramSetValue(param(inst, "a"), 0.0);
        Q->paramSetValue(param(inst, "b"), 0.0);
    } else
        Q->paramGetValue(param(inst, name), &v);
    size_t n = strlen(heard);
    snprintf(heard + n, sizeof heard - n, "%s%c%g ", name, person ? 'U' : 'P', v);
    // (also for who does not ask it anything)
    const char *to = getenv("POUNCE_TEST_HEARD");
    FILE *f = to ? fopen(to, "a") : 0;
    if (f) {
        fputs(heard + n, f);
        fclose(f);
    }
    // b is twice a, whenever a person sets a
    if (person && !strcmp(name, "a")) Q->paramSetValue(param(inst, "b"), 2 * v);
}
static int depth(Img *i) {
    char *d = 0;
    P->propGetString(i->h, "OfxImageEffectPropPixelDepth", 0, &d);
    return !strcmp(d, "OfxBitDepthByte") ? 1 : !strcmp(d, "OfxBitDepthShort") ? 2 : 4;
}
static void *at(Img *i, int x, int y) { return (char *)i->data + (size_t)(y - i->bounds[1]) * i->row + (size_t)4 * depth(i) * (x - i->bounds[0]); }

static id<MTLComputePipelineState> pipeline(id<MTLDevice> dev) {
    static id<MTLComputePipelineState> pso;
    if (pso) return pso;
    NSString *src = @"#include <metal_stdlib>\nusing namespace metal;\n"
                     "kernel void inv(device const float4* a [[buffer(0)]], device float4* b [[buffer(1)]], constant uint2& u [[buffer(2)]], constant float& k [[buffer(3)]], uint2 g [[thread_position_in_grid]]) {"
                     " if (g.x >= u.x) return; uint i = g.y * u.y + g.x; float4 v = a[i]; b[i] = float4(mix(v.rgb, 1.0 - v.rgb, k), v.a); }";
    NSError *e = nil;
    id<MTLLibrary> lib = [dev newLibraryWithSource:src options:nil error:&e];
    pso = [dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"inv"] error:&e];
    return pso;
}
static OfxStatus render(int which, const void *inst, OfxPropertySetHandle in) {
    OfxTime t = 0;
    P->propGetDouble(in, "OfxPropTime", 0, &t);
    int metal = 0;
    P->propGetInt(in, "OfxImageEffectPropMetalEnabled", 0, &metal);
    if (which == CRASH) {
        signal(SIGUSR1, SIG_DFL);
        raise(SIGUSR1);
        for (;;) usleep(1000);
    }
    if (which == HANG)
        for (;;) usleep(1000);
    // it works for two seconds and a half of its process, however busy the Mac is
    if (which == WORKS)
        for (clock_t from = clock(); clock() - from < 5 * CLOCKS_PER_SEC / 2;) ;
    if (which == CLAIMS) {
        M->setPersistentMessage((void *)inst, "OfxMessageError", "", "the licence server crashed, it does not answer");
        return kOfxStatFailed;
    }
    if (which == FAILS) {
        M->setPersistentMessage((void *)inst, "OfxMessageError", "", "no licence for %s on frame %d", "this Mac", (int)t);
        return kOfxStatFailed;
    }
    Img a, b, m;
    if (which == MAKES) {
        double c[4] = {0};
        if (!image(inst, "Output", t, &b)) return kOfxStatFailed;
        Q->paramGetValueAtTime(param(inst, "colour"), t, &c[0], &c[1], &c[2], &c[3]);
        // (the frame number is in the first pixel from the bottom)
        for (int y = b.bounds[1]; y < b.bounds[3]; y++)
            for (int x = b.bounds[0]; x < b.bounds[2]; x++)
                for (int n = 0; n < 4; n++) ((float *)at(&b, x, y))[n] = x == 0 && y == 0 && n == 0 ? (float)t / 100 : (float)c[n];
        E->clipReleaseImage(b.h);
        return kOfxStatOK;
    }
    if (which == WIPE && image(inst, "SourceFrom", t, &a)) {
        double k = 0;
        int back = 0;
        if (!image(inst, "SourceTo", t, &m) || !image(inst, "Output", t, &b)) return kOfxStatFailed;
        Q->paramGetValueAtTime(param(inst, "Transition"), t, &k);
        Q->paramGetValueAtTime(param(inst, "reverse"), t, &back);
        int w = b.bounds[2] - b.bounds[0];
        for (int y = b.bounds[1]; y < b.bounds[3]; y++)
            for (int x = b.bounds[0]; x < b.bounds[2]; x++) memcpy(at(&b, x, y), at((back ? w - 1 - x : x) < k * w ? &m : &a, x, y), 16);
        E->clipReleaseImage(a.h);
        E->clipReleaseImage(m.h);
        E->clipReleaseImage(b.h);
        return kOfxStatOK;
    }
    if (!image(inst, "Source", t, &a) || !image(inst, "Output", t, &b)) return kOfxStatFailed;
    int w = a.bounds[2] - a.bounds[0], h = a.bounds[3] - a.bounds[1];
    OfxStatus r = kOfxStatOK;
    if (which == HEARS) {
        M->message((void *)inst, "OfxMessageLog", "", "heard %s", heard);
        if (heard[0]) M->setPersistentMessage((void *)inst, "OfxMessageMessage", "", "heard %s", heard);
    }
    if (which == SECOND) {
        if (!image(inst, "Matte", t, &m)) return kOfxStatFailed;
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++) {
                float *u = at(&a, x, y), *k = at(&m, x, y), *v = at(&b, x, y);
                for (int n = 0; n < 4; n++) v[n] = u[n] * k[n == 3 ? 3 : 0];
            }
        E->clipReleaseImage(m.h);
        goto done;
    }
    if (which == BYTES || which == SHORTS) {
        int e = depth(&a);
        if (e != (which == BYTES ? 1 : 2) || depth(&b) != e) return kOfxStatFailed;
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                for (int n = 0; n < 4; n++) {
                    void *u = at(&a, x, y), *v = at(&b, x, y);
                    if (e == 1) ((uint8_t *)v)[n] = n == 3 ? ((uint8_t *)u)[n] : 255 - ((uint8_t *)u)[n];
                    if (e == 2) ((uint16_t *)v)[n] = n == 3 ? ((uint16_t *)u)[n] : 65535 - ((uint16_t *)u)[n];
                }
        goto done;
    }
    if (which == CONVERT) {
        // floats to whole numbers, the red is how many bytes a value of the output has
        int e = depth(&b);
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                for (int n = 0; n < 4; n++) {
                    float u = n == 0 ? e / 8.0f : ((float *)at(&a, x, y))[n];
                    if (e == 1) ((uint8_t *)at(&b, x, y))[n] = (uint8_t)(u * 255 + 0.5f);
                    if (e == 4) ((float *)at(&b, x, y))[n] = u;
                }
        goto done;
    }
    if (metal && (which == INVERT || which == COPY)) {
        void *q = 0;
        P->propGetPointer(in, "OfxImageEffectPropMetalCommandQueue", 0, &q);
        id<MTLCommandQueue> queue = (__bridge id<MTLCommandQueue>)q;
        id<MTLBuffer> src = (__bridge id<MTLBuffer>)a.data, dst = (__bridge id<MTLBuffer>)b.data;
        id<MTLCommandBuffer> cb = [queue commandBuffer];
        if (which == COPY) {
            id<MTLBlitCommandEncoder> e = [cb blitCommandEncoder];
            [e copyFromBuffer:src sourceOffset:0 toBuffer:dst destinationOffset:0 size:(NSUInteger)a.row * h];
            [e endEncoding];
        } else {
            double k = 1;
            Q->paramGetValueAtTime(param(inst, "amount"), t, &k);
            float kf = (float)k;
            uint32_t u[2] = {(uint32_t)w, (uint32_t)(a.row / 16)};
            id<MTLComputeCommandEncoder> e = [cb computeCommandEncoder];
            [e setComputePipelineState:pipeline(queue.device)];
            [e setBuffer:src offset:0 atIndex:0];
            [e setBuffer:dst offset:0 atIndex:1];
            [e setBytes:u length:8 atIndex:2];
            [e setBytes:&kf length:4 atIndex:3];
            [e dispatchThreads:MTLSizeMake(w, h, 1) threadsPerThreadgroup:MTLSizeMake(16, 16, 1)];
            [e endEncoding];
        }
        [cb commit];
        M->message((void *)inst, "OfxMessageLog", "", "rendered with %s", "metal");
        goto done;
    }
    if (which == COPY) {
        for (int y = 0; y < h; y++) memcpy(px(&b, 0, y), px(&a, 0, y), (size_t)w * 16);
        M->message((void *)inst, "OfxMessageLog", "", "rendered with %s", "the cpu");
        goto done;
    }
    double k = 1, d = 0, rgba[4] = {0}, xy[2] = {0}, xyz[3] = {0}, centre[2] = {0}, size = 0;
    int i = 0, bo = 0, c = 0, ixy[2] = {0}, mode = 0;
    char *s = 0, *text = 0;
    unsigned int keys = 0;
    if (which == INVERT) Q->paramGetValueAtTime(param(inst, "amount"), t, &k);
    if (which == PARAMS) {
        Q->paramGetValueAtTime(param(inst, "d"), t, &d);
        Q->paramGetValue(param(inst, "i"), &i);
        Q->paramGetValueAtTime(param(inst, "b"), t, &bo);
        Q->paramGetValueAtTime(param(inst, "c"), t, &c);
        Q->paramGetValueAtTime(param(inst, "s"), t, &s);
        Q->paramGetValueAtTime(param(inst, "rgba"), t, &rgba[0], &rgba[1], &rgba[2], &rgba[3]);
        Q->paramGetValueAtTime(param(inst, "xy"), t, &xy[0], &xy[1]);
        Q->paramGetValueAtTime(param(inst, "ixy"), t, &ixy[0], &ixy[1]);
        Q->paramGetValueAtTime(param(inst, "xyz"), t, &xyz[0], &xyz[1], &xyz[2]);
        Q->paramGetValue(param(inst, "text"), &text);
        Q->paramGetNumKeys(param(inst, "d"), &keys);
    }
    char space[64] = {0};
    if (which == COLOUR) {
        Q->paramGetValueAtTime(param(inst, "mode"), t, &mode);
        OfxImageClipHandle cl = 0;
        OfxPropertySetHandle cp = 0;
        char *cs = 0;
        E->clipGetHandle((OfxImageEffectHandle)inst, "Source", &cl, &cp);
        P->propGetString(cp, "OfxImageClipPropColourspace", 0, &cs);
        if (cs) strncpy(space, cs, 63);
        M->message((void *)inst, "OfxMessageLog", "", "source=%s", space);
    }
    if (which == OVERLAY) {
        Q->paramGetValueAtTime(param(inst, "centre"), t, &centre[0], &centre[1]);
        Q->paramGetValueAtTime(param(inst, "size"), t, &size);
    }
    for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++) {
            float *u = px(&a, x + a.bounds[0], y + a.bounds[1]), *v = px(&b, x + b.bounds[0], y + b.bounds[1]);
            for (int n = 0; n < 4; n++) v[n] = u[n];
            // (what is written as alpha is nothing: it said so)
            if (which == OPAQUE) v[3] = 0.25f;
            if (which == INVERT)
                for (int n = 0; n < 3; n++) v[n] = u[n] + (float)k * (1 - 2 * u[n]);
            if (which == COLOUR && mode == 1)
                for (int n = 0; n < 3; n++) v[n] = u[n] * u[n];
            if (which == COLOUR && mode == 2)
                for (int n = 0; n < 3; n++) v[n] = 0.4135884f;
            // what it was given without its alpha; grey that is half there
            if (which == COLOUR && mode == 3)
                for (int n = 0; n < 4; n++) v[n] = u[n] / u[3];
            if (which == COLOUR && mode == 4)
                for (int n = 0; n < 4; n++) v[n] = n == 3 ? 0.5f : 0.4135884f / 2;
            if (which == OVERLAY && fabs(x + 0.5 - centre[0]) < size && fabs(y + 0.5 - centre[1]) < size)
                for (int n = 0; n < 4; n++) v[n] = 1;
        }
    if (which == PARAMS) {
        float row[6][4] = {{d, i, bo, c},
                           {s && !strcmp(s, "beta") ? 1 : (s && !strcmp(s, "alpha") ? 0 : -1), rgba[0], rgba[1], rgba[2]},
                           {rgba[3], xy[0], xy[1], ixy[0]},
                           {ixy[1], xyz[0], xyz[1], xyz[2]},
                           {text ? strlen(text) : -1, text ? text[0] : -1, keys, t}};
        for (int n = 0; n < 5 && n < w; n++) memcpy(px(&b, n + b.bounds[0], b.bounds[1]), row[n], 16);
    }
    if (which == INVERT) M->message((void *)inst, "OfxMessageLog", "", "rendered with %s", "the cpu");
done:
    E->clipReleaseImage(a.h);
    E->clipReleaseImage(b.h);
    return r;
}
static OfxStatus clipPreferences(int which, const void *h, OfxPropertySetHandle out) {
    if (which == CONVERT) {
        int to = 0;
        Q->paramGetValue(param(h, "out"), &to);
        P->propSetString(out, "OfxImageClipPropDepth_Output", 0, to ? "OfxBitDepthByte" : "OfxBitDepthFloat");
        return kOfxStatOK;
    }
    if (which == OPAQUE) return P->propSetString(out, "OfxImageEffectPropPreMultiplication", 0, "OfxImageOpaque");
    if (which != COLOUR) return kOfxStatReplyDefault;
    const char *spaces[3] = {"g18_rec709_tx", "ACEScct", "ofx_scene_linear"};
    P->propSetStringN(out, "OfxImageClipPropPreferredColourspaces_Source", 3, spaces);
    return kOfxStatOK;
}
static OfxStatus mainEntry(int which, const char *action, const void *h, OfxPropertySetHandle in, OfxPropertySetHandle out) {
    if (!strcmp(action, "OfxActionLoad")) return load(which);
    if (!strcmp(action, "OfxActionDescribe")) return describe(which, h);
    if (!strcmp(action, "OfxImageEffectActionDescribeInContext")) return describeInContext(which, h, in);
    if (!strcmp(action, "OfxImageEffectActionRender")) return render(which, h, in);
    if (!strcmp(action, "OfxImageEffectActionGetClipPreferences")) return clipPreferences(which, h, out);
    if (!strcmp(action, "OfxActionInstanceChanged") && which == HEARS) {
        hears(h, in);
        return kOfxStatOK;
    }
    if (!strcmp(action, "OfxActionInstanceChanged") && which == MAKES) {
        char *name = 0;
        P->propGetString(in, "OfxPropName", 0, &name);
        if (name && !strcmp(name, "grey")) Q->paramSetValue(param(h, "colour"), 0.5, 0.5, 0.5, 1.0);
        return kOfxStatOK;
    }
    // the button "home" puts the cross back to (16, 16)
    if (!strcmp(action, "OfxActionInstanceChanged") && which == OVERLAY) {
        char *name = 0;
        P->propGetString(in, "OfxPropName", 0, &name);
        if (name && !strcmp(name, "home")) Q->paramSetValue(param(h, "centre"), 16.0, 16.0);
        return kOfxStatOK;
    }
    if (!strcmp(action, "OfxImageEffectActionGetOutputColourspace") && which == COLOUR) {
        P->propSetString(out, "OfxImageClipPropColourspace", 0, "OfxColourspace_Source");
        return kOfxStatOK;
    }
    return kOfxStatReplyDefault;
}
// ------------------------------------------------------------------ the overlay: a cross at the centre, the pen moves it
static int grabbed;
static OfxStatus overlayMain(const char *action, const void *handle, OfxPropertySetHandle in, OfxPropertySetHandle out) {
    if (!strcmp(action, "OfxActionDescribe") || !strcmp(action, "OfxActionCreateInstance")) return kOfxStatOK;
    void *inst = 0;
    P->propGetPointer(in, "OfxPropEffectInstance", 0, &inst);
    OfxTime t = 0;
    P->propGetDouble(in, "OfxPropTime", 0, &t);
    double c[2] = {0}, size = 0;
    Q->paramGetValueAtTime(param(inst, "centre"), t, &c[0], &c[1]);
    Q->paramGetValueAtTime(param(inst, "size"), t, &size);
    if (!strcmp(action, "OfxInteractActionDraw")) {
        void *ctx = 0;
        P->propGetPointer(in, "OfxInteractPropDrawContext", 0, &ctx);
        OfxRGBAColourF red = {1, 0, 0, 1};
        D->setColour(ctx, &red);
        D->setLineWidth(ctx, 2);
        OfxPointD l[4] = {{c[0] - size, c[1]}, {c[0] + size, c[1]}, {c[0], c[1] - size}, {c[0], c[1] + size}};
        D->draw(ctx, 0, l, 4);
        OfxPointD r[2] = {{c[0] - 2 * size, c[1] - 2 * size}, {c[0] + 2 * size, c[1] + 2 * size}};
        D->setLineStipple(ctx, 2);
        D->draw(ctx, 3, r, 2);
        OfxPointD at = {c[0], c[1] + 3 * size};
        D->drawText(ctx, "centre", &at, 0);
        return kOfxStatOK;
    }
    double pen[2] = {0};
    P->propGetDoubleN(in, "OfxInteractPropPenPosition", 2, pen);
    if (!strcmp(action, "OfxInteractActionPenDown")) {
        grabbed = fabs(pen[0] - c[0]) <= 2 * size && fabs(pen[1] - c[1]) <= 2 * size;
        return grabbed ? kOfxStatOK : kOfxStatReplyDefault;
    }
    if (!strcmp(action, "OfxInteractActionPenMotion") && grabbed) {
        Q->paramSetValue(param(inst, "centre"), pen[0], pen[1]);
        return kOfxStatOK;
    }
    if (!strcmp(action, "OfxInteractActionPenUp") && grabbed) {
        grabbed = 0;
        Q->paramSetValue(param(inst, "centre"), pen[0], pen[1]);
        return kOfxStatOK;
    }
    return kOfxStatReplyDefault;
}
#define ENTRY(n) \
    static OfxStatus main##n(const char *a, const void *h, OfxPropertySetHandle i, OfxPropertySetHandle o) { return mainEntry(n, a, h, i, o); }
ENTRY(0) ENTRY(1) ENTRY(2) ENTRY(3) ENTRY(4) ENTRY(5) ENTRY(6) ENTRY(7) ENTRY(8) ENTRY(9) ENTRY(10) ENTRY(11) ENTRY(12) ENTRY(13) ENTRY(14) ENTRY(15) ENTRY(16) ENTRY(17) ENTRY(18) ENTRY(19) ENTRY(20)
static OfxStatus (*mains[COUNT])(const char *, const void *, OfxPropertySetHandle, OfxPropertySetHandle) = {main0, main1, main2, main3, main4, main5, main6, main7, main8, main9, main10, main11, main12, main13, main14, main15, main16, main17, main18, main19, main20};
static OfxPlugin plugins[COUNT];
__attribute__((visibility("default"))) int OfxGetNumberOfPlugins(void) { return COUNT; }
__attribute__((visibility("default"))) OfxPlugin *OfxGetPlugin(int n) {
    if (n < 0 || n >= COUNT) return 0;
    plugins[n] = (OfxPlugin){"OfxImageEffectPluginAPI", 1, IDS[n], 1, 0, setHost, mains[n]};
    return &plugins[n];
}
