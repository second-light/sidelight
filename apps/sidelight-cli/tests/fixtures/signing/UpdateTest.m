// Sidelight's update test app: shows its note (note.txt, changed between builds) and how many times it has opened,
// counted in its own saved data, so an update that kept the data keeps counting.
#import <UIKit/UIKit.h>

@interface Scene : UIResponder <UIWindowSceneDelegate>
@property(nonatomic, strong) UIWindow *window;
@end

@implementation Scene
- (void)scene:(UIScene *)scene willConnectToSession:(UISceneSession *)session options:(UISceneConnectionOptions *)options {
    NSUserDefaults *saved = NSUserDefaults.standardUserDefaults;
    NSInteger opened = [saved integerForKey:@"opened"] + 1;
    [saved setInteger:opened forKey:@"opened"];
    NSString *note = [NSString stringWithContentsOfFile:[NSBundle.mainBundle pathForResource:@"note" ofType:@"txt"]
                                               encoding:NSUTF8StringEncoding error:nil];
    UILabel *label = [UILabel new];
    label.numberOfLines = 0;
    label.textAlignment = NSTextAlignmentCenter;
    label.font = [UIFont systemFontOfSize:28 weight:UIFontWeightSemibold];
    label.text = [NSString stringWithFormat:@"Sidelight update test\n%@\nOpened %ld times", note, (long)opened];
    UIViewController *vc = [UIViewController new];
    vc.view.backgroundColor = UIColor.systemBackgroundColor;
    label.frame = vc.view.bounds;
    label.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight;
    [vc.view addSubview:label];
    self.window = [[UIWindow alloc] initWithWindowScene:(UIWindowScene *)scene];
    self.window.rootViewController = vc;
    [self.window makeKeyAndVisible];
    NSLog(@"UpdateTest: %@, opened %ld times", note, (long)opened);
}
@end

@interface Delegate : UIResponder <UIApplicationDelegate>
@end

@implementation Delegate
@end

int main(int argc, char *argv[]) {
    @autoreleasepool { return UIApplicationMain(argc, argv, nil, NSStringFromClass(Delegate.class)); }
}
