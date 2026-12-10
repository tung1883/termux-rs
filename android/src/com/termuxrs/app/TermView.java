package com.termuxrs.app;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

public class TermView extends SurfaceView implements SurfaceHolder.Callback {
    public TermView(Context c) {
        super(c);
        getHolder().addCallback(this);
        setFocusable(true);
        setFocusableInTouchMode(true);
        setOnLongClickListener(v -> {
            ClipboardManager cm = (ClipboardManager) getContext().getSystemService(Context.CLIPBOARD_SERVICE);
            if (cm != null && cm.hasPrimaryClip()) {
                ClipData.Item it = cm.getPrimaryClip().getItemAt(0);
                CharSequence t = it.coerceToText(getContext());
                if (t != null) Native.paste(t.toString());
            }
            return true;
        });
    }

    @Override public void surfaceCreated(SurfaceHolder h) {}
    @Override public void surfaceChanged(SurfaceHolder h, int f, int w, int hh) { Native.surfaceChanged(h.getSurface(), w, hh); }
    @Override public void surfaceDestroyed(SurfaceHolder h) { Native.surfaceDestroyed(); }

    @Override public boolean onCheckIsTextEditor() { return true; }

    @Override public InputConnection onCreateInputConnection(EditorInfo out) {
        // visible-password + no-suggestions: IME sends characters directly, no composing/autocorrect
        out.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD;
        out.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_ACTION_NONE;
        return new BaseInputConnection(this, false) {
            @Override public boolean commitText(CharSequence t, int pos) { if (t.length() > 0) Native.text(t.toString()); return true; }
            @Override public boolean setComposingText(CharSequence t, int pos) { if (t.length() > 0) Native.text(t.toString()); return true; }
            @Override public boolean finishComposingText() { return true; }
            @Override public boolean deleteSurroundingText(int before, int after) {
                for (int i = 0; i < before; i++) Native.key(Native.BACKSPACE, 0);
                for (int i = 0; i < after; i++) Native.key(Native.DEL, 0);
                return true;
            }
            @Override public boolean sendKeyEvent(KeyEvent e) {
                if (e.getAction() == KeyEvent.ACTION_DOWN) return handleKey(e);
                return true;
            }
        };
    }

    private static int mods(KeyEvent e) {
        int m = 0;
        if (e.isShiftPressed()) m |= 1;
        if (e.isAltPressed()) m |= 2;
        if (e.isCtrlPressed()) m |= 4;
        return m;
    }

    boolean handleKey(KeyEvent e) {
        int code;
        switch (e.getKeyCode()) {
            case KeyEvent.KEYCODE_ENTER: code = Native.ENTER; break;
            case KeyEvent.KEYCODE_TAB: code = e.isShiftPressed() ? Native.BACKTAB : Native.TAB; break;
            case KeyEvent.KEYCODE_DEL: code = Native.BACKSPACE; break;
            case KeyEvent.KEYCODE_FORWARD_DEL: code = Native.DEL; break;
            case KeyEvent.KEYCODE_ESCAPE: code = Native.ESC; break;
            case KeyEvent.KEYCODE_DPAD_UP: code = Native.UP; break;
            case KeyEvent.KEYCODE_DPAD_DOWN: code = Native.DOWN; break;
            case KeyEvent.KEYCODE_DPAD_LEFT: code = Native.LEFT; break;
            case KeyEvent.KEYCODE_DPAD_RIGHT: code = Native.RIGHT; break;
            case KeyEvent.KEYCODE_MOVE_HOME: code = Native.HOME; break;
            case KeyEvent.KEYCODE_MOVE_END: code = Native.END; break;
            case KeyEvent.KEYCODE_PAGE_UP: code = Native.PGUP; break;
            case KeyEvent.KEYCODE_PAGE_DOWN: code = Native.PGDN; break;
            case KeyEvent.KEYCODE_INSERT: code = Native.INS; break;
            default:
                int k = e.getKeyCode();
                if (k >= KeyEvent.KEYCODE_F1 && k <= KeyEvent.KEYCODE_F12) { Native.key(Native.F1 + (k - KeyEvent.KEYCODE_F1), mods(e)); return true; }
                int u = e.getUnicodeChar(e.getMetaState() & ~(KeyEvent.META_CTRL_MASK | KeyEvent.META_ALT_MASK));
                if (u > 0) {
                    if (e.isCtrlPressed() || e.isAltPressed()) Native.charKey(u, mods(e));
                    else Native.text(new String(Character.toChars(u)));
                    return true;
                }
                return false;
        }
        Native.key(code, mods(e));
        return true;
    }

    @Override public boolean onKeyDown(int keyCode, KeyEvent e) {
        if (keyCode == KeyEvent.KEYCODE_BACK) return false;
        return handleKey(e) || super.onKeyDown(keyCode, e);
    }

    @Override public boolean onTouchEvent(MotionEvent ev) {
        if (ev.getAction() == MotionEvent.ACTION_UP) {
            requestFocus();
            InputMethodManager imm = (InputMethodManager) getContext().getSystemService(Context.INPUT_METHOD_SERVICE);
            if (imm != null) imm.showSoftInput(this, 0);
        }
        return super.onTouchEvent(ev) || true;
    }
}
