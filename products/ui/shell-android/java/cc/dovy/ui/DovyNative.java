// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package cc.dovy.ui;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;

/**
 * The native methods of the Dovy-UI shell, in its JNI glue libdovyjni.so
 * (products/ui/shell-android/jni/dovyjni.c, which calls src/jni.dovy), and the one
 * buffer they share with it. Every call is made on the main
 * thread, so the buffer needs no lock.
 */
final class DovyNative {
    private DovyNative() {}

    /** The buffer the shell reads touches and text from, and writes text into. */
    static final int BUFFER_BYTES = 1 << 20;
    static final ByteBuffer buffer = ByteBuffer.allocateDirect(BUFFER_BYTES).order(ByteOrder.nativeOrder());

    /** Puts {@code text} at the start of the buffer, then a zero byte; gives its length in bytes. */
    static int put(String text) {
        byte[] b = text.getBytes(StandardCharsets.UTF_8);
        int n = Math.min(b.length, BUFFER_BYTES - 1);
        buffer.clear();
        buffer.put(b, 0, n);
        buffer.put((byte) 0);
        return n;
    }

    /** The UTF-8 text of {@code n} bytes at {@code at} in the buffer. */
    static String get(int at, int n) {
        byte[] b = new byte[Math.max(0, n)];
        for (int i = 0; i < b.length; i++) {
            b[i] = buffer.get(at + i);
        }
        return new String(b, StandardCharsets.UTF_8);
    }

    /** Loads the application's library {@code lib<library>.so} and the shell's JNI glue. */
    static void load(String library) {
        System.loadLibrary(library);
        System.loadLibrary("dovyjni");
    }

    /**
     * Binds the application's library {@code lib<library>.so} (by its
     * {@code path} when it is not loaded yet) and starts the shell.
     */
    static native int start(ByteBuffer buffer, int size, int textLength, String library, String path);
    /** The application's {@code dovy_android_main}: it never returns. */
    static native void appMain();
    static native void surface(Object surface, int width, int height);
    static native void surfaceLost();
    static native void size(int width, int height, float density, float fontScale);
    static native void insets(int bt, int br, int bb, int bl, int ct, int cr, int cb, int cl, int ime);
    static native void touch(int action, int pointerId, int count, long timeMs);
    static native boolean key(int code, int meta, int unicode, boolean down);
    static native int beat(long frameTimeNanos);

    /** Waits until the library handled everything sent before, at most {@code limitMs}; true when it did. */
    static native boolean idle(int limitMs);
    static native void pause();
    static native void resume();
    static native void trim(int level);
    static native boolean ime(int op, int a, int b, int textLength);
    static native int textState();
    static native void accessibility(boolean on);
    static native int a11yNodes();
    static native boolean a11yAction(int id, int action, int textLength);

    // ime's operations.
    static final int COMMIT = 0;
    static final int COMPOSE = 1;
    static final int FINISH = 2;
    static final int DELETE = 3;
    static final int SELECT = 4;
    static final int REGION = 5;
}
