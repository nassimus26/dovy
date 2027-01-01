// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package cc.dovy.ui;

import android.graphics.Rect;
import android.os.Bundle;
import android.view.View;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeProvider;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * Dovy-UI's elements as virtual views of the {@link DovyView}: TalkBack,
 * Switch Access and the other accessibility services read and act on them.
 * The shell gives the nodes as text, a line each, fields separated by tabs
 * (products/ui/shell-android/src/accessibility.dovy):
 * id, class, flags, left, top, right, bottom, text, label, value.
 */
final class DovyAccessibility extends AccessibilityNodeProvider {
    static final int CLICKABLE = 1, CHECKABLE = 2, CHECKED = 4, ENABLED = 8, FOCUSABLE = 16, FOCUSED = 32,
            EDITABLE = 64, HEADING = 128, ADJUSTABLE = 256, MULTILINE = 512, LONG_CLICKABLE = 1024;

    private final DovyView view;
    private final Map<Integer, String[]> nodes = new HashMap<>();
    private final List<Integer> order = new ArrayList<>();
    private boolean stale = true;
    private int accessibilityFocus = View.NO_ID;

    DovyAccessibility(DovyView view) {
        this.view = view;
    }

    /** The shell's nodes changed: read them again when next asked, and say so. */
    void changed() {
        stale = true;
        view.sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
    }

    private void read() {
        if (!stale) {
            return;
        }
        stale = false;
        nodes.clear();
        order.clear();
        String text = DovyNative.get(0, DovyNative.a11yNodes());
        for (String line : text.split("\n")) {
            String[] f = line.split("\t", -1);
            if (f.length < 10) {
                continue;
            }
            int id = Integer.parseInt(f[0]);
            nodes.put(id, f);
            order.add(id);
        }
    }

    @Override
    public AccessibilityNodeInfo createAccessibilityNodeInfo(int id) {
        read();
        if (id == View.NO_ID) {
            AccessibilityNodeInfo host = AccessibilityNodeInfo.obtain(view);
            view.onInitializeAccessibilityNodeInfo(host);
            // The view takes the keys, its elements are what a person stops
            // at: were it a stop itself, TalkBack would read every text in
            // it as one and go past them afterwards.
            host.setFocusable(false);
            host.setFocused(false);
            host.removeAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_FOCUS);
            host.removeAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLEAR_FOCUS);
            for (int child : order) {
                host.addChild(view, child);
            }
            return host;
        }
        String[] f = nodes.get(id);
        if (f == null) {
            return null;
        }
        AccessibilityNodeInfo n = AccessibilityNodeInfo.obtain(view, id);
        n.setParent(view);
        n.setPackageName(view.getContext().getPackageName());
        n.setClassName(f[1]);
        int flags = Integer.parseInt(f[2]);
        Rect r = new Rect(Integer.parseInt(f[3]), Integer.parseInt(f[4]), Integer.parseInt(f[5]), Integer.parseInt(f[6]));
        n.setBoundsInParent(r);
        int[] at = new int[2];
        view.getLocationOnScreen(at);
        r.offset(at[0], at[1]);
        n.setBoundsInScreen(r);
        n.setVisibleToUser(true);
        n.setEnabled((flags & ENABLED) != 0);
        n.setClickable((flags & CLICKABLE) != 0);
        n.setCheckable((flags & CHECKABLE) != 0);
        n.setChecked((flags & CHECKED) != 0);
        n.setFocusable((flags & FOCUSABLE) != 0);
        n.setFocused((flags & FOCUSED) != 0);
        n.setEditable((flags & EDITABLE) != 0);
        n.setMultiLine((flags & MULTILINE) != 0);
        if (android.os.Build.VERSION.SDK_INT >= 28) {
            n.setHeading((flags & HEADING) != 0);
        }
        if ((flags & EDITABLE) != 0) {
            // The label as the hint: a description would be read in place
            // of what is typed.
            n.setText(f[7]);
            if (android.os.Build.VERSION.SDK_INT >= 26) {
                n.setHintText(f[8]);
            } else {
                n.setContentDescription(f[8]);
            }
            n.addAction(AccessibilityNodeInfo.ACTION_SET_TEXT);
        } else {
            n.setContentDescription(f[8]);
        }
        if (!f[9].isEmpty() && (flags & ADJUSTABLE) != 0) {
            float v = Float.parseFloat(f[9]);
            n.setRangeInfo(AccessibilityNodeInfo.RangeInfo.obtain(AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_FLOAT, Float.NEGATIVE_INFINITY, Float.POSITIVE_INFINITY, v));
            n.addAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD);
            n.addAction(AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD);
        }
        if ((flags & CLICKABLE) != 0 || (flags & EDITABLE) != 0) {
            n.addAction(AccessibilityNodeInfo.ACTION_CLICK);
        }
        if ((flags & LONG_CLICKABLE) != 0) {
            // TalkBack offers it aloud: only where it does something.
            n.setLongClickable(true);
            n.addAction(AccessibilityNodeInfo.ACTION_LONG_CLICK);
        }
        if ((flags & FOCUSABLE) != 0) {
            n.addAction(AccessibilityNodeInfo.ACTION_FOCUS);
        }
        n.setAccessibilityFocused(accessibilityFocus == id);
        n.addAction(accessibilityFocus == id ? AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS : AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS);
        return n;
    }

    @Override
    public boolean performAction(int id, int action, Bundle args) {
        if (id == View.NO_ID) {
            return view.performAccessibilityAction(action, args);
        }
        if (action == AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS) {
            accessibilityFocus = id;
            view.invalidate();
            sendEvent(id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED);
            return true;
        }
        if (action == AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS) {
            if (accessibilityFocus == id) {
                accessibilityFocus = View.NO_ID;
            }
            sendEvent(id, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
            return true;
        }
        String text = "";
        if (action == AccessibilityNodeInfo.ACTION_SET_TEXT && args != null) {
            CharSequence t = args.getCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE);
            text = t == null ? "" : t.toString();
        }
        int n = DovyNative.put(text);
        boolean done = DovyNative.a11yAction(id, action, n);
        if (done && action == AccessibilityNodeInfo.ACTION_CLICK) {
            sendEvent(id, AccessibilityEvent.TYPE_VIEW_CLICKED);
        }
        return done;
    }

    private void sendEvent(int id, int type) {
        AccessibilityEvent e = AccessibilityEvent.obtain(type);
        e.setPackageName(view.getContext().getPackageName());
        e.setSource(view, id);
        if (view.getParent() != null) {
            view.getParent().requestSendAccessibilityEvent(view, e);
        }
    }
}
