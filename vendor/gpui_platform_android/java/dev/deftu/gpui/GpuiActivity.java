// Changed for FerrisTube. See PATCHES.md.
package dev.deftu.gpui;

import android.app.Activity;
import android.content.ComponentCallbacks2;
import android.content.Context;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Color;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityManager;
import android.widget.FrameLayout;

/**
 * Hosts a GPUI app. Loads the library named by the activity's {@code dev.deftu.gpui.lib_name} meta-data, whose
 * {@code JNI_OnLoad} registers the methods of {@link Native}.
 */
public class GpuiActivity extends Activity {
    public static final String LIB_NAME_KEY = "dev.deftu.gpui.lib_name";

    private static final int ACTIVE = 0;
    private static final int INACTIVE = 1;
    private static final int BACKGROUND = 2;
    private static final int FOREGROUND = 3;
    private static final int DISCONNECTED = 4;

    /** The newest one. An older one stops only after it has started. */
    private static GpuiActivity current;

    private GpuiView view;
    private BackHandler back;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        current = this;
        System.loadLibrary(libraryName());
        drawBehindBars();
        view = new GpuiView(this);
        back = BackHandler.create(this, view);
        view.reportEnvironment();
        Native.start(getApplicationContext());
        Frame frame = new Frame(this);
        frame.addView(view);
        setContentView(frame);
        view.requestFocus();
    }

    /**
     * AccessKit's adapter posts its events for screen readers. One that arrives after the last reader was turned off
     * makes Android throw, which would end the app.
     */
    private static final class Frame extends FrameLayout {
        private final AccessibilityManager readers;

        Frame(Context context) {
            super(context);
            readers = context.getSystemService(AccessibilityManager.class);
        }

        @Override
        public boolean onRequestSendAccessibilityEvent(View child, AccessibilityEvent event) {
            return readers.isEnabled() && super.onRequestSendAccessibilityEvent(child, event);
        }
    }

    private void lifecycle(int phase) {
        if (current == this) {
            Native.lifecycle(phase);
        }
    }

    private String libraryName() {
        ActivityInfo info;
        try {
            info = getPackageManager().getActivityInfo(getComponentName(), PackageManager.GET_META_DATA);
        } catch (PackageManager.NameNotFoundException e) {
            throw new IllegalStateException("Cannot read the meta-data of " + getComponentName(), e);
        }
        String name = info.metaData == null ? null : info.metaData.getString(LIB_NAME_KEY);
        if (name == null) {
            throw new IllegalStateException(getComponentName() + " has no <meta-data android:name=\"" + LIB_NAME_KEY + "\">");
        }
        return name;
    }

    // Android 15 does this for every app that targets it, older ones have to be asked.
    @SuppressWarnings("deprecation")
    private void drawBehindBars() {
        Window window = getWindow();
        WindowManager.LayoutParams params = window.getAttributes();
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            params.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
            window.setDecorFitsSystemWindows(false);
        } else {
            params.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            window.getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN);
        }
        window.setAttributes(params);
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            window.setStatusBarColor(Color.TRANSPARENT);
            window.setNavigationBarColor(Color.TRANSPARENT);
        }
        window.setStatusBarContrastEnforced(false);
        window.setNavigationBarContrastEnforced(false);
    }

    /** For an app that gets no window to draw into, and wants Android to say so. On the main thread. */
    public void giveUpDrawing() {
        view.giveUpDrawing();
    }

    void setBackEnabled(boolean isEnabled) {
        back.setEnabled(isEnabled);
    }

    // Only Android 12 and older come here, newer ones ask the BackHandler.
    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (!back.press()) {
            super.onBackPressed();
        }
    }

    @Override
    public void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        view.reportEnvironment();
    }

    @Override
    protected void onStart() {
        super.onStart();
        lifecycle(FOREGROUND);
    }

    @Override
    protected void onResume() {
        super.onResume();
        lifecycle(ACTIVE);
    }

    @Override
    protected void onPause() {
        lifecycle(INACTIVE);
        super.onPause();
    }

    @Override
    protected void onStop() {
        lifecycle(BACKGROUND);
        super.onStop();
    }

    @Override
    protected void onDestroy() {
        back.setEnabled(false);
        lifecycle(DISCONNECTED);
        if (current == this) {
            current = null;
        }
        super.onDestroy();
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        if (level == ComponentCallbacks2.TRIM_MEMORY_RUNNING_CRITICAL
            || level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND) {
            Native.memoryWarning();
        }
    }

    @Override
    public void onLowMemory() {
        super.onLowMemory();
        Native.memoryWarning();
    }
}
