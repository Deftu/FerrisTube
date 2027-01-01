// Changed for FerrisTube. See PATCHES.md.
package dev.deftu.gpui;

import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.res.Configuration;
import android.graphics.Rect;
import android.hardware.display.DisplayManager;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.DisplayMetrics;
import android.util.TypedValue;
import android.view.Choreographer;
import android.view.Display;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.PointerIcon;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.accessibility.AccessibilityManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import java.util.Collections;

/**
 * The surface that GPUI draws into. Passes the surface's life, frames, touches, keys and insets on, and does what the
 * Rust side asks for.
 *
 * <p>The app and its window live as long as the process. When an activity ends and a new one starts, the new view's
 * surface goes to the same window.
 *
 * <p>The methods for the Rust side are called while GPUI is working. They must not call back into {@link Native}, so
 * whatever could do that is posted.
 */
public final class GpuiView extends SurfaceView
    implements SurfaceHolder.Callback2, Choreographer.FrameCallback, DisplayManager.DisplayListener {
    /** The same as {@code TextSizes::SAMPLES}. */
    static final float[] TEXT_SAMPLES = {8, 10, 12, 14, 18, 20, 24, 30, 100};

    private static final int TOUCH_STARTED = 0;
    private static final int TOUCH_MOVED = 1;
    private static final int TOUCH_ENDED = 2;
    private static final int TOUCH_CANCELLED = 3;
    /** How long the display stays at its highest rate after the last touch. A fling takes less than that. */
    private static final long FAST_MILLIS = 3000;
    /** Movements closer to each other than this say nothing new. A frame in time has none that are further apart. */
    private static final long HISTORY_STEP_MILLIS = 12;

    private static int nextId;
    /** Whether the app keeps the screen on, also in a view that comes later. */
    private static boolean isAwake;
    private static GpuiView newest;

    final int id = ++nextId;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable slowDown = () -> setFast(false);
    private final InsetsReporter insets;
    private final HeadroomReporter headroom;
    private final InputMethodManager keyboards;
    private final AccessibilityManager readers;
    private final AccessibilityManager.AccessibilityStateChangeListener readersChanged = Native::accessibility;
    private GpuiInputConnection connection;
    private boolean hasSurface;
    /** Android waits for this before it shows the surface. Null once it has run. */
    private Runnable onDrawn;
    private boolean canDraw = true;
    private boolean isFrameRequested;
    /** When a frame that may wait is due, by {@link SystemClock#uptimeMillis}. 0 for none. */
    private long frameDue;
    private boolean isSyncPosted;
    private boolean isFast;

    public GpuiView(Context context) {
        super(context);
        keyboards = context.getSystemService(InputMethodManager.class);
        readers = context.getSystemService(AccessibilityManager.class);
        insets = new InsetsReporter(this);
        headroom = new HeadroomReporter(this);
        newest = this;
        setKeepScreenOn(isAwake);
        getHolder().addCallback(this);
        setFocusable(true);
        setFocusableInTouchMode(true);
        setDefaultFocusHighlightEnabled(false);
    }

    private GpuiActivity activity() {
        return (GpuiActivity) getContext();
    }

    void reportEnvironment() {
        Configuration configuration = getResources().getConfiguration();
        boolean isDark =
            (configuration.uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
        DisplayManager displays = getContext().getSystemService(DisplayManager.class);
        Display display = displays.getDisplay(Display.DEFAULT_DISPLAY);
        float rate = display == null ? 0 : display.getRefreshRate();
        Native.environment(isDark, configuration.fontScale, textSizes(), rate, ViewConfiguration.getLongPressTimeout());
    }

    /** From Android 14 on, the larger text is, the less it grows. Only the system knows by how much. */
    private float[] textSizes() {
        DisplayMetrics metrics = getResources().getDisplayMetrics();
        float[] sizes = new float[TEXT_SAMPLES.length];
        for (int i = 0; i < sizes.length; i++) {
            sizes[i] =
                TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, TEXT_SAMPLES[i], metrics) / metrics.density;
        }
        return sizes;
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        getContext().getSystemService(DisplayManager.class).registerDisplayListener(this, handler);
        readers.addAccessibilityStateChangeListener(readersChanged);
        headroom.follow(getDisplay());
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            preferFastestMode();
        }
    }

    @Override
    protected void onDetachedFromWindow() {
        getContext().getSystemService(DisplayManager.class).unregisterDisplayListener(this);
        readers.removeAccessibilityStateChangeListener(readersChanged);
        headroom.follow(null);
        if (newest == this) {
            newest = null;
        }
        handler.removeCallbacksAndMessages(null);
        super.onDetachedFromWindow();
    }

    @Override
    public void onDisplayAdded(int displayId) {}

    @Override
    public void onDisplayRemoved(int displayId) {}

    @Override
    public void onDisplayChanged(int displayId) {
        reportEnvironment();
        headroom.follow(getDisplay());
    }

    // Surfaces

    @Override
    public void surfaceCreated(SurfaceHolder holder) {}

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        hasSurface = true;
        isFast = false;
        Native.surfaceChanged(this, id, holder.getSurface(), width, height, getResources().getDisplayMetrics().density);
        headroom.follow(getDisplay());
    }

    @Override
    public void surfaceRedrawNeeded(SurfaceHolder holder) {
        Native.drawNow(id);
    }

    // While the app starts, its first frame takes longer. The system's start screen stays until then.
    @Override
    public void surfaceRedrawNeededAsync(SurfaceHolder holder, Runnable onDrawn) {
        sayDrawn();
        if (!canDraw || Native.drawNow(id)) {
            onDrawn.run();
        } else {
            this.onDrawn = onDrawn;
        }
    }

    /** Android shows no window of the app, not even one of its own, as long as it waits for the first frame. */
    void giveUpDrawing() {
        canDraw = false;
        sayDrawn();
    }

    private void sayDrawn() {
        Runnable waiting = onDrawn;
        onDrawn = null;
        if (waiting != null) {
            waiting.run();
        }
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        hasSurface = false;
        isFrameRequested = false;
        frameDue = 0;
        Choreographer.getInstance().removeFrameCallback(this);
        Native.surfaceDestroyed(id);
        sayDrawn();
    }

    // Frames

    @Override
    public void doFrame(long frameTimeNanos) {
        isFrameRequested = false;
        frameDue = 0;
        if (Native.frame(id, frameTimeNanos)) {
            sayDrawn();
        }
    }

    private float fastestRate() {
        Display display = getDisplay();
        if (display == null) {
            return 0;
        }
        Display.Mode current = display.getMode();
        float fastest = current.getRefreshRate();
        for (Display.Mode mode : display.getSupportedModes()) {
            if (isSameSize(mode, current)) {
                fastest = Math.max(fastest, mode.getRefreshRate());
            }
        }
        return fastest;
    }

    private static boolean isSameSize(Display.Mode mode, Display.Mode other) {
        return mode.getPhysicalWidth() == other.getPhysicalWidth()
            && mode.getPhysicalHeight() == other.getPhysicalHeight();
    }

    private void setFast(boolean isFast) {
        Surface surface = getHolder().getSurface();
        if (this.isFast == isFast || !hasSurface || !surface.isValid()
            || Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            return;
        }
        this.isFast = isFast;
        surface.setFrameRate(isFast ? fastestRate() : 0, Surface.FRAME_RATE_COMPATIBILITY_DEFAULT);
    }

    // Android 10 has no rate for a surface, only a mode for the whole window.
    private void preferFastestMode() {
        Display.Mode current = getDisplay().getMode();
        Display.Mode fastest = current;
        for (Display.Mode mode : getDisplay().getSupportedModes()) {
            if (isSameSize(mode, current) && mode.getRefreshRate() > fastest.getRefreshRate()) {
                fastest = mode;
            }
        }
        WindowManager.LayoutParams params = activity().getWindow().getAttributes();
        params.preferredDisplayModeId = fastest.getModeId();
        activity().getWindow().setAttributes(params);
    }

    // Input

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                handler.removeCallbacks(slowDown);
                setFast(true);
                sendPointer(event, event.getActionIndex(), TOUCH_STARTED);
                break;
            case MotionEvent.ACTION_POINTER_DOWN:
                sendPointer(event, event.getActionIndex(), TOUCH_STARTED);
                break;
            case MotionEvent.ACTION_MOVE:
                sendHistory(event);
                for (int i = 0; i < event.getPointerCount(); i++) {
                    sendPointer(event, i, TOUCH_MOVED);
                }
                break;
            case MotionEvent.ACTION_UP:
                handler.postDelayed(slowDown, FAST_MILLIS);
                sendPointer(event, event.getActionIndex(), TOUCH_ENDED);
                break;
            case MotionEvent.ACTION_POINTER_UP:
                sendPointer(event, event.getActionIndex(), TOUCH_ENDED);
                break;
            case MotionEvent.ACTION_CANCEL:
                handler.postDelayed(slowDown, FAST_MILLIS);
                for (int i = 0; i < event.getPointerCount(); i++) {
                    sendPointer(event, i, TOUCH_CANCELLED);
                }
                break;
            default:
                return super.onTouchEvent(event);
        }
        return true;
    }

    private void sendPointer(MotionEvent event, int index, int phase) {
        int age = (int) (SystemClock.uptimeMillis() - event.getEventTime());
        Native.touch(id, phase, event.getPointerId(index), event.getX(index), event.getY(index), age);
    }

    // Android keeps the movements of a whole frame together. After a late frame that's a long way, of which the last
    // bit says how fast the finger is.
    private void sendHistory(MotionEvent event) {
        long now = SystemClock.uptimeMillis();
        long next = event.getEventTime() - HISTORY_STEP_MILLIS;
        long last = Long.MIN_VALUE;
        for (int step = 0; step < event.getHistorySize(); step++) {
            long time = event.getHistoricalEventTime(step);
            if (time > next || time < last + HISTORY_STEP_MILLIS) {
                continue;
            }
            last = time;
            for (int i = 0; i < event.getPointerCount(); i++) {
                Native.touch(id, TOUCH_MOVED, event.getPointerId(i), event.getHistoricalX(i, step),
                    event.getHistoricalY(i, step), (int) (now - time));
            }
        }
    }

    @Override
    public boolean onGenericMotionEvent(MotionEvent event) {
        if (event.getActionMasked() != MotionEvent.ACTION_SCROLL
            || !event.isFromSource(InputDevice.SOURCE_CLASS_POINTER)) {
            return super.onGenericMotionEvent(event);
        }
        float notch = ViewConfiguration.get(getContext()).getScaledVerticalScrollFactor();
        Native.scroll(id, event.getX(), event.getY(), event.getAxisValue(MotionEvent.AXIS_HSCROLL),
            event.getAxisValue(MotionEvent.AXIS_VSCROLL), notch);
        return true;
    }

    // A screen reader sends a finger this way as well.
    @Override
    public boolean onHoverEvent(MotionEvent event) {
        if (!event.isFromSource(InputDevice.SOURCE_MOUSE)) {
            return super.onHoverEvent(event);
        }
        Native.hover(id, event.getActionMasked() != MotionEvent.ACTION_HOVER_EXIT, event.getX(), event.getY());
        return true;
    }

    /** {@code type} is one of {@link PointerIcon}. */
    void setPointer(int type) {
        setPointerIcon(PointerIcon.getSystemIcon(getContext(), type));
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        return sendKey(event) || super.onKeyDown(keyCode, event);
    }

    @Override
    public boolean onKeyUp(int keyCode, KeyEvent event) {
        return sendKey(event) || super.onKeyUp(keyCode, event);
    }

    // Some keyboards send whole texts as one event.
    @Override
    @SuppressWarnings("deprecation")
    public boolean onKeyMultiple(int keyCode, int count, KeyEvent event) {
        if (keyCode == KeyEvent.KEYCODE_UNKNOWN && event.getCharacters() != null) {
            Native.inputCommit(event.getCharacters(), 1);
            return true;
        }
        return super.onKeyMultiple(keyCode, count, event);
    }

    private boolean sendKey(KeyEvent event) {
        if (event.isSystem()) {
            return false;
        }
        boolean isDown = event.getAction() == KeyEvent.ACTION_DOWN;
        boolean isUsed = Native.key(id, isDown, event.getKeyCode(), event.getMetaState(), event.getUnicodeChar(),
            event.getUnicodeChar(0), event.getRepeatCount() > 0);
        // Keyboards delete with key presses too.
        boolean isDeleting = event.getKeyCode() == KeyEvent.KEYCODE_DEL
            || event.getKeyCode() == KeyEvent.KEYCODE_FORWARD_DEL;
        if (isDown && isDeleting && connection != null) {
            connection.edited();
        }
        return isUsed;
    }

    void pressKey(int keyCode) {
        sendKey(new KeyEvent(KeyEvent.ACTION_DOWN, keyCode));
        sendKey(new KeyEvent(KeyEvent.ACTION_UP, keyCode));
    }

    @Override
    public WindowInsets onApplyWindowInsets(WindowInsets windowInsets) {
        insets.apply(windowInsets);
        return windowInsets;
    }

    boolean startBack(float x, float y) {
        return Native.backStarted(id, x, y);
    }

    void progressBack(float progress) {
        Native.backProgressed(id, progress);
    }

    void endBack(boolean isCommitted) {
        Native.backEnded(id, isCommitted);
    }

    // Keyboard

    @Override
    public boolean onCheckIsTextEditor() {
        return Native.inputConfiguration() != null;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo info) {
        int[] configuration = Native.inputConfiguration();
        int[] state = Native.inputState();
        connection = null;
        if (configuration == null || state == null) {
            return null;
        }
        info.inputType = configuration[0];
        info.imeOptions = configuration[1];
        info.initialSelStart = state[0];
        info.initialSelEnd = state[1];
        connection = new GpuiInputConnection(this, state);
        info.initialCapsMode = connection.getCursorCapsMode(info.inputType);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            info.setInitialSurroundingText(Native.inputText(0, state[4]));
        }
        return connection;
    }

    // For the Rust side

    void requestFrame() {
        if (hasSurface && !isFrameRequested) {
            dropWaitingFrame();
            isFrameRequested = true;
            Choreographer.getInstance().postFrameCallback(this);
        }
    }

    /** A frame that's asked for in the meantime takes its place. */
    void requestFrameAfter(long millis) {
        long due = SystemClock.uptimeMillis() + millis;
        if (!hasSurface || isFrameRequested || (frameDue != 0 && frameDue <= due)) {
            return;
        }
        dropWaitingFrame();
        frameDue = due;
        Choreographer.getInstance().postFrameCallbackDelayed(this, millis);
    }

    private void dropWaitingFrame() {
        if (frameDue != 0) {
            frameDue = 0;
            Choreographer.getInstance().removeFrameCallback(this);
        }
    }

    void showKeyboard() {
        handler.post(() -> {
            requestFocus();
            keyboards.showSoftInput(this, 0);
        });
    }

    void hideKeyboard() {
        handler.post(() -> keyboards.hideSoftInputFromWindow(getWindowToken(), 0));
    }

    /** Another field has the focus, or its text or settings are different now. */
    void restartInput() {
        handler.post(() -> keyboards.restartInput(this));
    }

    void syncInput() {
        if (isSyncPosted || connection == null) {
            return;
        }
        isSyncPosted = true;
        handler.post(() -> {
            isSyncPosted = false;
            if (connection != null) {
                connection.sync();
            }
        });
    }

    void setBackEnabled(boolean isEnabled) {
        handler.post(() -> activity().setBackEnabled(isEnabled));
    }

    @SuppressWarnings("deprecation")
    void setBars(boolean areHidden, boolean hasDarkContent) {
        handler.post(() -> {
            View decor = activity().getWindow().getDecorView();
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
                int flags = SYSTEM_UI_FLAG_LAYOUT_STABLE | SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                    | SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN;
                if (areHidden) {
                    flags |= SYSTEM_UI_FLAG_FULLSCREEN | SYSTEM_UI_FLAG_HIDE_NAVIGATION | SYSTEM_UI_FLAG_IMMERSIVE_STICKY;
                }
                if (hasDarkContent) {
                    flags |= SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                }
                decor.setSystemUiVisibility(flags);
                return;
            }
            WindowInsetsController controller = decor.getWindowInsetsController();
            if (controller == null) {
                return;
            }
            int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            controller.setSystemBarsAppearance(hasDarkContent ? light : 0, light);
            controller.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            if (areHidden) {
                controller.hide(WindowInsets.Type.systemBars());
            } else {
                controller.show(WindowInsets.Type.systemBars());
            }
        });
    }

    /** From any thread. */
    void setAwake(boolean isAwake) {
        new Handler(Looper.getMainLooper()).post(() -> {
            GpuiView.isAwake = isAwake;
            if (newest != null) {
                newest.setKeepScreenOn(isAwake);
            }
        });
    }

    /** A swipe that begins in this area is never the back gesture. In pixels. An empty one gives everything back. */
    void keepGestures(int left, int top, int right, int bottom) {
        Rect area = new Rect(left, top, right, bottom);
        handler.post(() -> setSystemGestureExclusionRects(
            area.isEmpty() ? Collections.emptyList() : Collections.singletonList(area)));
    }

    void leave() {
        handler.post(() -> activity().finishAndRemoveTask());
    }

    void openUrl(String url) {
        handler.post(() -> {
            try {
                getContext().startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
            } catch (ActivityNotFoundException e) {
                android.util.Log.w("gpui", "No app opens this link");
            }
        });
    }

    String readClipboard() {
        ClipData clip = getContext().getSystemService(ClipboardManager.class).getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) {
            return null;
        }
        return clip.getItemAt(0).coerceToText(getContext()).toString();
    }

    void writeClipboard(String text) {
        getContext().getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText(null, text));
    }
}
