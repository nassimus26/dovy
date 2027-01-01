// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// A stand-in, written for these tests, for the part of androidx.test's
// monitor that Robolectric calls when it starts an application and drives
// activities (androidx.test is on Google's Maven only); see
// products/ui/shell-android/robolectric/README.md.

package androidx.test.runner.intent;

public final class IntentMonitorRegistry {
    private static volatile IntentMonitor monitor;

    private IntentMonitorRegistry() {}

    public static void registerInstance(IntentMonitor m) {
        monitor = m;
    }

    public static IntentMonitor getInstance() {
        return monitor;
    }
}
