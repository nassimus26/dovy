// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// A stand-in, written for these tests, for the part of androidx.test's
// monitor that Robolectric calls when it starts an application and drives
// activities (androidx.test is on Google's Maven only); see
// products/ui/shell-android/robolectric/README.md.

package androidx.test.internal.runner.intent;

import android.content.Intent;
import androidx.test.runner.intent.IntentMonitor;

public final class IntentMonitorImpl implements IntentMonitor {
    public void signalIntent(Intent intent) {}
}
