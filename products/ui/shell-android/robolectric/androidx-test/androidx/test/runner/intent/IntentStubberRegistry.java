// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// A stand-in, written for these tests, for the part of androidx.test's
// monitor that Robolectric calls when it starts an application and drives
// activities (androidx.test is on Google's Maven only); see
// products/ui/shell-android/robolectric/README.md.

package androidx.test.runner.intent;

public final class IntentStubberRegistry {
    private static volatile IntentStubber stubber;

    private IntentStubberRegistry() {}

    public static void load(IntentStubber s) {
        stubber = s;
    }

    public static boolean isLoaded() {
        return stubber != null;
    }

    public static IntentStubber getInstance() {
        return stubber;
    }

    public static void reset() {
        stubber = null;
    }
}
