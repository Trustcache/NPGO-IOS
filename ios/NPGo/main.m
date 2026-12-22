#import <UIKit/UIKit.h>
#import <objc/runtime.h>
#import "npgo_bridge.h"

@interface NpgoLifecycleHook : NSObject
+ (void)installStatusBarDark:(BOOL)dark;
@end

static BOOL gStatusBarDarkUi = NO;
static BOOL gStatusBarStyled = NO;

/// Wall-clock time the app last went to the background (0 = not since launch). iOS also
/// reports "became active" after Control Center, permission prompts, the app switcher
/// and our own sign-in sheet; none of those should reload the data.
static CFAbsoluteTime gBackgroundedAt = 0;
/// A return to the app only refreshes the dashboard after this long away, the same
/// age the in-app refresh timer already uses.
static const CFTimeInterval kNpgoResumeRefreshAfterSeconds = 300.0;

static UIStatusBarStyle npgo_preferredStatusBarStyle(id self, SEL _cmd) {
    (void)self;
    (void)_cmd;
    if (!gStatusBarStyled) {
        return UIStatusBarStyleDefault;
    }
    if (@available(iOS 13.0, *)) {
        return gStatusBarDarkUi ? UIStatusBarStyleLightContent : UIStatusBarStyleDarkContent;
    }
    return gStatusBarDarkUi ? UIStatusBarStyleLightContent : UIStatusBarStyleDefault;
}

static BOOL npgo_applicationOpenURL(id self, SEL _cmd, UIApplication *app, NSURL *url, NSDictionary<UIApplicationOpenURLOptionsKey, id> *options) {
    (void)self;
    (void)_cmd;
    (void)app;
    (void)options;
    if (url != nil && url.absoluteString != nil) {
        npgo_ios_on_open_url(url.absoluteString.UTF8String);
        return YES;
    }
    return NO;
}

@implementation NpgoLifecycleHook

+ (void)load {
    NSNotificationCenter *center = [NSNotificationCenter defaultCenter];
    [center addObserver:self
               selector:@selector(onDidFinishLaunching:)
                   name:UIApplicationDidFinishLaunchingNotification
                 object:nil];
    [center addObserver:self
               selector:@selector(onDidEnterBackground:)
                   name:UIApplicationDidEnterBackgroundNotification
                 object:nil];
    [center addObserver:self
               selector:@selector(onDidBecomeActive:)
                   name:UIApplicationDidBecomeActiveNotification
                 object:nil];
}

+ (void)onDidEnterBackground:(NSNotification *)note {
    (void)note;
    gBackgroundedAt = CFAbsoluteTimeGetCurrent();
}

+ (void)onDidFinishLaunching:(NSNotification *)note {
    npgo_applock_boot();
    npgo_cookies_prewarm();
    npgo_shortcuts_refresh();
    id<UIApplicationDelegate> delegate = [UIApplication sharedApplication].delegate;
    if (delegate != nil) {
        Class cls = object_getClass(delegate);
        SEL sel = @selector(application:openURL:options:);
        if (!class_addMethod(cls, sel, (IMP)npgo_applicationOpenURL, "B@:@@@")) {
            Method m = class_getInstanceMethod(cls, sel);
            if (m != NULL) {
                method_setImplementation(m, (IMP)npgo_applicationOpenURL);
            }
        }
    }

    NSURL *launchUrl = note.userInfo[UIApplicationLaunchOptionsURLKey];
    if ([launchUrl isKindOfClass:[NSURL class]] && launchUrl.absoluteString != nil) {
        npgo_ios_on_open_url(launchUrl.absoluteString.UTF8String);
    }
}

+ (void)onDidBecomeActive:(NSNotification *)note {
    (void)note;
    if (gBackgroundedAt <= 0) {
        // Never backgrounded (cold start, or a system overlay/sheet was dismissed).
        return;
    }
    CFTimeInterval away = CFAbsoluteTimeGetCurrent() - gBackgroundedAt;
    gBackgroundedAt = 0;
    if (away >= kNpgoResumeRefreshAfterSeconds) {
        npgo_ios_on_resumed();
    }
}

+ (void)installStatusBarDark:(BOOL)dark {
    gStatusBarDarkUi = dark;
    gStatusBarStyled = YES;
    dispatch_async(dispatch_get_main_queue(), ^{
        UIWindow *keyWindow = nil;
        for (UIScene *scene in [UIApplication sharedApplication].connectedScenes) {
            if (![scene isKindOfClass:[UIWindowScene class]]) {
                continue;
            }
            UIWindowScene *ws = (UIWindowScene *)scene;
            for (UIWindow *w in ws.windows) {
                if (w.isKeyWindow) {
                    keyWindow = w;
                    break;
                }
            }
            if (keyWindow == nil && ws.windows.count > 0) {
                keyWindow = ws.windows.firstObject;
            }
            if (keyWindow != nil) {
                break;
            }
        }
        UIViewController *vc = keyWindow.rootViewController;
        if (vc != nil) {
            Class vcClass = object_getClass(vc);
            SEL sel = @selector(preferredStatusBarStyle);
            if (!class_addMethod(vcClass, sel, (IMP)npgo_preferredStatusBarStyle, "q@:")) {
                Method m = class_getInstanceMethod(vcClass, sel);
                if (m != NULL) {
                    method_setImplementation(m, (IMP)npgo_preferredStatusBarStyle);
                }
            }
            [vc setNeedsStatusBarAppearanceUpdate];
        }
    });
}

@end

void npgo_objc_set_status_bar_dark(bool dark) {
    [NpgoLifecycleHook installStatusBarDark:dark ? YES : NO];
}

int main(int argc, char *argv[]) {
    (void)argc;
    (void)argv;
    @autoreleasepool {
        return npgo_ios_main();
    }
}
