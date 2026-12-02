#import <UIKit/UIKit.h>
#import <objc/runtime.h>

int viewer_play(const char *dir);

// iOS 27 kills apps that don't use the scene lifecycle, but winit 0.30 makes plain screen-wide windows.
// So Info.plist declares this scene delegate, and every window winit shows gets moved into the scene.
static UIWindowScene *scene;
static NSMutableArray<UIWindow *> *waiting;

@interface ViewerSceneDelegate : UIResponder <UIWindowSceneDelegate>
@end

@implementation ViewerSceneDelegate
- (void)scene:(UIScene *)s willConnectToSession:(UISceneSession *)session options:(UISceneConnectionOptions *)options {
  scene = (UIWindowScene *)s;
  for (UIWindow *w in waiting) [w makeKeyAndVisible];
  [waiting removeAllObjects];
}
@end

@implementation UIWindow (ViewerScene)
+ (void)load {
  waiting = [NSMutableArray array];
  method_exchangeImplementations(class_getInstanceMethod(self, @selector(makeKeyAndVisible)),
                                 class_getInstanceMethod(self, @selector(viewer_makeKeyAndVisible)));
}
- (void)viewer_makeKeyAndVisible {
  if (!scene) { [waiting addObject:self]; return; }
  if (!self.windowScene) self.windowScene = scene;
  [self viewer_makeKeyAndVisible];
}
@end

// winit (inside the Rust library) owns UIApplicationMain, so main just hands it the bundled data folder.
int main(int argc, char *argv[]) {
  @autoreleasepool {
    NSString *data = [NSBundle.mainBundle.resourcePath stringByAppendingPathComponent:@"data"];
    return viewer_play(data.UTF8String);
  }
}
