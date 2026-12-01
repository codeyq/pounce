// mainwake SECONDS FPS (built and run by `bench`, suites/system.rs): how punctually a main thread is woken by its run loop, as the thread that shows the pictures of an application is, and which
// frames of FPS it would never have seen. No window, nothing in the Dock, nothing is drawn. One line of JSON at the end.
//   timer: a timer of the run loop, 120 times a second
//   link:  the display link of the main screen (60 to 120 Hz, like Pounce's), null where there is none or it never ticks
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <pthread/qos.h>

typedef struct {
    long ticks, late4, late8, late16, seen, last, first;
    double max;
} Wakes;
static double begin, fps, secs;
static Wakes timer = {.last = -1}, linked = {.last = -1};

static void woke(Wakes *w, double late) {
    double ms = late * 1e3, t = CACurrentMediaTime() - begin;
    w->ticks++;
    w->late4 += ms > 4;
    w->late8 += ms > 1000.0 / 120;
    w->late16 += ms > 1000.0 / 60;
    if (ms > w->max)
        w->max = ms;
    long f = (long)(t * fps), first = (long)(0.5 * fps);
    if (f > w->last) {
        if (f >= first)
            w->seen++;
        w->last = f;
    }
}
static NSString *said(Wakes *w) {
    if (w->ticks < 10)
        return @"null";
    long first = (long)(0.5 * fps), due = w->last - first + 1;
    return [NSString stringWithFormat:@"{\"ticks\":%ld,\"late4\":%ld,\"late8\":%ld,\"late16\":%ld,\"max\":%.3f,\"lost\":%ld}", w->ticks, w->late4, w->late8, w->late16, w->max,
                                      due > w->seen ? due - w->seen : 0];
}
@interface Link : NSObject
- (void)tick:(CADisplayLink *)l;
@end
@implementation Link
- (void)tick:(CADisplayLink *)l {
    // the frame that begins here was announced for `timestamp`
    woke(&linked, CACurrentMediaTime() - l.timestamp);
}
@end

int main(int argc, const char **argv) {
    @autoreleasepool {
        if (argc != 3)
            return 2;
        secs = atof(argv[1]);
        fps = atof(argv[2]);
        pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
        [[NSApplication sharedApplication] setActivationPolicy:NSApplicationActivationPolicyProhibited];
        begin = CACurrentMediaTime();
        double hz = 120;
        __block long n = 0;
        double made = CACurrentMediaTime();
        CFRunLoopTimerRef t = CFRunLoopTimerCreateWithHandler(NULL, CFAbsoluteTimeGetCurrent() + 1 / hz, 1 / hz, 0, 0, ^(CFRunLoopTimerRef x) {
          // tick n was due (n + 1) / hz after the timer was made; a run loop leaves out the ones it missed, as a display link does
          double now = CACurrentMediaTime();
          double due = made + (n + 1) / hz;
          woke(&timer, now > due ? now - due : 0);
          n = MAX(n + 1, (long)floor((now - made) * hz));
        });
        CFRunLoopAddTimer(CFRunLoopGetMain(), t, kCFRunLoopCommonModes);
        Link *target = [Link new];
        CADisplayLink *link = [[NSScreen mainScreen] displayLinkWithTarget:target selector:@selector(tick:)];
        link.preferredFrameRateRange = CAFrameRateRangeMake(60, 120, 120);
        [link addToRunLoop:[NSRunLoop mainRunLoop] forMode:NSRunLoopCommonModes];
        while (CACurrentMediaTime() - begin < secs)
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, false);
        [link invalidate];
        printf("{\"timer\":%s,\"link\":%s}\n", said(&timer).UTF8String, said(&linked).UTF8String);
    }
    return 0;
}
