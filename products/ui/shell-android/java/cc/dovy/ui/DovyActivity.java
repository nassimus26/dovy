// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package cc.dovy.ui;

import android.app.Activity;
import android.content.ComponentCallbacks2;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.util.Log;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;

import java.io.BufferedReader;
import java.io.FileInputStream;
import java.io.InputStreamReader;

/**
 * The activity of a Dovy-UI application: one {@link DovyView} edge to edge,
 * and the Dovy library, named by the meta-data {@code cc.dovy.ui.lib} of the
 * activity (default {@code main}), loaded with the shell's JNI glue
 * ({@code libdovyjni.so}) and started once per process. The
 * Dovy window outlives the activity: a new activity (after a configuration
 * change the manifest does not take, or coming back) shows the same window.
 *
 * <p>The window runs (frames, and {@code resume} for the library) while the
 * activity is visible, from {@code onStart} to {@code onStop}, so that it
 * keeps drawing beside another app in split screen, where only one activity
 * is resumed. The keyboard comes back when the window gets the focus back
 * with a field still focused, and memory warnings reach the library.
 */
public class DovyActivity extends Activity {
    static final String TAG = "dovy";
    private static boolean started;
    /** Given each line the library prints, as it reaches the log (the instrumentation's check). */
    static volatile java.util.function.Consumer<String> lineListener;
    // Whether the activity is stopped, for DovyInstrumentation.
    static volatile boolean stopped;
    private DovyView view;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        drawEdgeToEdge();
        startDovy();
        view = new DovyView(this);
        setContentView(view);
        view.requestFocus();
    }

    // Under the status and navigation bars and around the cutout: the safe
    // area comes to Dovy-UI as insets.
    private void drawEdgeToEdge() {
        Window w = getWindow();
        if (Build.VERSION.SDK_INT >= 30) {
            w.setDecorFitsSystemWindows(false);
        } else {
            w.getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                    | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        }
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams p = w.getAttributes();
            p.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            w.setAttributes(p);
        }
        w.setStatusBarColor(0);
        w.setNavigationBarColor(0);
    }

    /** The name of the Dovy library: {@code lib<name>.so}. */
    protected String libraryName() {
        try {
            ActivityInfo info = getPackageManager().getActivityInfo(getComponentName(), PackageManager.GET_META_DATA);
            if (info.metaData != null && info.metaData.getString("cc.dovy.ui.lib") != null) {
                return info.metaData.getString("cc.dovy.ui.lib");
            }
        } catch (PackageManager.NameNotFoundException e) {
            // The default below.
        }
        return "main";
    }

    private void startDovy() {
        if (started) {
            return;
        }
        started = true;
        String lib = libraryName();
        DovyNative.load(lib);
        // Variables for the Dovy program, from the intent: `--es dovy.env "DOVY_UI_TEST=1;DOVY_UI_RENDERER=cpu"`.
        String env = getIntent() == null ? null : getIntent().getStringExtra("dovy.env");
        String text = lib + "\n" + getCacheDir().getAbsolutePath() + "\n" + getFilesDir().getAbsolutePath()
                + "\n" + (env == null ? "" : env.replace('\n', ';'));
        int n = DovyNative.put(text);
        String path = getApplicationInfo().nativeLibraryDir + "/lib" + lib + ".so";
        int out = DovyNative.start(DovyNative.buffer, DovyNative.BUFFER_BYTES, n, lib, path);
        if (out == -2) {
            throw new IllegalStateException("lib" + lib + ".so cannot be used (the log says why): it needs dovy_android_main, the exported function that calls uishellandroid.run, and the shell's dovy_shell_* entry points");
        }
        if (out >= 0) {
            copyToLog(out);
        }
        Thread main = new Thread(DovyNative::appMain, "dovy-main");
        main.setDaemon(true);
        main.start();
    }

    // The library's standard output and error, line by line, into the log.
    private static void copyToLog(int fd) {
        Thread t = new Thread(() -> {
            try (ParcelFileDescriptor p = ParcelFileDescriptor.adoptFd(fd);
                 BufferedReader r = new BufferedReader(new InputStreamReader(new FileInputStream(p.getFileDescriptor())))) {
                String line;
                while ((line = r.readLine()) != null) {
                    Log.i(TAG, line);
                    java.util.function.Consumer<String> listener = lineListener;
                    if (listener != null) {
                        listener.accept(line);
                    }
                }
            } catch (Exception e) {
                Log.w(TAG, "the log pipe closed", e);
            }
        }, "dovy-log");
        t.setDaemon(true);
        t.start();
    }

    @Override
    protected void onStart() {
        super.onStart();
        stopped = false;
        DovyNative.resume();
        view.startBeats();
    }

    @Override
    protected void onStop() {
        view.stopBeats();
        DovyNative.pause();
        super.onStop();
        stopped = true;
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            view.windowFocused();
        }
    }

    @Override
    protected void onDestroy() {
        view.release();
        super.onDestroy();
    }

    @Override
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        DovyNative.trim(level);
    }

    @Override
    public void onLowMemory() {
        super.onLowMemory();
        DovyNative.trim(ComponentCallbacks2.TRIM_MEMORY_COMPLETE);
    }

    @Override
    public void onConfigurationChanged(android.content.res.Configuration c) {
        super.onConfigurationChanged(c);
        view.sendSize();
    }
}
