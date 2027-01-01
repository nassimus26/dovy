// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package cc.dovy.ui;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.text.TextUtils;
import android.view.KeyEvent;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.TextAttribute;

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
        // The text replaces the composition, else the selection.
        int[] s = new int[4];
        state(s);
        int start = s[2] >= 0 && s[2] != s[3] ? Math.min(s[2], s[3]) : Math.min(s[0], s[1]);
        boolean done = edit(DovyNative.COMMIT, 0, 0, text);
        if (done && newCursorPosition != 1) {
            // Not just after the text: relative to its end when positive,
            // to its start otherwise (InputConnection.commitText).
            int len = text == null ? 0 : text.length();
            int caret = newCursorPosition > 0 ? start + len + newCursorPosition - 1 : start + newCursorPosition;
            int total = state(s).length();
            caret = Math.max(0, Math.min(caret, total));
            edit(DovyNative.SELECT, caret, caret, "");
        }
        return done;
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
    public boolean deleteSurroundingTextInCodePoints(int before, int after) {
        // Code points to UTF-16 units, around the selection.
        int[] s = new int[4];
        String t = state(s);
        int a = Math.max(0, Math.min(Math.min(s[0], s[1]), t.length()));
        int b = Math.max(a, Math.min(Math.max(s[0], s[1]), t.length()));
        int from = a;
        for (int i = 0; i < before && from > 0; i++) {
            from = t.offsetByCodePoints(from, -1);
        }
        int to = b;
        for (int i = 0; i < after && to < t.length(); i++) {
            to = t.offsetByCodePoints(to, 1);
        }
        return edit(DovyNative.DELETE, a - from, to - b, "");
    }

    @Override
    public int getCursorCapsMode(int reqModes) {
        int[] s = new int[4];
        String t = state(s);
        return TextUtils.getCapsMode(t, Math.max(0, Math.min(Math.min(s[0], s[1]), t.length())), reqModes);
    }

    @Override
    public boolean performContextMenuAction(int id) {
        int[] s = new int[4];
        String t = state(s);
        int a = Math.max(0, Math.min(Math.min(s[0], s[1]), t.length()));
        int b = Math.max(a, Math.min(Math.max(s[0], s[1]), t.length()));
        ClipboardManager clip = (ClipboardManager) view.getContext().getSystemService(Context.CLIPBOARD_SERVICE);
        if (id == android.R.id.selectAll) {
            return edit(DovyNative.SELECT, 0, t.length(), "");
        }
        if (id == android.R.id.copy || id == android.R.id.cut) {
            if (a == b || clip == null) {
                return false;
            }
            clip.setPrimaryClip(ClipData.newPlainText(null, t.substring(a, b)));
            return id == android.R.id.copy || edit(DovyNative.COMMIT, 0, 0, "");
        }
        if (id == android.R.id.paste) {
            if (clip == null || !clip.hasPrimaryClip() || clip.getPrimaryClip().getItemCount() == 0) {
                return false;
            }
            CharSequence text = clip.getPrimaryClip().getItemAt(0).coerceToText(view.getContext());
            return edit(DovyNative.COMMIT, 0, 0, text);
        }
        return false;
    }

    @Override
    public boolean setSelection(int start, int end) {
        return edit(DovyNative.SELECT, start, end, "");
    }

    @Override
    public boolean setComposingRegion(int start, int end) {
        return edit(DovyNative.REGION, start, end, "");
    }

    /**
     * Since Android 14: a suggestion chosen in the keyboard's strip, or a
     * word corrected after it was written, takes the place of a range. The
     * framework's own version would edit a text of its own, not the field's.
     */
    @Override
    public boolean replaceText(int start, int end, CharSequence text, int newCursorPosition, TextAttribute attribute) {
        int length = state(new int[4]).length();
        int a = Math.max(0, Math.min(Math.min(start, end), length));
        int b = Math.max(0, Math.min(Math.max(start, end), length));
        return finishComposingText() && setSelection(a, b) && commitText(text, newCursorPosition);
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
        // With GET_EXTRACTED_TEXT_MONITOR, the view reports each change.
        if (request != null && (flags & GET_EXTRACTED_TEXT_MONITOR) != 0) {
            view.extractToken = request.token;
        }
        return extracted();
    }

    /** The whole text and its selection, for the input method. */
    ExtractedText extracted() {
        int[] s = new int[4];
        ExtractedText e = new ExtractedText();
        e.text = state(s);
        e.startOffset = 0;
        e.partialStartOffset = -1;
        e.partialEndOffset = -1;
        e.selectionStart = s[0];
        e.selectionEnd = s[1];
        e.flags = DovyNative.buffer.getInt(16) != 0 ? 0 : ExtractedText.FLAG_SINGLE_LINE;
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
