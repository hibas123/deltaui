package dev.hibas.deltaui;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Matrix;
import android.os.Build;
import android.text.Editable;
import android.text.InputType;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.CursorAnchorInfo;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

/**
 * The view the soft keyboard talks to while a deltaui text field has the focus: an editor over a
 * copy of the field's text. What the keyboard does to the copy (typing, composing, autocorrect,
 * deleting, moving the selection) is reported to the native side as the whole new state, which
 * the field takes; what the field does on its own (hardware keys, a new text from the app) comes
 * back through {@link #update}. Keys go on to the activity (GameActivity's input queue), the
 * hardware keyboard's as well as those the soft keyboard sends (Backspace in an empty field).
 *
 * <p>For a custom view that takes typed text (a terminal) there is no text to edit: the editor is
 * <em>raw</em>. What the keyboard types, composes and deletes is reported as that, and nothing
 * is kept but the word being composed.
 *
 * <p>Everything here runs on the UI thread; the native side calls in through
 * {@link DeltauiActivity}, which posts to it.
 */
final class DeltauiEditor extends View {
    private final SpannableStringBuilder text = new SpannableStringBuilder();
    private final InputMethodManager imm;
    /** GameActivity's surface: while a field is edited it can't take the focus (see start). */
    private final View surface;
    /** The native side's number for the text it sent last; reports say which one they changed. */
    private int number;
    private boolean active;
    private boolean raw;
    private int inputType = InputType.TYPE_CLASS_TEXT;
    private int imeOptions = EditorInfo.IME_ACTION_DONE;
    /** Nesting of the keyboard's batch edits: the state is reported when the outermost ends. */
    private int batch;
    /** The keyboard wants to hear where the caret is whenever it moves. */
    private boolean monitorCursor;
    /** The caret in view pixels: x, top, bottom (NaN: unknown). */
    private float caretX = Float.NaN, caretTop, caretBottom;

    DeltauiEditor(Context context, View surface) {
        super(context);
        this.surface = surface;
        imm = (InputMethodManager) context.getSystemService(Context.INPUT_METHOD_SERVICE);
        setFocusable(true);
        setFocusableInTouchMode(true);
        setWillNotDraw(true);
        // The screen reader reads the app's own tree (AccessKit), not this stand-in.
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
    }

    /** A text field took the focus: the keyboard starts a new session for it and comes up. */
    void start(int number, String value, int selStart, int selEnd, int type, int options) {
        this.number = number;
        raw = false;
        begin(value, selStart, selEnd, type, options);
    }

    /** A custom view took the focus: a raw session, for typed text without a field. */
    void startRaw(int type, int options) {
        raw = true;
        begin("", 0, 0, type, options);
    }

    private void begin(String value, int selStart, int selEnd, int type, int options) {
        active = true;
        inputType = type;
        imeOptions = options;
        batch = 0;
        replace(value, selStart, selEnd);
        // Otherwise the surface takes the focus back on rotation or split screen, which ends the
        // keyboard's session. Keys reach the native side through the activity either way.
        setSurfaceFocusable(false);
        requestFocus();
        imm.restartInput(this);
        imm.showSoftInput(this, 0);
    }

    private void setSurfaceFocusable(boolean focusable) {
        if (surface != null) {
            surface.setFocusable(focusable);
            surface.setFocusableInTouchMode(focusable);
        }
    }

    /** The field was tapped: the keyboard comes back if Done or Back hid it. */
    void show() {
        if (active) {
            requestFocus();
            imm.showSoftInput(this, 0);
        }
    }

    /** GameActivity gave its surface the focus: while a field is edited the editor takes it back. */
    void refocus() {
        if (active) {
            setSurfaceFocusable(false);
            requestFocus();
        }
    }

    /** No text field has the focus: the keyboard goes away. */
    void stop() {
        if (!active) {
            return;
        }
        active = false;
        imm.hideSoftInputFromWindow(getWindowToken(), 0);
        imm.restartInput(this);
        clearFocus();
        setSurfaceFocusable(true);
        if (surface != null) {
            surface.requestFocus();
        }
    }

    /**
     * The field changed on its own: the keyboard gets the new text and selection. {@code restart}:
     * the keyboard starts over (it must forget the word it composed).
     */
    void update(int number, String value, int selStart, int selEnd, boolean restart) {
        if (!active || raw) {
            return;
        }
        this.number = number;
        boolean same = text.toString().equals(value);
        if (!same || restart) {
            replace(value, selStart, selEnd);
        } else {
            Selection.setSelection(text, clamp(selStart), clamp(selEnd));
        }
        if (restart) {
            imm.restartInput(this);
            return;
        }
        imm.updateSelection(this, Selection.getSelectionStart(text), Selection.getSelectionEnd(text),
                BaseInputConnection.getComposingSpanStart(text),
                BaseInputConnection.getComposingSpanEnd(text));
        if (monitorCursor) {
            sendCursor();
        }
    }

    /** The field takes another kind of text now; the update that follows restarts the keyboard. */
    void type(int type, int options) {
        if (active && !raw) {
            inputType = type;
            imeOptions = options;
        }
    }

    /** Where the caret is (view pixels), for floating keyboards and handwriting. */
    void caret(float x, float top, float bottom) {
        caretX = x;
        caretTop = top;
        caretBottom = bottom;
        if (active && monitorCursor) {
            sendCursor();
        }
    }

    private void replace(String value, int selStart, int selEnd) {
        BaseInputConnection.removeComposingSpans(text);
        text.replace(0, text.length(), value);
        Selection.setSelection(text, clamp(selStart), clamp(selEnd));
    }

    private static int capsMode(Editable text, int type) {
        int at = Selection.getSelectionStart(text);
        return at < 0 ? 0 : android.text.TextUtils.getCapsMode(text, at, type);
    }

    private int clamp(int i) {
        return Math.max(0, Math.min(i, text.length()));
    }

    private void report() {
        DeltauiActivity.deltauiImeChanged(number, text.toString(), Selection.getSelectionStart(text),
                Selection.getSelectionEnd(text), BaseInputConnection.getComposingSpanStart(text),
                BaseInputConnection.getComposingSpanEnd(text));
    }

    private void sendCursor() {
        if (Float.isNaN(caretX)) {
            return;
        }
        int[] at = new int[2];
        getLocationOnScreen(at);
        Matrix matrix = new Matrix();
        matrix.setTranslate(at[0], at[1]);
        CursorAnchorInfo.Builder info = new CursorAnchorInfo.Builder()
                .setMatrix(matrix)
                .setSelectionRange(Selection.getSelectionStart(text), Selection.getSelectionEnd(text))
                .setInsertionMarkerLocation(caretX, caretTop, caretBottom, caretBottom,
                        CursorAnchorInfo.FLAG_HAS_VISIBLE_REGION);
        int cs = BaseInputConnection.getComposingSpanStart(text);
        int ce = BaseInputConnection.getComposingSpanEnd(text);
        if (cs >= 0 && ce > cs) {
            info.setComposingText(cs, text.subSequence(cs, ce));
        }
        imm.updateCursorAnchorInfo(this, info.build());
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return active;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo out) {
        if (!active) {
            return null;
        }
        out.inputType = inputType;
        out.imeOptions = imeOptions | EditorInfo.IME_FLAG_NO_FULLSCREEN
                | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        out.initialSelStart = Selection.getSelectionStart(text);
        out.initialSelEnd = Selection.getSelectionEnd(text);
        out.initialCapsMode = capsMode(text, inputType);
        if (Build.VERSION.SDK_INT >= 30) {
            out.setInitialSurroundingText(text);
        }
        return raw ? new RawConnection() : new Connection();
    }

    /** What a raw connection reports: the kinds of {@code deltauiImeRaw}. */
    private static final int RAW_COMMIT = 0, RAW_COMPOSE = 1, RAW_DELETE = 2;

    /**
     * The keyboard's connection for a custom view. The view has no text the keyboard could read
     * or change, so the copy only ever holds the word being composed.
     */
    private final class RawConnection extends BaseInputConnection {
        RawConnection() {
            super(DeltauiEditor.this, true);
        }

        @Override
        public Editable getEditable() {
            return text;
        }

        private void send(int kind, String value, int before, int after) {
            DeltauiActivity.deltauiImeRaw(kind, value, before, after);
        }

        private void commit(String value) {
            BaseInputConnection.removeComposingSpans(text);
            text.clear();
            send(RAW_COMMIT, value, 0, 0);
        }

        @Override
        public boolean commitText(CharSequence t, int newCursorPosition) {
            commit(t.toString());
            return true;
        }

        @Override
        public boolean setComposingText(CharSequence t, int newCursorPosition) {
            super.setComposingText(t, newCursorPosition);
            send(RAW_COMPOSE, t.toString(), 0, 0);
            return true;
        }

        @Override
        public boolean setComposingRegion(int start, int end) {
            // Text the view already has can't be composed again.
            return true;
        }

        @Override
        public boolean finishComposingText() {
            if (text.length() > 0) {
                commit(text.toString());
            }
            return true;
        }

        @Override
        public boolean deleteSurroundingText(int before, int after) {
            send(RAW_DELETE, "", before, after);
            return true;
        }

        @Override
        public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            return deleteSurroundingText(before, after);
        }

        @Override
        public boolean performEditorAction(int action) {
            DeltauiActivity.deltauiImeAction(0, action);
            return true;
        }

        @Override
        public boolean performContextMenuAction(int id) {
            // The keyboard's own paste button: the clipboard's text, typed.
            if (id == android.R.id.paste || id == android.R.id.pasteAsPlainText) {
                ClipboardManager clipboard =
                        (ClipboardManager) getContext().getSystemService(Context.CLIPBOARD_SERVICE);
                ClipData clip = clipboard.getPrimaryClip();
                if (clip != null && clip.getItemCount() > 0) {
                    CharSequence pasted = clip.getItemAt(0).coerceToText(getContext());
                    if (pasted != null && pasted.length() > 0) {
                        commit(pasted.toString());
                    }
                }
                return true;
            }
            return false;
        }
    }

    /** The keyboard's connection: edits {@link #text} and reports each finished change. */
    private final class Connection extends BaseInputConnection {
        Connection() {
            super(DeltauiEditor.this, true);
        }

        @Override
        public Editable getEditable() {
            return text;
        }

        private boolean done(boolean result) {
            if (batch == 0) {
                report();
            }
            return result;
        }

        @Override
        public boolean beginBatchEdit() {
            batch++;
            return true;
        }

        @Override
        public boolean endBatchEdit() {
            if (batch > 0) {
                batch--;
            }
            if (batch == 0) {
                report();
            }
            return batch > 0;
        }

        @Override
        public boolean commitText(CharSequence t, int newCursorPosition) {
            return done(super.commitText(t, newCursorPosition));
        }

        @Override
        public boolean setComposingText(CharSequence t, int newCursorPosition) {
            return done(super.setComposingText(t, newCursorPosition));
        }

        @Override
        public boolean setComposingRegion(int start, int end) {
            return done(super.setComposingRegion(start, end));
        }

        @Override
        public boolean finishComposingText() {
            return done(super.finishComposingText());
        }

        @Override
        public boolean deleteSurroundingText(int before, int after) {
            return done(super.deleteSurroundingText(before, after));
        }

        @Override
        public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            return done(super.deleteSurroundingTextInCodePoints(before, after));
        }

        @Override
        public boolean setSelection(int start, int end) {
            return done(super.setSelection(start, end));
        }

        @Override
        public boolean performEditorAction(int action) {
            DeltauiActivity.deltauiImeAction(0, action);
            // Done puts the keyboard away, as in Android's own fields (the field keeps the
            // focus; a tap on it brings the keyboard back).
            if (action == EditorInfo.IME_ACTION_DONE) {
                imm.hideSoftInputFromWindow(getWindowToken(), 0);
            }
            return true;
        }

        @Override
        public boolean performContextMenuAction(int id) {
            if (id == android.R.id.selectAll) {
                Selection.setSelection(text, 0, text.length());
                return done(true);
            }
            // Cut, copy and paste go to the field, which knows the clipboard.
            DeltauiActivity.deltauiImeAction(1, id);
            return true;
        }

        @Override
        public boolean requestCursorUpdates(int mode) {
            monitorCursor = (mode & CURSOR_UPDATE_MONITOR) != 0;
            if ((mode & CURSOR_UPDATE_IMMEDIATE) != 0) {
                sendCursor();
            }
            return true;
        }

        @Override
        public void closeConnection() {
            batch = 0;
            super.closeConnection();
        }
    }
}
