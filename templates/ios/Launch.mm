#import <UIKit/UIKit.h>

#include <exception>
#include <filesystem>

int zenith_game_main();

@interface ZenithAppDelegate : UIResponder <UIApplicationDelegate>
@end
@implementation ZenithAppDelegate
@end

@interface ZenithSceneDelegate : UIResponder <UIWindowSceneDelegate>
@property(strong, nonatomic) UIWindow* window;
@end

@implementation ZenithSceneDelegate
- (void)scene:(UIScene*)scene willConnectToSession:(UISceneSession*)session
      options:(UISceneConnectionOptions*)options {
    if (![scene isKindOfClass:[UIWindowScene class]]) return;
    self.window = [[UIWindow alloc] initWithWindowScene:(UIWindowScene*)scene];
    self.window.rootViewController = [[UIViewController alloc] init];
    self.window.rootViewController.view.backgroundColor = UIColor.blackColor;
    [self.window makeKeyAndVisible];

    static dispatch_once_t started;
    dispatch_once(&started, ^{
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            @autoreleasepool {
                try {
                    NSString* resources = NSBundle.mainBundle.resourcePath;
                    if (resources) std::filesystem::current_path(resources.fileSystemRepresentation);
                    NSLog(@"Zenith exited with code %d", zenith_game_main());
                } catch (const std::exception& error) {
                    NSLog(@"Zenith failed: %s", error.what());
                } catch (...) {
                    NSLog(@"Zenith failed with an unknown exception.");
                }
            }
        });
    });
}
@end

int main(int argc, char* argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass([ZenithAppDelegate class]));
    }
}
