// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// A stand-in, written for these tests, for the part of androidx.test's
// monitor that Robolectric calls when it starts an application and drives
// activities (androidx.test is on Google's Maven only); see
// products/ui/shell-android/robolectric/README.md.

package androidx.test.runner.lifecycle;

public final class ActivityLifecycleMonitorRegistry {
    private static volatile ActivityLifecycleMonitor monitor;

    private ActivityLifecycleMonitorRegistry() {}

    public static void registerInstance(ActivityLifecycleMonitor m) {
        monitor = m;
    }

    public static ActivityLifecycleMonitor getInstance() {
        if (monitor == null) {
            throw new IllegalStateException("no activity lifecycle monitor registered");
        }
        return monitor;
    }
}
