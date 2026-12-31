package dev.deftu.gpui;

import android.content.Context;
import android.view.Surface;

/** The Rust side, in {@code jni_bridge.rs}. Everything here is called on the main thread. */
final class Native {
    private Native() {}

    static native void start(Context context);

    /** {@code textSizes} says what becomes of text of each of {@link GpuiView#TEXT_SAMPLES}. */
    static native void environment(boolean isDark, float fontScale, float[] textSizes, float refreshRate,
        int longPressMillis);

    static native void lifecycle(int phase);

    /** How many times as bright as white the display gets right now, or 0 if it can't show HDR. */
    static native void headroom(int viewId, float headroom);

    static native void memoryWarning();

    static native void surfaceChanged(GpuiView view, int viewId, Surface surface, int width, int height, float density);

    /**
     * Android may report this after another view's surface is already there, when a second activity starts
     * before this one stops. The Rust side ignores it unless this view still owns the window.
     */
    static native void surfaceDestroyed(int viewId);

    /** Returns whether there was something to draw. */
    static native boolean frame(int viewId, long frameTimeNanos);

    /** Draws at once, so that a new surface or size never shows up black or stretched. Returns whether it could. */
    static native boolean drawNow(int viewId);

    static native void touch(int viewId, int phase, int pointerId, float x, float y, int age);

    /** Of a wheel or a trackpad, in notches: to the right and up, and how many pixels one of them stands for. */
    static native void scroll(int viewId, float x, float y, float right, float up, float notch);

    /** Of a mouse without a pressed button. */
    static native void hover(int viewId, boolean isInside, float x, float y);

    static native boolean key(int viewId, boolean isDown, int keyCode, int metaState, int character, int plainCharacter,
        boolean isRepeat);

    static native void insets(int viewId, float density, int left, int top, int right, int bottom, int keyboard,
        int[] cornerRadii);

    /** Whether a screen reader or another such service runs. */
    static native void accessibility(boolean isOn);

    /** Whether something in the window takes the gesture. */
    static native boolean backStarted(int viewId, float x, float y);

    static native void backProgressed(int viewId, float progress);

    static native void backEnded(int viewId, boolean isCommitted);

    /** Input type and IME options for the field with the focus, or null without one. */
    static native int[] inputConfiguration();

    /** Selection start and end, composition start and end (-1 without one), and length, or null without a field. */
    static native int[] inputState();

    static native String inputText(int start, int end);

    static native void inputCommit(String text, int cursor);

    static native void inputCompose(String text, int cursor);

    static native void inputComposeRegion(int start, int end);

    static native void inputFinishComposing();

    static native void inputDelete(int before, int after, boolean inCodePoints);

    static native void inputSelect(int start, int end);
}
