package dev.deftu.gpui;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.text.TextUtils;
import android.view.KeyEvent;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputMethodManager;
import android.view.inputmethod.TextAttribute;
import java.util.Arrays;

/**
 * What a keyboard talks to. The text lives in the GPUI field only: each question and each edit goes there, and the
 * keyboard hears about the new selection and composition afterwards.
 */
final class GpuiInputConnection extends BaseInputConnection {
    private static final int SELECTION_START = 0;
    private static final int SELECTION_END = 1;
    private static final int COMPOSING_START = 2;
    private static final int COMPOSING_END = 3;
    private static final int LENGTH = 4;

    private final GpuiView view;
    private final InputMethodManager keyboards;
    private int batches;
    /** What the keyboard was told last. */
    private int[] known;

    GpuiInputConnection(GpuiView view, int[] state) {
        super(view, true);
        this.view = view;
        keyboards = view.getContext().getSystemService(InputMethodManager.class);
        known = state;
    }

    /** The field may have changed without the keyboard, for example because the app cleared it. */
    void sync() {
        int[] state = Native.inputState();
        if (state == null || batches > 0) {
            return;
        }
        if (state[LENGTH] != known[LENGTH]) {
            keyboards.restartInput(view);
        } else {
            tell(state);
        }
    }

    private void tell(int[] state) {
        if (!Arrays.equals(state, known)) {
            known = state;
            keyboards.updateSelection(view, state[SELECTION_START], state[SELECTION_END], state[COMPOSING_START],
                state[COMPOSING_END]);
        }
    }

    /**
     * Tells the keyboard where its last edit led. That has to come before the next {@link #sync}, which would take the
     * edit for one of the app and restart the keyboard, and so end a backspace that is being held.
     */
    boolean edited() {
        int[] state = Native.inputState();
        if (state != null && batches == 0) {
            tell(state);
        }
        return state != null;
    }

    @Override
    public boolean beginBatchEdit() {
        batches++;
        return true;
    }

    @Override
    public boolean endBatchEdit() {
        if (batches > 0) {
            batches--;
            edited();
        }
        return batches > 0;
    }

    @Override
    public CharSequence getTextBeforeCursor(int length, int flags) {
        int[] state = Native.inputState();
        if (state == null) {
            return null;
        }
        int end = state[SELECTION_START];
        return Native.inputText(Math.max(0, end - Math.max(0, length)), end);
    }

    @Override
    public CharSequence getTextAfterCursor(int length, int flags) {
        int[] state = Native.inputState();
        if (state == null) {
            return null;
        }
        int start = state[SELECTION_END];
        return Native.inputText(start, (int) Math.min(state[LENGTH], (long) start + Math.max(0, length)));
    }

    @Override
    public CharSequence getSelectedText(int flags) {
        int[] state = Native.inputState();
        if (state == null || state[SELECTION_START] == state[SELECTION_END]) {
            return null;
        }
        return Native.inputText(state[SELECTION_START], state[SELECTION_END]);
    }

    @Override
    public int getCursorCapsMode(int modes) {
        CharSequence before = getTextBeforeCursor(256, 0);
        return before == null ? 0 : TextUtils.getCapsMode(before, before.length(), modes);
    }

    @Override
    public ExtractedText getExtractedText(ExtractedTextRequest request, int flags) {
        int[] state = Native.inputState();
        if (state == null) {
            return null;
        }
        ExtractedText extracted = new ExtractedText();
        extracted.text = Native.inputText(0, state[LENGTH]);
        extracted.partialStartOffset = -1;
        extracted.partialEndOffset = -1;
        extracted.selectionStart = state[SELECTION_START];
        extracted.selectionEnd = state[SELECTION_END];
        return extracted;
    }

    @Override
    public boolean commitText(CharSequence text, int newCursorPosition) {
        // GPUI knows line breaks as the Enter key. The field decides what it does.
        if (TextUtils.equals(text, "\n")) {
            Native.inputFinishComposing();
            view.pressKey(KeyEvent.KEYCODE_ENTER);
        } else {
            Native.inputCommit(text.toString(), newCursorPosition);
        }
        return edited();
    }

    @Override
    public boolean setComposingText(CharSequence text, int newCursorPosition) {
        Native.inputCompose(text.toString(), newCursorPosition);
        return edited();
    }

    @Override
    public boolean setComposingRegion(int start, int end) {
        Native.inputComposeRegion(start, end);
        return edited();
    }

    @Override
    public boolean finishComposingText() {
        Native.inputFinishComposing();
        return edited();
    }

    @Override
    public boolean deleteSurroundingText(int before, int after) {
        Native.inputDelete(before, after, false);
        return edited();
    }

    @Override
    public boolean deleteSurroundingTextInCodePoints(int before, int after) {
        Native.inputDelete(before, after, true);
        return edited();
    }

    @Override
    public boolean setSelection(int start, int end) {
        Native.inputSelect(start, end);
        return edited();
    }

    // The one in BaseInputConnection would edit its own copy of the text.
    @Override
    public boolean replaceText(int start, int end, CharSequence text, int newCursorPosition, TextAttribute attribute) {
        beginBatchEdit();
        finishComposingText();
        setSelection(start, end);
        commitText(text, newCursorPosition);
        endBatchEdit();
        return true;
    }

    @Override
    public boolean performContextMenuAction(int id) {
        ClipboardManager clipboard = view.getContext().getSystemService(ClipboardManager.class);
        if (id == android.R.id.selectAll) {
            int[] state = Native.inputState();
            return state != null && setSelection(0, state[LENGTH]);
        }
        if (id == android.R.id.copy || id == android.R.id.cut) {
            CharSequence selected = getSelectedText(0);
            if (selected == null) {
                return false;
            }
            clipboard.setPrimaryClip(ClipData.newPlainText(null, selected));
            return id == android.R.id.copy || commitText("", 1);
        }
        if (id == android.R.id.paste || id == android.R.id.pasteAsPlainText) {
            ClipData clip = clipboard.getPrimaryClip();
            if (clip == null || clip.getItemCount() == 0) {
                return false;
            }
            Context context = view.getContext();
            return commitText(clip.getItemAt(0).coerceToText(context).toString(), 1);
        }
        return false;
    }
}
