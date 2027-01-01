package dev.deftu.ferristube;

import android.app.PictureInPictureParams;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.util.Rational;
import dev.deftu.gpui.GpuiActivity;
import java.util.function.Consumer;

/** The app's window, with what comes from other apps and the small window above them. */
public final class MainActivity extends GpuiActivity {
    /** Android refuses shapes beyond these. */
    private static final Rational WIDEST = new Rational(239, 100);
    private static final Rational TALLEST = new Rational(100, 239);

    private static MainActivity current;
    private static boolean isInFront;
    /** The shape of the video, or null while there should be no small window. */
    private static Rational shape;

    static MainActivity current() {
        return current;
    }

    /** Whether the person can touch the app. Not so in the small window, or below something of Android's own. */
    static boolean isInFront() {
        return isInFront;
    }

    /** Runs this on the main thread, if the app has a window. */
    static void onScreen(Consumer<MainActivity> work) {
        new Handler(Looper.getMainLooper()).post(() -> {
            if (current != null) {
                work.accept(current);
            }
        });
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        current = this;
        applyShape();
        Updates.onOpened(this);
        // After a rotation or a return, the intent is still the old one.
        if (state == null) {
            receive(getIntent());
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        receive(intent);
    }

    @Override
    protected void onResume() {
        super.onResume();
        isInFront = true;
        Updates.onFront();
    }

    @Override
    protected void onPause() {
        isInFront = false;
        super.onPause();
    }

    @Override
    protected void onActivityResult(int request, int result, Intent intent) {
        super.onActivityResult(request, result, intent);
        Files.onResult(getApplicationContext(), request, result, intent);
        Updates.onResult(getApplicationContext(), request);
    }

    private void receive(Intent intent) {
        String pressed = intent.getStringExtra(Notices.PRESSED);
        if (Downloads.OPEN.equals(pressed)) {
            Events.happened(Events.DOWNLOADS, Downloads.OPEN, 0);
            return;
        }
        if (pressed != null) {
            Events.happened(Events.NOTIFICATION, pressed, 0);
            return;
        }
        Links.receive(getApplicationContext(), intent);
    }

    @Override
    protected void onDestroy() {
        if (current == this) {
            current = null;
        }
        super.onDestroy();
    }

    // The small window

    static boolean hasPictureInPicture(Context context) {
        return context.getPackageManager().hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE);
    }

    /** Whether leaving the app makes the window small, with the width and height of the video. 0 for not at all. */
    static void setPictureInPicture(Context context, int width, int height) {
        Rational wanted = width > 0 && height > 0 ? new Rational(width, height) : null;
        if (wanted != null) {
            wanted = wanted.compareTo(WIDEST) > 0 ? WIDEST : wanted.compareTo(TALLEST) < 0 ? TALLEST : wanted;
        }
        Rational kept = wanted;
        new Handler(Looper.getMainLooper()).post(() -> {
            shape = kept;
            if (current != null) {
                current.applyShape();
            }
        });
    }

    static void enterPictureInPicture(Context context) {
        onScreen(MainActivity::becomeSmall);
    }

    private PictureInPictureParams params() {
        PictureInPictureParams.Builder params = new PictureInPictureParams.Builder();
        if (shape != null) {
            params.setAspectRatio(shape);
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            params.setAutoEnterEnabled(shape != null).setSeamlessResizeEnabled(true);
        }
        return params.build();
    }

    private void applyShape() {
        if (hasPictureInPicture(this)) {
            setPictureInPictureParams(params());
        }
    }

    private void becomeSmall() {
        if (shape == null || !hasPictureInPicture(this)) {
            return;
        }
        try {
            enterPictureInPictureMode(params());
        } catch (IllegalStateException e) {
            Log.w("ferristube", "Android refused the small window", e);
        }
    }

    // Later versions of Android do it by themselves.
    @Override
    protected void onUserLeaveHint() {
        super.onUserLeaveHint();
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            becomeSmall();
        }
    }

    @Override
    public void onPictureInPictureModeChanged(boolean isSmall, Configuration configuration) {
        super.onPictureInPictureModeChanged(isSmall, configuration);
        Events.happened(Events.PICTURE_IN_PICTURE, "", isSmall ? 1 : 0);
    }
}
