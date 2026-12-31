package dev.deftu.gpui;

import android.graphics.Insets;
import android.os.Build;
import android.view.RoundedCorner;
import android.view.WindowInsets;
import android.view.WindowInsetsAnimation;
import java.util.List;

/** Tells the Rust side which edges the bars, the cutout and the keyboard cover, also while the keyboard moves. */
final class InsetsReporter {
    private final GpuiView view;
    private boolean isKeyboardMoving;
    /** Android has told of the movement, but it hasn't begun. */
    private boolean isKeyboardAboutToMove;

    InsetsReporter(GpuiView view) {
        this.view = view;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            view.setWindowInsetsAnimationCallback(new KeyboardAnimation());
        }
    }

    void apply(WindowInsets insets) {
        // Android applies the end of the keyboard's animation before it starts.
        if (!isKeyboardMoving) {
            report(insets);
        } else if (isKeyboardAboutToMove && Build.VERSION.SDK_INT == Build.VERSION_CODES.R) {
            view.post(this::checkKeyboard);
        }
    }

    /** Android 11 says nothing about a movement that was cancelled before it began. By now it would have. */
    private void checkKeyboard() {
        if (isKeyboardAboutToMove) {
            stopKeyboard();
        }
    }

    private void stopKeyboard() {
        isKeyboardMoving = false;
        isKeyboardAboutToMove = false;
        WindowInsets insets = view.getRootWindowInsets();
        if (insets != null) {
            report(insets);
        }
    }

    @SuppressWarnings("deprecation")
    private void report(WindowInsets insets) {
        float density = view.getResources().getDisplayMetrics().density;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Insets safe = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            Insets keyboard = insets.getInsets(WindowInsets.Type.ime());
            Native.insets(view.id, density, safe.left, safe.top, safe.right, safe.bottom, keyboard.bottom,
                corners(insets));
            return;
        }
        int bottom = insets.getStableInsetBottom();
        int keyboard = insets.getSystemWindowInsetBottom() > bottom ? insets.getSystemWindowInsetBottom() : 0;
        Native.insets(view.id, density, insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
            insets.getSystemWindowInsetRight(), Math.min(bottom, insets.getSystemWindowInsetBottom()), keyboard, new int[4]);
    }

    private static int[] corners(WindowInsets insets) {
        int[] radii = new int[4];
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            int[] positions = {RoundedCorner.POSITION_TOP_LEFT, RoundedCorner.POSITION_TOP_RIGHT,
                RoundedCorner.POSITION_BOTTOM_RIGHT, RoundedCorner.POSITION_BOTTOM_LEFT};
            for (int i = 0; i < positions.length; i++) {
                RoundedCorner corner = insets.getRoundedCorner(positions[i]);
                radii[i] = corner == null ? 0 : corner.getRadius();
            }
        }
        return radii;
    }

    private final class KeyboardAnimation extends WindowInsetsAnimation.Callback {
        KeyboardAnimation() {
            super(DISPATCH_MODE_STOP);
        }

        private boolean isKeyboard(WindowInsetsAnimation animation) {
            return (animation.getTypeMask() & WindowInsets.Type.ime()) != 0;
        }

        @Override
        public void onPrepare(WindowInsetsAnimation animation) {
            if (isKeyboard(animation)) {
                isKeyboardMoving = true;
                isKeyboardAboutToMove = true;
            }
        }

        @Override
        public WindowInsetsAnimation.Bounds onStart(WindowInsetsAnimation animation,
            WindowInsetsAnimation.Bounds bounds) {
            if (isKeyboard(animation)) {
                isKeyboardMoving = true;
                isKeyboardAboutToMove = false;
            }
            return bounds;
        }

        @Override
        public WindowInsets onProgress(WindowInsets insets, List<WindowInsetsAnimation> running) {
            if (isKeyboardMoving) {
                report(insets);
            }
            return insets;
        }

        @Override
        public void onEnd(WindowInsetsAnimation animation) {
            if (isKeyboard(animation)) {
                stopKeyboard();
            }
        }
    }
}
