// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package cc.dovy.ui;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Intent;
import android.os.Bundle;
import android.os.SystemClock;

/**
 * Runs the application's own check on a device or an emulator, the way
 * {@code emulator-check.sh} does without it, through the instrumentation
 * every Dovy-UI application carries:
 *
 * <pre>adb shell am instrument -w [-e renderer cpu] [-e timeout 120] &lt;package&gt;/cc.dovy.ui.DovyInstrumentation</pre>
 *
 * It starts the activity ({@code -e activity} names a subclass) with
 * {@code DOVY_UI_TEST=1}, sends the application to the background and back
 * when the check prints "dovy-ui-test: waiting for the background", and
 * finishes when it prints "dovy-ui-test: passed" or "failed", or after the
 * timeout: the result's code is {@link Activity#RESULT_OK} only when it
 * passed, its {@code dovy-ui-test} entry says {@code passed}, {@code failed}
 * or {@code timeout}, and its text holds the check's lines. It runs in the
 * application's process, so it reads those lines as the activity copies
 * them into the log, before the check ends the process.
 */
public class DovyInstrumentation extends Instrumentation {
    private static final String WAITING = "dovy-ui-test: waiting for the background";
    private final Object lock = new Object();
    private final StringBuilder lines = new StringBuilder();
    private Bundle args = new Bundle();
    private boolean wantsBackground;
    private String verdict;

    @Override
    public void onCreate(Bundle arguments) {
        super.onCreate(arguments);
        if (arguments != null) {
            args = arguments;
        }
        start();
    }

    @Override
    public void onStart() {
        super.onStart();
        DovyActivity.lineListener = this::line;
        String env = "DOVY_UI_TEST=1";
        String renderer = args.getString("renderer");
        if (renderer != null && !renderer.isEmpty()) {
            env += ";DOVY_UI_RENDERER=" + renderer;
        }
        String activity = args.getString("activity", DovyActivity.class.getName());
        String app = getTargetContext().getPackageName();
        Intent intent = new Intent(Intent.ACTION_MAIN).setClassName(app, activity).putExtra("dovy.env", env);
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        getTargetContext().startActivity(intent);
        long seconds = 120;
        try {
            seconds = Long.parseLong(args.getString("timeout", "120"));
        } catch (NumberFormatException e) {
            // 120 seconds.
        }
        long end = SystemClock.uptimeMillis() + seconds * 1000;
        boolean sent = false;
        while (true) {
            boolean background;
            synchronized (lock) {
                long left = end - SystemClock.uptimeMillis();
                if (verdict != null || left <= 0) {
                    break;
                }
                if (!wantsBackground || sent) {
                    try {
                        lock.wait(Math.min(left, 500));
                    } catch (InterruptedException e) {
                        break;
                    }
                }
                background = wantsBackground && !sent;
            }
            if (background) {
                sent = true;
                sendToBackgroundAndBack(app, activity);
            }
        }
        DovyActivity.lineListener = null;
        Bundle out = new Bundle();
        String result;
        String text;
        synchronized (lock) {
            result = verdict == null ? "timeout" : verdict;
            text = lines + (verdict == null ? "dovy-ui-test: no result after " + seconds + " s\n" : "");
        }
        out.putString("dovy-ui-test", result);
        out.putString(Instrumentation.REPORT_KEY_STREAMRESULT, text);
        finish("passed".equals(result) ? Activity.RESULT_OK : Activity.RESULT_CANCELED, out);
    }

    // The home screen comes forward, then the application again: its
    // activity is paused and stopped, its surface lost, then given back.
    private void sendToBackgroundAndBack(String app, String activity) {
        Intent home = new Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME);
        home.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        getTargetContext().startActivity(home);
        // Only once the activity is stopped, which a slow device does
        // seconds later: called back before, it was never paused.
        for (int i = 0; i < 300 && !DovyActivity.stopped; i++) {
            SystemClock.sleep(100);
        }
        Intent back = new Intent(Intent.ACTION_MAIN).setClassName(app, activity);
        back.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_REORDER_TO_FRONT);
        getTargetContext().startActivity(back);
    }

    // A line the application printed.
    private void line(String line) {
        if (!line.contains("dovy-ui-test")) {
            return;
        }
        synchronized (lock) {
            lines.append(line).append('\n');
            if (line.contains(WAITING)) {
                wantsBackground = true;
            } else if (line.contains("dovy-ui-test: passed")) {
                verdict = "passed";
            } else if (line.contains("dovy-ui-test: failed")) {
                verdict = "failed";
            }
            lock.notifyAll();
        }
    }
}
