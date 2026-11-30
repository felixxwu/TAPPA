#import <UIKit/UIKit.h>

int viewer_play(const char *dir);

// winit (inside the Rust library) owns UIApplicationMain, so main just hands it the bundled data folder.
int main(int argc, char *argv[]) {
  @autoreleasepool {
    NSString *data = [NSBundle.mainBundle.resourcePath stringByAppendingPathComponent:@"data"];
    return viewer_play(data.UTF8String);
  }
}
