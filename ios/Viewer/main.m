#import <UIKit/UIKit.h>

int viewer_run_replay(const char *dir);

@interface AppDelegate : UIResponder <UIApplicationDelegate>
@property(strong, nonatomic) UIWindow *window;
@end

@implementation AppDelegate
- (BOOL)application:(UIApplication *)app didFinishLaunchingWithOptions:(NSDictionary *)options {
  self.window = [[UIWindow alloc] initWithFrame:UIScreen.mainScreen.bounds];
  self.window.rootViewController = [UIViewController new];
  UILabel *label = [[UILabel alloc] initWithFrame:self.window.bounds];
  label.textAlignment = NSTextAlignmentCenter;
  label.text = @"replay running";
  [self.window.rootViewController.view addSubview:label];
  [self.window makeKeyAndVisible];
  NSString *docs = NSSearchPathForDirectoriesInDomains(NSDocumentDirectory, NSUserDomainMask, YES).firstObject;
  dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
    int rc = viewer_run_replay(docs.UTF8String);
    dispatch_async(dispatch_get_main_queue(), ^{ label.text = rc == 0 ? @"replay done: Documents/report.json" : @"replay failed"; });
  });
  return YES;
}
@end

int main(int argc, char *argv[]) {
  @autoreleasepool { return UIApplicationMain(argc, argv, nil, NSStringFromClass([AppDelegate class])); }
}
