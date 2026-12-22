// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package cc.dovy.ui;

import android.view.KeyEvent;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;

/**
 * The input method's connection to the focused Dovy-UI field. Each edit goes
 * to the shell and returns once the field shows it; what the input method
 * reads (the text around the caret, the selection) comes from the shell.
 * Offsets are in UTF-16 units, Java's.
 */
final class DovyInputConnection extends BaseInputConnection {
    private final DovyView view;

    DovyInputConnection(DovyView view) {
        super(view, false);
        this.view = view;
    }

    private static boolean edit(int op, int a, int b, CharSequence text) {
        int n = DovyNative.put(text == null ? "" : text.toString());
        return DovyNative.ime(op, a, b, n);
    }

    // The field as the shell sees it: {selStart, selEnd, compStart, compEnd} and the text.
    private static String state(int[] out) {
        int n = DovyNative.textState();
        for (int i = 0; i < 4; i++) {
            out[i] = DovyNative.buffer.getInt(i * 4);
        }
        return DovyNative.get(20, n);
    }

    @Override
    public boolean commitText(CharSequence text, int newCursorPosition) {
        return edit(DovyNative.COMMIT, 0, 0, text);
    }

    @Override
    public boolean setComposingText(CharSequence text, int newCursorPosition) {
        // The caret after the composition, or before it.
        int caret = newCursorPosition > 0 ? text.length() : 0;
        return edit(DovyNative.COMPOSE, caret, 0, text);
    }

    @Override
    public boolean finishComposingText() {
        return edit(DovyNative.FINISH, 0, 0, "");
    }

    @Override
    public boolean deleteSurroundingText(int before, int after) {
        return edit(DovyNative.DELETE, before, after, "");
    }

    @Override
    public boolean setSelection(int start, int end) {
        return edit(DovyNative.SELECT, start, end, "");
    }

    @Override
    public boolean setComposingRegion(int start, int end) {
        return edit(DovyNative.REGION, start, end, "");
    }

    @Override
    public CharSequence getTextBeforeCursor(int n, int flags) {
        int[] s = new int[4];
        String t = state(s);
        int a = Math.max(0, Math.min(s[0], t.length()));
        return t.substring(Math.max(0, a - n), a);
    }

    @Override
    public CharSequence getTextAfterCursor(int n, int flags) {
        int[] s = new int[4];
        String t = state(s);
        int b = Math.max(0, Math.min(s[1], t.length()));
        return t.substring(b, Math.min(t.length(), b + n));
    }

    @Override
    public CharSequence getSelectedText(int flags) {
        int[] s = new int[4];
        String t = state(s);
        if (s[0] == s[1]) {
            return null;
        }
        return t.substring(Math.max(0, s[0]), Math.min(t.length(), s[1]));
    }

    @Override
    public ExtractedText getExtractedText(ExtractedTextRequest request, int flags) {
        int[] s = new int[4];
        ExtractedText e = new ExtractedText();
        e.text = state(s);
        e.startOffset = 0;
        e.selectionStart = s[0];
        e.selectionEnd = s[1];
        return e;
    }

    @Override
    public boolean performEditorAction(int action) {
        if (action == EditorInfo.IME_ACTION_DONE || action == EditorInfo.IME_ACTION_GO
                || action == EditorInfo.IME_ACTION_SEND || action == EditorInfo.IME_ACTION_SEARCH) {
            return DovyNative.key(KeyEvent.KEYCODE_ENTER, 0, 0, true);
        }
        return false;
    }

    @Override
    public boolean sendKeyEvent(KeyEvent e) {
        // Keys an input method sends (Delete, Enter, arrows) take the view's own path.
        return view.dispatchKeyEvent(e);
    }
}
