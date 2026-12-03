#import <AppKit/AppKit.h>
#import <dispatch/dispatch.h>
#import <math.h>
#import <stdbool.h>

@interface PlayheadBackdropView : NSVisualEffectView
@end

@implementation PlayheadBackdropView

- (NSView *)hitTest:(NSPoint)point {
  (void)point;
  return nil;
}

@end

static NSImage *playhead_rounded_mask_image(CGFloat radius) {
  CGFloat r = fmax(0.0, radius);
  if (r < 0.5) {
    return nil;
  }
  CGFloat edge = ceil(r) + 1.0;
  CGFloat dim = edge * 2.0 + 2.0;
  NSSize size = NSMakeSize(dim, dim);
  NSImage *mask = [NSImage imageWithSize:size
                                 flipped:NO
                          drawingHandler:^BOOL(NSRect dstRect) {
    NSRect insetRect = NSInsetRect(dstRect, 0.5, 0.5);
    CGFloat insetRadius = fmax(0.0, r - 0.5);
    [[NSColor blackColor] setFill];
    NSBezierPath *path = [NSBezierPath bezierPathWithRoundedRect:insetRect
                                                         xRadius:insetRadius
                                                         yRadius:insetRadius];
    [path fill];
    return YES;
  }];
  mask.capInsets = NSEdgeInsetsMake(edge, edge, edge, edge);
  mask.resizingMode = NSImageResizingModeStretch;
  return mask;
}

static bool playhead_apply_backdrop_on_main(void *rawView, bool enabled, double cornerRadius) {
  if (rawView == NULL) {
    return false;
  }
  NSView *view = (__bridge NSView *)rawView;
  NSWindow *window = [view window];
  NSView *container = (window != nil && window.contentView != nil) ? window.contentView : view;
  if (container == nil) {
    return false;
  }

  PlayheadBackdropView *existing = nil;
  for (NSView *subview in container.subviews) {
    if ([subview isKindOfClass:[PlayheadBackdropView class]]) {
      existing = (PlayheadBackdropView *)subview;
      break;
    }
  }

  if (!enabled) {
    if (existing != nil) {
      [existing removeFromSuperview];
    }
    return true;
  }

  if (window != nil) {
    [window setOpaque:NO];
    [window setBackgroundColor:[NSColor clearColor]];
  }

  PlayheadBackdropView *backdrop = existing;
  if (backdrop == nil) {
    backdrop = [[PlayheadBackdropView alloc] initWithFrame:container.bounds];
    backdrop.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    backdrop.blendingMode = NSVisualEffectBlendingModeBehindWindow;
    backdrop.material = NSVisualEffectMaterialFullScreenUI;
    backdrop.state = NSVisualEffectStateActive;
    NSAppearance *dark = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    if (dark != nil) {
      backdrop.appearance = dark;
    }
    [container addSubview:backdrop positioned:NSWindowBelow relativeTo:nil];
  } else {
    backdrop.frame = container.bounds;
    if (container.subviews.firstObject != backdrop) {
      [backdrop removeFromSuperview];
      [container addSubview:backdrop positioned:NSWindowBelow relativeTo:nil];
    }
  }

  backdrop.maskImage = playhead_rounded_mask_image((CGFloat)cornerRadius);
  return true;
}

bool playhead_set_macos_backdrop(void *rawView, bool enabled, double cornerRadius) {
  if (rawView == NULL) {
    return false;
  }
  if ([NSThread isMainThread]) {
    @autoreleasepool {
      return playhead_apply_backdrop_on_main(rawView, enabled, cornerRadius);
    }
  }
  __block bool ok = false;
  dispatch_sync(dispatch_get_main_queue(), ^{
    @autoreleasepool {
      ok = playhead_apply_backdrop_on_main(rawView, enabled, cornerRadius);
    }
  });
  return ok;
}
