// Runs Sparkle for the update service.
//
// Sparkle is loaded at run time from the bundle's Frameworks folder, so a
// build without it (a development run) has no updater. The updater starts
// on the first configure, so a process that never configures it leaves
// Sparkle and its user defaults untouched. The feed and the release channel
// come from here, never from user defaults.

#import <Foundation/Foundation.h>
#include <stdbool.h>
#include <string.h>

static NSString *const GitLamaFeedURL = @"https://devmil.de/gitlama/appcast.xml";
static const NSTimeInterval GitLamaCheckInterval = 24 * 60 * 60;

/// Informal declarations for the Sparkle classes loaded dynamically from the
/// bundle, so ARC manages `alloc`/`init` and `NSError **` without raw
/// `objc_msgSend` casts.
@interface NSObject (GitLamaSparkleBridge)
- (instancetype)initWithHostBundle:(NSBundle *)hostBundle delegate:(id)delegate;
- (instancetype)initWithHostBundle:(NSBundle *)hostBundle
                 applicationBundle:(NSBundle *)applicationBundle
                        userDriver:(id)userDriver
                          delegate:(id)delegate;
- (NSURL *)clearFeedURLFromUserDefaults;
- (BOOL)startUpdater:(NSError **)error;
- (void)setUpdateCheckInterval:(NSTimeInterval)interval;
- (void)resetUpdateCycleAfterShortDelay;
- (void)checkForUpdates;
@end

@interface GitLamaUpdateDelegate : NSObject
@property(nonatomic, copy) NSSet<NSString *> *allowedChannels;
@end

@implementation GitLamaUpdateDelegate
- (NSSet<NSString *> *)allowedChannelsForUpdater:(id)updater {
    return self.allowedChannels ?: [NSSet set];
}
- (NSString *)feedURLStringForUpdater:(id)updater {
    return GitLamaFeedURL;
}
@end

static GitLamaUpdateDelegate *gitlama_delegate;
static id gitlama_driver;
static id gitlama_updater;

/// Loads Sparkle.framework from the application bundle once.
static bool gitlama_sparkle_load(void) {
    if (NSClassFromString(@"SPUUpdater") != nil) {
        return true;
    }
    NSString *frameworks = [[NSBundle mainBundle] privateFrameworksPath];
    if (frameworks == nil) {
        return false;
    }
    NSBundle *sparkle = [NSBundle bundleWithPath:[frameworks stringByAppendingPathComponent:@"Sparkle.framework"]];
    return sparkle != nil && [sparkle load] && NSClassFromString(@"SPUUpdater") != nil;
}

bool gitlama_sparkle_loaded(void) {
    @autoreleasepool {
        return gitlama_sparkle_load();
    }
}

/// The started updater, made on first use.
static id gitlama_started_updater(void) {
    if (gitlama_updater != nil) {
        return gitlama_updater;
    }
    if (!gitlama_sparkle_load()) {
        return nil;
    }
    Class driverClass = NSClassFromString(@"SPUStandardUserDriver");
    Class updaterClass = NSClassFromString(@"SPUUpdater");
    if (driverClass == nil || updaterClass == nil) {
        return nil;
    }
    NSBundle *bundle = [NSBundle mainBundle];
    if (gitlama_delegate == nil) {
        gitlama_delegate = [GitLamaUpdateDelegate new];
    }
    id driver = [[driverClass alloc] initWithHostBundle:bundle delegate:nil];
    id candidate = [[updaterClass alloc] initWithHostBundle:bundle
                                          applicationBundle:bundle
                                                 userDriver:driver
                                                   delegate:gitlama_delegate];
    if (candidate == nil) {
        return nil;
    }
    // The feed comes from the delegate; drop any value a user default holds.
    if ([candidate respondsToSelector:@selector(clearFeedURLFromUserDefaults)]) {
        [candidate clearFeedURLFromUserDefaults];
    }
    NSError *error = nil;
    BOOL started = [candidate startUpdater:&error];
    if (!started) {
        return nil;
    }
    gitlama_driver = driver;
    gitlama_updater = candidate;
    return candidate;
}

bool gitlama_sparkle_configure(const char *channel) {
    @autoreleasepool {
        if (channel == NULL || (strcmp(channel, "stable") != 0 && strcmp(channel, "beta") != 0)) {
            return false;
        }
        NSSet<NSString *> *allowed = strcmp(channel, "beta") == 0
            ? [NSSet setWithObject:@"beta"]
            : [NSSet set];
        if (gitlama_delegate == nil) {
            gitlama_delegate = [GitLamaUpdateDelegate new];
        }
        BOOL wasStarted = (gitlama_updater != nil);
        BOOL channelChanged = gitlama_delegate.allowedChannels == nil
            || ![gitlama_delegate.allowedChannels isEqualToSet:allowed];
        gitlama_delegate.allowedChannels = allowed;
        id updater = gitlama_started_updater();
        if (updater == nil) {
            return false;
        }
        if (!wasStarted) {
            [updater setUpdateCheckInterval:GitLamaCheckInterval];
        } else if (channelChanged) {
            // Delay the background cycle reset so an immediate manual check
            // does not collide with Sparkle's asynchronous probe (`sessionInProgress`).
            [updater resetUpdateCycleAfterShortDelay];
        }
        return true;
    }
}

bool gitlama_sparkle_check(void) {
    @autoreleasepool {
        if (gitlama_updater == nil) {
            return false;
        }
        [gitlama_updater checkForUpdates];
        return true;
    }
}
