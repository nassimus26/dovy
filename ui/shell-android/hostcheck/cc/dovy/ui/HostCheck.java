// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package cc.dovy.ui;

import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.PrintStream;

/**
 * The shell's JNI path in a real JVM on a Linux host (host-check.sh): the
 * same native methods the activity calls, in the same order, against a
 * Dovy library built for the host and a stand-in libandroid. Prints what it
 * found to the file named by its first argument, a line per check. With
 * {@code selftest} last, it runs the application's own check instead
 * (DOVY_UI_TEST=1, as emulator-check.sh does), sends it to the background
 * and back when it asks, and ends with the code the check exits with.
 */
public final class HostCheck {
    static PrintStream out;
    static int failures;
    static volatile boolean background;

    static void check(String what, boolean ok) {
        out.println((ok ? "ok   " : "FAIL ") + what);
        out.flush();
        if (!ok) failures++;
    }

    static String nodes() {
        return DovyNative.get(0, DovyNative.a11yNodes());
    }

    // A node's line by its label.
    static String[] node(String label) {
        for (String line : nodes().split("\n")) {
            String[] f = line.split("\t", -1);
            if (f.length >= 10 && f[8].equals(label)) return f;
        }
        return null;
    }

    // n beats, each handled with its frame before the next: the library
    // takes one beat at a time and drops the others, so on a loaded
    // machine fixed sleeps alone would leave the checks reading too soon.
    static void beats(int n) throws InterruptedException {
        for (int i = 0; i < n; i++) {
            DovyNative.beat(System.nanoTime());
            // False at once while the loop has not started yet.
            long until = System.nanoTime() + 30_000_000_000L;
            while (!DovyNative.idle(1000)) {
                if (System.nanoTime() > until) {
                    check("the library handled a beat within 30 s", false);
                    break;
                }
                Thread.sleep(10);
            }
            Thread.sleep(16);
        }
    }

    static void touch(int action, int id, float x, float y, long t) {
        DovyNative.buffer.clear();
        DovyNative.buffer.putInt(0, id);
        DovyNative.buffer.putFloat(4, x);
        DovyNative.buffer.putFloat(8, y);
        DovyNative.touch(action, id, 1, t);
    }

    static String text() {
        int n = DovyNative.textState();
        return DovyNative.get(20, n);
    }

    public static void main(String[] args) throws Exception {
        out = new PrintStream(new FileOutputStream(args[0]), true, "UTF-8");
        System.load(args[1]);
        System.load(args[3]);
        boolean self = args.length > 4 && args[4].equals("selftest");
        int n = DovyNative.put("main\n" + args[2] + "\n" + args[2] + "\nDOVY_UI_TEST=" + (self ? "1" : "0"));
        int fd = DovyNative.start(DovyNative.buffer, DovyNative.BUFFER_BYTES, n, "main", args[1]);
        check("start binds the application's library and gives the log pipe (" + fd + ")", fd >= 0);
        // The library's output, through the pipe, into the report.
        Thread copy = new Thread(() -> {
            try (FileInputStream in = new FileInputStream("/proc/self/fd/" + fd)) {
                byte[] b = new byte[4096];
                int k;
                while ((k = in.read(b)) > 0) {
                    if (new String(b, 0, k, "UTF-8").contains("waiting for the background")) {
                        background = true;
                    }
                    synchronized (out) {
                        out.print("log  " + new String(b, 0, k, "UTF-8").replace("\n", "\nlog  ").replaceAll("log  $", ""));
                        out.flush();
                    }
                }
            } catch (Exception e) {
                // The process ends.
            }
        });
        copy.setDaemon(true);
        copy.start();
        Thread main = new Thread(DovyNative::appMain, "dovy-main");
        main.setDaemon(true);
        main.start();
        DovyNative.accessibility(true);
        DovyNative.size(800, 1200, 2f, 1f);
        DovyNative.insets(48, 0, 96, 0, 0, 0, 0, 0, 0);
        Object surface = new Object();
        DovyNative.surface(surface, 800, 1200);
        DovyNative.resume();
        if (self) {
            // The check exits the process when it is done.
            for (int i = 0; i < 3000; i++) {
                beats(1);
                if (background) {
                    background = false;
                    DovyNative.pause();
                    DovyNative.surfaceLost();
                    Thread.sleep(200);
                    DovyNative.resume();
                    DovyNative.surface(surface, 800, 1200);
                }
            }
            check("the application's check ended within 50 s", false);
            System.exit(1);
        }
        beats(30);
        String[] click = node("Click");
        check("the accessibility nodes name the button", click != null && click[1].equals("android.widget.Button"));
        if (click == null) {
            out.println(nodes());
            System.exit(1);
        }
        // A tap in pixels at the button's centre.
        float cx = (Integer.parseInt(click[3]) + Integer.parseInt(click[5])) / 2f;
        float cy = (Integer.parseInt(click[4]) + Integer.parseInt(click[6])) / 2f;
        touch(0, 0, cx, cy, 1000);
        touch(1, 0, cx, cy, 1050);
        beats(5);
        check("a tap through touch() clicked the button", node("Clicked 1 times") != null);
        // The field: tapped, then the keyboard is wanted.
        String[] name = node("Name");
        float fx = (Integer.parseInt(name[3]) + Integer.parseInt(name[5])) / 2f;
        float fy = (Integer.parseInt(name[4]) + Integer.parseInt(name[6])) / 2f;
        touch(0, 0, fx, fy, 2000);
        touch(1, 0, fx, fy, 2050);
        beats(3);
        int flags = DovyNative.beat(System.nanoTime());
        check("the keyboard is wanted once the field has the focus", (flags & 1) != 0);
        // The input method: compose, commit, read back.
        boolean composed = DovyNative.ime(DovyNative.COMPOSE, 2, 0, DovyNative.put("ni"));
        int[] s = new int[4];
        String t = text();
        for (int i = 0; i < 4; i++) s[i] = DovyNative.buffer.getInt(i * 4);
        check("a composition is in the text the input method reads, its region 0-2 (" + t + " " + s[2] + "-" + s[3] + ")",
                composed && t.equals("ni") && s[2] == 0 && s[3] == 2);
        DovyNative.ime(DovyNative.COMMIT, 0, 0, DovyNative.put("你好"));
        t = text();
        check("committed text reaches the field (" + t + ")", t.equals("你好") && DovyNative.buffer.getInt(0) == 2);
        DovyNative.ime(DovyNative.DELETE, 1, 0, 0);
        check("deleteSurroundingText removes before the caret (" + text() + ")", text().equals("你"));
        beats(3);
        String[] field = node("Name");
        check("the field's node has its text", field != null && field[7].equals("你"));
        // TalkBack's click.
        boolean clicked = DovyNative.a11yAction(Integer.parseInt(click[0]), 16, 0);
        beats(3);
        check("an accessibility click reached the button", clicked && node("Clicked 2 times") != null);
        // A key: Backspace from a hardware keyboard.
        check("Back goes to Android, Backspace to the shell", !DovyNative.key(4, 0, 0, true) && DovyNative.key(67, 0, 0, true));
        beats(3);
        check("Backspace edited the field (" + text() + ")", text().isEmpty());
        // The surface goes and comes back; pause and resume.
        DovyNative.pause();
        DovyNative.surfaceLost();
        DovyNative.resume();
        DovyNative.surface(surface, 800, 1200);
        beats(10);
        out.println("done " + failures);
        System.exit(failures == 0 ? 0 : 1);
    }
}
