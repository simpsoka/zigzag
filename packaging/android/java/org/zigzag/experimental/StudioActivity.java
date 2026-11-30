package org.zigzag.experimental;

import android.app.NativeActivity;
import android.graphics.Insets;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;

/** Android window integration; the editor and renderer remain Rust. */
public final class StudioActivity extends NativeActivity {
    static { System.loadLibrary("zigzag_android"); }

    private static native void updateInsets(int left, int top, int right, int bottom);

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        View decor = getWindow().getDecorView();
        decor.setOnApplyWindowInsetsListener((view, insets) -> {
            publishInsets(insets);
            return view.onApplyWindowInsets(insets);
        });
        decor.requestApplyInsets();
    }

    private void publishInsets(WindowInsets insets) {
        // Stable bars avoid moving the tools as transient system UI appears.
        if (Build.VERSION.SDK_INT >= 30) {
            Insets safe = insets.getInsetsIgnoringVisibility(
                WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            updateInsets(safe.left, safe.top, safe.right, safe.bottom);
        } else {
            updateInsets(insets.getStableInsetLeft(), insets.getStableInsetTop(),
                insets.getStableInsetRight(), insets.getStableInsetBottom());
        }
    }
}
