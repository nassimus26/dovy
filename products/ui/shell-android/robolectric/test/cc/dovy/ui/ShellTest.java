// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package cc.dovy.ui;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.robolectric.Shadows.shadowOf;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ComponentCallbacks2;
import android.content.Context;
import android.os.Looper;
import android.text.TextUtils;
import android.view.ViewGroup;
import android.view.accessibility.AccessibilityManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

import java.lang.reflect.Field;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;

import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.annotation.Config;
import org.robolectric.annotation.GraphicsMode;
import org.robolectric.annotation.SQLiteMode;
import org.robolectric.shadows.ShadowChoreographer;

/**
 * DovyActivity's lifecycle and DovyInputConnection, under Robolectric with
 * the stand-in DovyNative of fake/.
 */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 36)
@GraphicsMode(GraphicsMode.Mode.LEGACY)
@SQLiteMode(SQLiteMode.Mode.LEGACY)
public class ShellTest {
    @Before
    public void fresh() throws Exception {
        DovyNative.reset();
        // A frame only when the looper's clock moves (frames): the view's
        // frame posting the next one cannot keep idling from ending.
        ShadowChoreographer.setPaused(true);
        ShadowChoreographer.setFrameDelay(Duration.ofMillis(16));
        // The library starts once per process; each test is a process here.
        Field started = DovyActivity.class.getDeclaredField("started");
        started.setAccessible(true);
        started.setBoolean(null, false);
    }

    private static DovyView viewOf(DovyActivity a) {
        ViewGroup content = a.findViewById(android.R.id.content);
        return (DovyView) content.getChildAt(0);
    }

    /** Lets three frames' time pass on the main looper: layout, the view's frames, what they post. */
    private static void frames(DovyView v) {
        for (int i = 0; i < 3; i++) {
            shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(16));
        }
    }

    /** The calls since `mark`, without frames. */
    private static List<String> since(int mark) {
        List<String> out = new ArrayList<>();
        for (String c : DovyNative.calls.subList(mark, DovyNative.calls.size())) {
            if (!c.equals("beat")) {
                out.add(c);
            }
        }
        return out;
    }

    @Test
    public void theLibraryStartsOnceAndRunsWhileTheActivityIsVisible() {
        ActivityController<DovyActivity> c = Robolectric.buildActivity(DovyActivity.class).create();
        assertTrue(DovyNative.calls.contains("load:main"));
        assertTrue(DovyNative.calls.contains("start:main"));
        int mark = DovyNative.calls.size();
        c.start();
        assertEquals(List.of("resume"), since(mark));
        mark = DovyNative.calls.size();
        c.resume();
        DovyView v = viewOf(c.get());
        frames(v);
        assertTrue("frames run while visible", DovyNative.calls.subList(mark, DovyNative.calls.size()).contains("beat"));
        // Paused but still visible (split screen): it keeps running.
        mark = DovyNative.calls.size();
        c.pause();
        frames(v);
        assertFalse(since(mark).contains("pause"));
        assertTrue(DovyNative.calls.subList(mark, DovyNative.calls.size()).contains("beat"));
        mark = DovyNative.calls.size();
        c.stop();
        assertEquals(List.of("pause"), since(mark));
        mark = DovyNative.calls.size();
        frames(v);
        assertFalse("no frames once stopped", DovyNative.calls.subList(mark, DovyNative.calls.size()).contains("beat"));
        c.start();
        assertEquals("resume", DovyNative.calls.get(DovyNative.calls.size() - 1));

        // A new activity (after a configuration change it does not take)
        // shows the same window: the library is not started again.
        mark = DovyNative.calls.size();
        Robolectric.buildActivity(DovyActivity.class).create().start();
        assertFalse(since(mark).contains("load:main"));
        assertFalse(since(mark).contains("start:main"));
    }

    @Test
    public void memoryWarningsReachTheLibrary() {
        DovyActivity a = Robolectric.buildActivity(DovyActivity.class).setup().get();
        a.onTrimMemory(ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN);
        a.onLowMemory();
        assertTrue(DovyNative.calls.contains("trim:" + ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN));
        assertTrue(DovyNative.calls.contains("trim:" + ComponentCallbacks2.TRIM_MEMORY_COMPLETE));
    }

    @Test
    public void aDestroyedActivityNoLongerHearsAccessibility() {
        ActivityController<DovyActivity> c = Robolectric.buildActivity(DovyActivity.class).setup();
        AccessibilityManager am = (AccessibilityManager) c.get().getSystemService(Context.ACCESSIBILITY_SERVICE);
        shadowOf(am).setEnabled(true);
        assertTrue(DovyNative.calls.contains("accessibility:true"));
        c.pause().stop().destroy();
        int mark = DovyNative.calls.size();
        shadowOf(am).setEnabled(false);
        assertFalse(since(mark).contains("accessibility:false"));
    }

    @Test
    public void theKeyboardFollowsTheFocusAndComesBackWithTheWindowFocus() {
        DovyActivity a = Robolectric.buildActivity(DovyActivity.class).setup().get();
        DovyView v = viewOf(a);
        InputMethodManager imm = (InputMethodManager) a.getSystemService(Context.INPUT_METHOD_SERVICE);
        DovyNative.keyboard = true;
        frames(v);
        assertTrue(v.keyboardShown());
        assertTrue(shadowOf(imm).isSoftInputVisible());
        // The system took it away (another window had the focus).
        imm.hideSoftInputFromWindow(v.getWindowToken(), 0);
        assertFalse(shadowOf(imm).isSoftInputVisible());
        a.onWindowFocusChanged(true);
        frames(v);
        assertTrue(shadowOf(imm).isSoftInputVisible());
        // No field: it goes, and the window focus does not bring it back.
        DovyNative.keyboard = false;
        frames(v);
        assertFalse(shadowOf(imm).isSoftInputVisible());
        a.onWindowFocusChanged(true);
        frames(v);
        assertFalse(shadowOf(imm).isSoftInputVisible());
    }

    private static InputConnection connect(DovyActivity a, EditorInfo info) {
        return viewOf(a).onCreateInputConnection(info);
    }

    @Test
    public void theEditorInfoDescribesTheField() {
        DovyActivity a = Robolectric.buildActivity(DovyActivity.class).setup().get();
        DovyNative.text = "one\ntwo";
        DovyNative.selStart = DovyNative.selEnd = 3;
        DovyNative.multiline = true;
        EditorInfo info = new EditorInfo();
        connect(a, info);
        assertEquals(3, info.initialSelStart);
        assertTrue((info.inputType & EditorInfo.TYPE_TEXT_FLAG_MULTI_LINE) != 0);
        assertEquals(EditorInfo.IME_ACTION_NONE, info.imeOptions & EditorInfo.IME_MASK_ACTION);
        DovyNative.multiline = false;
        connect(a, info);
        assertEquals(EditorInfo.IME_ACTION_DONE, info.imeOptions & EditorInfo.IME_MASK_ACTION);
    }

    @Test
    public void commitTextPutsTheCaretWhereTheInputMethodSays() {
        DovyActivity a = Robolectric.buildActivity(DovyActivity.class).setup().get();
        DovyNative.text = "hello";
        DovyNative.selStart = DovyNative.selEnd = 5;
        InputConnection ic = connect(a, new EditorInfo());
        assertTrue(ic.commitText(" world", 1));
        assertEquals("hello world", DovyNative.text);
        assertEquals(11, DovyNative.selStart);
        // Before the committed text: 0 is its start, -1 one unit before.
        ic.commitText("!", 0);
        assertEquals("hello world!", DovyNative.text);
        assertEquals(11, DovyNative.selStart);
        ic.commitText("?", -1);
        assertEquals("hello world?!", DovyNative.text);
        assertEquals(10, DovyNative.selStart);
        // After it: 2 is one unit past its end.
        ic.setSelection(0, 0);
        ic.commitText(">", 2);
        assertEquals(">hello world?!", DovyNative.text);
        assertEquals(2, DovyNative.selStart);
        // A composition is replaced by the commit.
        ic.setSelection(DovyNative.text.length(), DovyNative.text.length());
        ic.setComposingText("wor", 1);
        assertEquals(">hello world?!wor", DovyNative.text);
        ic.commitText("word", 1);
        assertEquals(">hello world?!word", DovyNative.text);
        assertEquals(-1, DovyNative.compStart);
        assertEquals(DovyNative.text.length(), DovyNative.selStart);
    }

    @Test
    public void aSuggestionTakesThePlaceOfTheWordTyped() {
        DovyActivity a = Robolectric.buildActivity(DovyActivity.class).setup().get();
        InputConnection ic = connect(a, new EditorInfo());
        // What Android 15's keyboard sends for a word of its strip.
        ic.setComposingText("teh", 1);
        assertTrue(ic.replaceText(0, 3, "the ", 1, null));
        assertEquals("the ", DovyNative.text);
        assertEquals(4, DovyNative.selStart);
        assertEquals(-1, DovyNative.compStart);
        // A word further back, the range past the end kept inside the text.
        ic.commitText("cat", 1);
        assertTrue(ic.replaceText(0, 3, "a", 1, null));
        assertEquals("a cat", DovyNative.text);
        assertEquals(1, DovyNative.selStart);
        assertTrue(ic.replaceText(2, 99, "dog", 1, null));
        assertEquals("a dog", DovyNative.text);
    }

    @Test
    public void textAroundTheCaretAndCapitalsComeFromTheField() {
        DovyActivity a = Robolectric.buildActivity(DovyActivity.class).setup().get();
        DovyNative.text = "Done. next";
        DovyNative.selStart = DovyNative.selEnd = 6;
        InputConnection ic = connect(a, new EditorInfo());
        assertEquals("Done. ", ic.getTextBeforeCursor(10, 0).toString());
        assertEquals("next", ic.getTextAfterCursor(10, 0).toString());
        assertNull(ic.getSelectedText(0));
        assertTrue(ic.getCursorCapsMode(TextUtils.CAP_MODE_SENTENCES) != 0);
        ic.setSelection(8, 8);
        assertEquals(0, ic.getCursorCapsMode(TextUtils.CAP_MODE_SENTENCES));
        ic.setSelection(6, 10);
        assertEquals("next", ic.getSelectedText(0).toString());
    }

    @Test
    public void deletingCodePointsTakesWholeCharacters() {
        DovyActivity a = Robolectric.buildActivity(DovyActivity.class).setup().get();
        DovyNative.text = "a\uD83D\uDE00b\uD83D\uDE00c";
        DovyNative.selStart = DovyNative.selEnd = 3;
        InputConnection ic = connect(a, new EditorInfo());
        assertTrue(ic.deleteSurroundingTextInCodePoints(1, 2));
        assertEquals("ac", DovyNative.text);
        assertEquals(1, DovyNative.selStart);
    }

    @Test
    public void theContextMenuActionsEditTheField() {
        DovyActivity a = Robolectric.buildActivity(DovyActivity.class).setup().get();
        ClipboardManager clip = (ClipboardManager) a.getSystemService(Context.CLIPBOARD_SERVICE);
        DovyNative.text = "hello world";
        InputConnection ic = connect(a, new EditorInfo());
        ic.setSelection(0, 5);
        assertTrue(ic.performContextMenuAction(android.R.id.copy));
        assertEquals("hello", clip.getPrimaryClip().getItemAt(0).getText().toString());
        assertTrue(ic.performContextMenuAction(android.R.id.selectAll));
        assertEquals(0, DovyNative.selStart);
        assertEquals(11, DovyNative.selEnd);
        ic.setSelection(6, 11);
        assertTrue(ic.performContextMenuAction(android.R.id.cut));
        assertEquals("hello ", DovyNative.text);
        assertEquals("world", clip.getPrimaryClip().getItemAt(0).getText().toString());
        clip.setPrimaryClip(ClipData.newPlainText(null, "there"));
        assertTrue(ic.performContextMenuAction(android.R.id.paste));
        assertEquals("hello there", DovyNative.text);
        // Nothing selected: nothing to copy.
        assertFalse(ic.performContextMenuAction(android.R.id.copy));
    }

    @Test
    public void anInputMethodMonitoringTheTextIsToldUntilTheFieldChanges() {
        DovyActivity a = Robolectric.buildActivity(DovyActivity.class).setup().get();
        DovyView v = viewOf(a);
        frames(v);
        DovyNative.text = "abc";
        DovyNative.selStart = DovyNative.selEnd = 1;
        InputConnection ic = connect(a, new EditorInfo());
        ExtractedTextRequest req = new ExtractedTextRequest();
        req.token = 7;
        ExtractedText e = ic.getExtractedText(req, InputConnection.GET_EXTRACTED_TEXT_MONITOR);
        assertEquals("abc", e.text.toString());
        assertEquals(1, e.selectionStart);
        assertEquals(-1, e.partialStartOffset);
        assertTrue((e.flags & ExtractedText.FLAG_SINGLE_LINE) != 0);
        assertEquals(7, v.extractToken);
        ic.commitText("x", 1);
        frames(v);
        assertEquals(7, v.extractToken);
        // Another field: the request ends with the connection.
        DovyNative.fieldVersion++;
        frames(v);
        assertEquals(-1, v.extractToken);
    }

    @Test
    public void theEditorActionIsEnter() {
        DovyActivity a = Robolectric.buildActivity(DovyActivity.class).setup().get();
        InputConnection ic = connect(a, new EditorInfo());
        ic.performEditorAction(EditorInfo.IME_ACTION_DONE);
        assertTrue(DovyNative.calls.contains("key:66:down"));
        assertFalse(ic.performEditorAction(EditorInfo.IME_ACTION_NEXT));
    }
}
