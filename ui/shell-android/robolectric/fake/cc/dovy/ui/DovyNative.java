// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package cc.dovy.ui;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * DovyNative for the Robolectric tests: the same methods as the shell's
 * (java/cc/dovy/ui/DovyNative.java), with no library behind them. Each
 * call is recorded, and a text field kept here answers the input method
 * as the shell's does (src/textinput.dovy): the composition is part of the
 * text, offsets are in UTF-16 units.
 */
final class DovyNative {
    private DovyNative() {}

    static final int BUFFER_BYTES = 1 << 20;
    static final ByteBuffer buffer = ByteBuffer.allocateDirect(BUFFER_BYTES).order(ByteOrder.nativeOrder());

    /** Every call, as {@code name} or {@code name:args}. */
    static final List<String> calls = new ArrayList<>();
    /** Whether a field wants the keyboard, as `beat` reports it. */
    static boolean keyboard;
    static int fieldVersion;
    static int textVersion;
    static boolean multiline;
    static String text = "";
    static int selStart, selEnd;
    static int compStart = -1, compEnd = -1;

    static void reset() {
        calls.clear();
        keyboard = false;
        fieldVersion = 0;
        textVersion = 0;
        multiline = false;
        text = "";
        selStart = selEnd = 0;
        compStart = compEnd = -1;
    }

    static int put(String t) {
        byte[] b = t.getBytes(StandardCharsets.UTF_8);
        int n = Math.min(b.length, BUFFER_BYTES - 1);
        buffer.clear();
        buffer.put(b, 0, n);
        buffer.put((byte) 0);
        return n;
    }

    static String get(int at, int n) {
        byte[] b = new byte[Math.max(0, n)];
        for (int i = 0; i < b.length; i++) {
            b[i] = buffer.get(at + i);
        }
        return new String(b, StandardCharsets.UTF_8);
    }

    static void load(String library) {
        calls.add("load:" + library);
    }

    static int start(ByteBuffer buffer, int size, int textLength, String library, String path) {
        calls.add("start:" + library);
        return -1;
    }

    static void appMain() {}

    static void surface(Object surface, int width, int height) {
        calls.add("surface");
    }

    static void surfaceLost() {
        calls.add("surfaceLost");
    }

    static void size(int width, int height, float density, float fontScale) {
        calls.add("size");
    }

    static void insets(int bt, int br, int bb, int bl, int ct, int cr, int cb, int cl, int ime) {
        calls.add("insets");
    }

    static void touch(int action, int pointerId, int count, long timeMs) {
        calls.add("touch:" + action);
    }

    static boolean key(int code, int meta, int unicode, boolean down) {
        calls.add("key:" + code + (down ? ":down" : ":up"));
        return false;
    }

    static int beat(long frameTimeNanos) {
        calls.add("beat");
        return (keyboard ? 1 : 0) | ((textVersion % 1024) << 1) | ((fieldVersion % 1024) << 11);
    }

    static boolean idle(int limitMs) {
        return true;
    }

    static void pause() {
        calls.add("pause");
    }

    static void resume() {
        calls.add("resume");
    }

    static void trim(int level) {
        calls.add("trim:" + level);
    }

    static void accessibility(boolean on) {
        calls.add("accessibility:" + on);
    }

    static int a11yNodes() {
        return 0;
    }

    static boolean a11yAction(int id, int action, int textLength) {
        return false;
    }

    // ---- The text field ----

    static final int COMMIT = 0;
    static final int COMPOSE = 1;
    static final int FINISH = 2;
    static final int DELETE = 3;
    static final int SELECT = 4;
    static final int REGION = 5;

    private static int clamp(int x) {
        return Math.max(0, Math.min(x, text.length()));
    }

    private static void replace(int a, int b, String with) {
        text = text.substring(0, a) + with + text.substring(b);
    }

    static boolean ime(int op, int a, int b, int textLength) {
        String t = get(0, textLength);
        calls.add("ime:" + op + ":" + a + ":" + b + ":" + t);
        int lo = Math.min(selStart, selEnd), hi = Math.max(selStart, selEnd);
        switch (op) {
            case COMMIT -> {
                int from = compStart >= 0 ? compStart : lo;
                int to = compStart >= 0 ? compEnd : hi;
                replace(from, to, t);
                selStart = selEnd = from + t.length();
                compStart = compEnd = -1;
            }
            case COMPOSE -> {
                int from = compStart >= 0 ? compStart : lo;
                int to = compStart >= 0 ? compEnd : hi;
                replace(from, to, t);
                compStart = from;
                compEnd = from + t.length();
                selStart = selEnd = from + Math.max(0, Math.min(a, t.length()));
            }
            case FINISH -> compStart = compEnd = -1;
            case DELETE -> {
                compStart = compEnd = -1;
                int to = Math.min(text.length(), hi + b);
                int from = Math.max(0, lo - a);
                replace(hi, to, "");
                replace(from, lo, "");
                selStart = from;
                selEnd = from + hi - lo;
            }
            case SELECT -> {
                if (compStart >= 0 && a >= compStart && b <= compEnd) {
                    selStart = selEnd = b;
                } else {
                    compStart = compEnd = -1;
                    selStart = clamp(a);
                    selEnd = clamp(b);
                }
            }
            case REGION -> {
                compStart = clamp(Math.min(a, b));
                compEnd = clamp(Math.max(a, b));
                if (compStart == compEnd) {
                    compStart = compEnd = -1;
                }
            }
            default -> {
                return false;
            }
        }
        textVersion++;
        return true;
    }

    static int textState() {
        byte[] b = text.getBytes(StandardCharsets.UTF_8);
        buffer.clear();
        buffer.putInt(0, selStart);
        buffer.putInt(4, selEnd);
        buffer.putInt(8, compStart);
        buffer.putInt(12, compEnd);
        buffer.putInt(16, multiline ? 1 : 0);
        for (int i = 0; i < b.length; i++) {
            buffer.put(20 + i, b[i]);
        }
        return b.length;
    }
}
