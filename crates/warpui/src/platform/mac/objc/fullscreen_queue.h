// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: MIT AND AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

#import <AppKit/AppKit.h>

// Enforces that multiple windows don't transition to fullscreen at
// the same time.
@interface FullscreenWindowManager : NSObject
// Queues a window to be transitioned to fullscreen. Not thread-safe.
- (void)enqueueWindow:(NSWindow *)window;
@end
