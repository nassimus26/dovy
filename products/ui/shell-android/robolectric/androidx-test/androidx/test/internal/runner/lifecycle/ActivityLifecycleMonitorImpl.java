// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// A stand-in, written for these tests, for the part of androidx.test's
// monitor that Robolectric calls when it starts an application and drives
// activities (androidx.test is on Google's Maven only); see
// products/ui/shell-android/robolectric/README.md.

package androidx.test.internal.runner.lifecycle;

import android.app.Activity;
import androidx.test.runner.lifecycle.ActivityLifecycleCallback;
import androidx.test.runner.lifecycle.ActivityLifecycleMonitor;
import androidx.test.runner.lifecycle.Stage;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Map;
import java.util.WeakHashMap;

public final class ActivityLifecycleMonitorImpl implements ActivityLifecycleMonitor {
    private final List<ActivityLifecycleCallback> callbacks = new ArrayList<>();
    private final Map<Activity, Stage> stages = new WeakHashMap<>();

    @Override
    public synchronized void addLifecycleCallback(ActivityLifecycleCallback callback) {
        callbacks.add(callback);
    }

    @Override
    public synchronized void removeLifecycleCallback(ActivityLifecycleCallback callback) {
        callbacks.remove(callback);
    }

    @Override
    public synchronized Stage getLifecycleStageOf(Activity activity) {
        Stage s = stages.get(activity);
        if (s == null) {
            throw new IllegalArgumentException("unknown activity: " + activity);
        }
        return s;
    }

    @Override
    public synchronized Collection<Activity> getActivitiesInStage(Stage stage) {
        List<Activity> out = new ArrayList<>();
        for (Map.Entry<Activity, Stage> e : stages.entrySet()) {
            if (e.getValue() == stage) {
                out.add(e.getKey());
            }
        }
        return out;
    }

    public void signalLifecycleChange(Stage stage, Activity activity) {
        List<ActivityLifecycleCallback> now;
        synchronized (this) {
            stages.put(activity, stage);
            now = new ArrayList<>(callbacks);
        }
        for (ActivityLifecycleCallback c : now) {
            c.onActivityLifecycleChanged(activity, stage);
        }
    }
}
