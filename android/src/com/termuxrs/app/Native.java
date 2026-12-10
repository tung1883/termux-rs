package com.termuxrs.app;

import android.view.Surface;

final class Native {
    static { System.loadLibrary("termux_android"); }
    static native void setup(String home, float fontPx);
    static native void surfaceChanged(Surface s, int w, int h);
    static native void surfaceDestroyed();
    static native void text(String s);
    static native void key(int code, int mods);
    static native void charKey(int codepoint, int mods);
    static native int toggleMod(int which);
    static native void paste(String s);

    static final int ENTER = 1, TAB = 2, BACKTAB = 3, BACKSPACE = 4, ESC = 5, UP = 6, DOWN = 7, RIGHT = 8, LEFT = 9,
        HOME = 10, END = 11, PGUP = 12, PGDN = 13, INS = 14, DEL = 15, F1 = 101;
}
