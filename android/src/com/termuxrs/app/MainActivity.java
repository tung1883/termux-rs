package com.termuxrs.app;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;

public class MainActivity extends Activity {
    private Button ctrlBtn, altBtn;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        float px = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, 13, getResources().getDisplayMetrics());
        Native.setup(getFilesDir().getAbsolutePath(), px);

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Color.rgb(0x1d, 0x1f, 0x21));
        TermView tv = new TermView(this);
        root.addView(tv, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));

        HorizontalScrollView sv = new HorizontalScrollView(this);
        sv.setHorizontalScrollBarEnabled(false);
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        sv.addView(row);
        root.addView(sv, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        add(row, "ESC", () -> Native.key(Native.ESC, 0));
        add(row, "TAB", () -> Native.key(Native.TAB, 0));
        ctrlBtn = add(row, "CTRL", null);
        ctrlBtn.setOnClickListener(v -> ctrlBtn.setAlpha(Native.toggleMod(0) == 1 ? 1f : 0.55f));
        altBtn = add(row, "ALT", null);
        altBtn.setOnClickListener(v -> altBtn.setAlpha(Native.toggleMod(1) == 1 ? 1f : 0.55f));
        add(row, "←", () -> Native.key(Native.LEFT, 0));
        add(row, "↓", () -> Native.key(Native.DOWN, 0));
        add(row, "↑", () -> Native.key(Native.UP, 0));
        add(row, "→", () -> Native.key(Native.RIGHT, 0));
        add(row, "HOME", () -> Native.key(Native.HOME, 0));
        add(row, "END", () -> Native.key(Native.END, 0));
        add(row, "PGUP", () -> Native.key(Native.PGUP, 0));
        add(row, "PGDN", () -> Native.key(Native.PGDN, 0));
        for (String s : new String[]{"-", "/", "|", "~", "\\", "_", ":"}) add(row, s, () -> Native.text(s));
        ctrlBtn.setAlpha(0.55f);
        altBtn.setAlpha(0.55f);
        setContentView(root);
        tv.requestFocus();
    }

    private Button add(LinearLayout row, String label, Runnable r) {
        Button b = new Button(this);
        b.setText(label);
        b.setAllCaps(false);
        b.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        b.setTextColor(Color.rgb(0xc5, 0xc8, 0xc6));
        b.setBackgroundColor(Color.rgb(0x2a, 0x2d, 0x30));
        b.setMinWidth(0);
        b.setMinimumWidth(0);
        b.setFocusable(false);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, (int) TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, 44, getResources().getDisplayMetrics()));
        lp.setMargins(2, 2, 2, 2);
        lp.gravity = Gravity.CENTER;
        row.addView(b, lp);
        if (r != null) b.setOnClickListener(v -> r.run());
        return b;
    }
}
