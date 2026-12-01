// Renders assets/icon/Pounce.iconset from the mark; build: clang -fobjc-arc tools/make_icon.m -framework AppKit -o /tmp/make_icon
#import <AppKit/AppKit.h>
static void draw(CGContextRef c, CGFloat s) {
    CGContextScaleCTM(c, s / 1024, s / 1024);
    CGPathRef r = CGPathCreateWithRoundedRect(CGRectMake(100, 100, 824, 824), 186, 186, NULL);
    CGContextAddPath(c, r); CGContextSetRGBFillColor(c, 0x1c/255.0, 0x1c/255.0, 0x1c/255.0, 1); CGContextFillPath(c);
    CGContextAddPath(c, r); CGContextSetRGBStrokeColor(c, 0x3a/255.0, 0x3a/255.0, 0x3a/255.0, 1); CGContextSetLineWidth(c, 4); CGContextStrokePath(c);
    CGContextTranslateCTM(c, 212, 1024 - 226); CGContextScaleCTM(c, 25, -25);
    CGContextSetRGBFillColor(c, 0xD4/255.0, 0xDA/255.0, 0x5B/255.0, 1); CGContextSetRGBStrokeColor(c, 0xD4/255.0, 0xDA/255.0, 0x5B/255.0, 1);
    CGMutablePathRef p = CGPathCreateMutable();
    CGPathMoveToPoint(p, 0, 1.6, 19); CGPathAddCurveToPoint(p, 0, 2.2, 9.6, 8.4, 3.4, 15.3, 6.4); CGPathAddLineToPoint(p, 0, 16.8, 2.4); CGPathAddLineToPoint(p, 0, 18.7, 5.8); CGPathAddLineToPoint(p, 0, 22, 4.4); CGPathAddLineToPoint(p, 0, 21.2, 9.1);
    CGPathAddCurveToPoint(p, 0, 21.8, 11.7, 20.6, 13.4, 18.6, 13.5); CGPathAddCurveToPoint(p, 0, 18.5, 16.2, 19.6, 18.9, 21.6, 21.6); CGPathAddLineToPoint(p, 0, 18.1, 21.6); CGPathAddCurveToPoint(p, 0, 16.2, 16.8, 14.2, 11.2, 10.8, 11.2); CGPathAddCurveToPoint(p, 0, 7.5, 11.2, 5, 14.4, 1.6, 19); CGPathCloseSubpath(p);
    CGContextAddPath(c, p); CGContextFillPath(c);
    CGMutablePathRef t = CGPathCreateMutable(); CGPathMoveToPoint(t, 0, 4.6, 10.5); CGPathAddCurveToPoint(t, 0, 1.7, 9.4, 1.2, 5.9, 3.1, 2.4);
    CGContextAddPath(c, t); CGContextSetLineWidth(c, 1.5); CGContextSetLineCap(c, kCGLineCapRound); CGContextStrokePath(c);
}
int main(int n, char **v) { @autoreleasepool {
    NSString *dir = @(v[1]);
    [NSFileManager.defaultManager createDirectoryAtPath:dir withIntermediateDirectories:YES attributes:nil error:nil];
    int pts[] = {16, 32, 128, 256, 512};
    for (int i = 0; i < 5; i++) for (int k = 1; k <= 2; k++) {
        int s = pts[i] * k; CGColorSpaceRef cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef c = CGBitmapContextCreate(NULL, s, s, 8, 0, cs, (CGBitmapInfo)kCGImageAlphaPremultipliedLast); draw(c, s);
        NSBitmapImageRep *r = [[NSBitmapImageRep alloc] initWithCGImage:CGBitmapContextCreateImage(c)];
        NSString *f = [dir stringByAppendingPathComponent:[NSString stringWithFormat:@"icon_%dx%d%@.png", pts[i], pts[i], k == 2 ? @"@2x" : @""]];
        [[r representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:f atomically:YES];
    }
} return 0; }
