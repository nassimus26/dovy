// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package cc.dovy.ui;

import android.content.Context;
import android.graphics.Insets;
import android.os.Build;
import android.view.Choreographer;
import android.view.DisplayCutout;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.WindowInsets;
import android.view.accessibility.AccessibilityManager;
import android.view.accessibility.AccessibilityNodeProvider;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

/**
 * The view Dovy-UI draws into: its surface goes to the shell (Vulkan, or the
 * CPU through ANativeWindow), and so do its touches, keys, insets, the input
 * method's edits and the accessibility services' questions. Choreographer's
 * beat drives the frames, and with each beat the view learns whether the
 * keyboard is wanted and whether the text or the accessibility nodes changed.
 */
final class DovyView extends SurfaceView implements SurfaceHolder.Callback, Choreographer.FrameCallback {
    private boolean beating;
    private boolean keyboardShown;
    private int textVersion = -1;
    private int fieldVersion = -1;
    private int a11yVersion = -1;
    private DovyAccessibility a11y;
    private final InputMethodManager imm;
    private final AccessibilityManager am;
    private final AccessibilityManager.AccessibilityStateChangeListener a11yListener = on -> DovyNative.accessibility(on);
    /** The input method's request to hear of every change of the text, or -1. */
    int extractToken = -1;
    private DovyInputConnection connection;

    DovyView(Context context) {
        super(context);
        getHolder().addCallback(this);
        setFocusable(true);
        setFocusableInTouchMode(true);
        imm = (InputMethodManager) context.getSystemService(Context.INPUT_METHOD_SERVICE);
        am = (AccessibilityManager) context.getSystemService(Context.ACCESSIBILITY_SERVICE);
        am.addAccessibilityStateChangeListener(a11yListener);
        DovyNative.accessibility(am.isEnabled());
        setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
    }

    // ---- The activity's lifecycle ----

    /** The activity is going: it no longer hears accessibility's changes. */
    void release() {
        stopBeats();
        am.removeAccessibilityStateChangeListener(a11yListener);
    }

    /** The window has the focus back: a focused field gets its keyboard again. */
    void windowFocused() {
        if (keyboardShown) {
            post(() -> {
                requestFocus();
                imm.showSoftInput(this, 0);
            });
        }
    }

    boolean keyboardShown() {
        return keyboardShown;
    }

    // ---- The surface ----

    @Override
    public void surfaceCreated(SurfaceHolder holder) {}

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        sendSize();
        DovyNative.surface(holder.getSurface(), width, height);
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        // Returns once the shell let go of the surface.
        DovyNative.surfaceLost();
    }

    void sendSize() {
        float density = getResources().getDisplayMetrics().density;
        float font = getResources().getConfiguration().fontScale;
        if (getWidth() > 0 && getHeight() > 0) {
            DovyNative.size(getWidth(), getHeight(), density, font);
        }
    }

    @Override
    protected void onSizeChanged(int w, int h, int oldw, int oldh) {
        super.onSizeChanged(w, h, oldw, oldh);
        sendSize();
    }

    // ---- Insets: the bars, the cutout and the keyboard ----

    @Override
    public WindowInsets onApplyWindowInsets(WindowInsets in) {
        if (Build.VERSION.SDK_INT >= 30) {
            Insets bars = in.getInsets(WindowInsets.Type.systemBars());
            Insets cut = in.getInsets(WindowInsets.Type.displayCutout());
            Insets ime = in.getInsets(WindowInsets.Type.ime());
            DovyNative.insets(bars.top, bars.right, bars.bottom, bars.left, cut.top, cut.right, cut.bottom, cut.left, ime.bottom);
        } else {
            int ct = 0, cr = 0, cb = 0, cl = 0;
            if (Build.VERSION.SDK_INT >= 28) {
                DisplayCutout c = in.getDisplayCutout();
                if (c != null) {
                    ct = c.getSafeInsetTop();
                    cr = c.getSafeInsetRight();
                    cb = c.getSafeInsetBottom();
                    cl = c.getSafeInsetLeft();
                }
            }
            // Before Android 11 the window is resized for the keyboard.
            DovyNative.insets(in.getStableInsetTop(), in.getStableInsetRight(), in.getStableInsetBottom(),
                    in.getStableInsetLeft(), ct, cr, cb, cl, 0);
        }
        return in;
    }

    // ---- Frames ----

    void startBeats() {
        if (!beating) {
            beating = true;
            Choreographer.getInstance().postFrameCallback(this);
        }
    }

    void stopBeats() {
        beating = false;
        Choreographer.getInstance().removeFrameCallback(this);
    }

    @Override
    public void doFrame(long frameTimeNanos) {
        if (!beating) {
            return;
        }
        int flags = DovyNative.beat(frameTimeNanos);
        follow(flags);
        Choreographer.getInstance().postFrameCallback(this);
    }

    // The keyboard follows the focus; the input method hears of changes it
    // did not make; accessibility services hear the nodes changed.
    private void follow(int flags) {
        boolean wanted = (flags & 1) != 0;
        int text = (flags >> 1) & 1023;
        int field = (flags >> 11) & 1023;
        int nodes = (flags >> 21) & 1023;
        if (field != fieldVersion) {
            fieldVersion = field;
            textVersion = text;
            extractToken = -1;
            imm.restartInput(this);
        } else if (text != textVersion) {
            textVersion = text;
            DovyNative.textState();
            int s = DovyNative.buffer.getInt(0);
            int e = DovyNative.buffer.getInt(4);
            int cs = DovyNative.buffer.getInt(8);
            int ce = DovyNative.buffer.getInt(12);
            imm.updateSelection(this, s, e, cs, ce);
            if (extractToken >= 0 && connection != null) {
                imm.updateExtractedText(this, extractToken, connection.extracted());
            }
        }
        if (wanted != keyboardShown) {
            keyboardShown = wanted;
            if (wanted) {
                requestFocus();
                imm.restartInput(this);
                imm.showSoftInput(this, 0);
            } else {
                imm.hideSoftInputFromWindow(getWindowToken(), 0);
            }
        }
        if (nodes != a11yVersion) {
            a11yVersion = nodes;
            if (a11y != null) {
                a11y.changed();
            }
        }
    }

    // ---- Touches and keys ----

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        int n = Math.min(e.getPointerCount(), 32);
        DovyNative.buffer.clear();
        for (int i = 0; i < n; i++) {
            DovyNative.buffer.putInt(i * 12, e.getPointerId(i));
            DovyNative.buffer.putFloat(i * 12 + 4, e.getX(i));
            DovyNative.buffer.putFloat(i * 12 + 8, e.getY(i));
        }
        DovyNative.touch(e.getActionMasked(), e.getPointerId(e.getActionIndex()), n, e.getEventTime());
        if (e.getActionMasked() == MotionEvent.ACTION_DOWN) {
            requestFocus();
        }
        return true;
    }

    @Override
    public boolean onKeyDown(int code, KeyEvent e) {
        if (DovyNative.key(code, e.getMetaState(), e.getUnicodeChar(), true)) {
            return true;
        }
        return super.onKeyDown(code, e);
    }

    @Override
    public boolean onKeyUp(int code, KeyEvent e) {
        if (DovyNative.key(code, e.getMetaState(), e.getUnicodeChar(), false)) {
            return true;
        }
        return super.onKeyUp(code, e);
    }

    // ---- The input method ----

    @Override
    public boolean onCheckIsTextEditor() {
        return keyboardShown;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo out) {
        int n = DovyNative.textState();
        boolean multiline = DovyNative.buffer.getInt(16) != 0;
        out.inputType = EditorInfo.TYPE_CLASS_TEXT | EditorInfo.TYPE_TEXT_FLAG_AUTO_CORRECT
                | (multiline ? EditorInfo.TYPE_TEXT_FLAG_MULTI_LINE : 0);
        out.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | (multiline ? EditorInfo.IME_ACTION_NONE : EditorInfo.IME_ACTION_DONE);
        out.initialSelStart = DovyNative.buffer.getInt(0);
        out.initialSelEnd = DovyNative.buffer.getInt(4);
        String text = DovyNative.get(20, n);
        int caret = Math.max(0, Math.min(out.initialSelStart, text.length()));
        out.initialCapsMode = android.text.TextUtils.getCapsMode(text, caret, out.inputType);
        connection = new DovyInputConnection(this);
        return connection;
    }

    // ---- Accessibility ----

    @Override
    public AccessibilityNodeProvider getAccessibilityNodeProvider() {
        if (a11y == null) {
            a11y = new DovyAccessibility(this);
        }
        return a11y;
    }
}
