package dev.deftu.ferristube;

import android.content.Context;
import android.content.pm.ActivityInfo;
import android.provider.Settings;
import android.view.OrientationEventListener;

/** Turns the app for a video that fills the screen, until the person holds the phone that way themselves. */
final class Turning {
    private static final int FREE = 0;
    private static final int SIDEWAYS = 1;
    /** How far from exactly upright or sideways still counts, in degrees. */
    private static final int SLACK = 25;

    private static OrientationEventListener listener;

    private Turning() {}

    static void turn(Context context, int way) {
        MainActivity.onScreen(activity -> {
            stopListening();
            // Someone who has locked the rotation gets it back as it was.
            boolean follows = Settings.System.getInt(context.getContentResolver(),
                Settings.System.ACCELEROMETER_ROTATION, 0) == 1;
            if (way == FREE || (way != SIDEWAYS && !follows)) {
                activity.setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
                return;
            }
            activity.setRequestedOrientation(way == SIDEWAYS
                ? ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE : ActivityInfo.SCREEN_ORIENTATION_PORTRAIT);
            if (follows) {
                letGoOnce(context, way == SIDEWAYS);
            }
        });
    }

    private static void letGoOnce(Context context, boolean isSideways) {
        listener = new OrientationEventListener(context) {
            @Override
            public void onOrientationChanged(int degrees) {
                if (degrees == ORIENTATION_UNKNOWN) {
                    return;
                }
                int away = Math.abs((degrees + 90) % 180 - 90);
                boolean isThere = isSideways ? away > 90 - SLACK : degrees < SLACK || degrees > 360 - SLACK;
                if (isThere) {
                    stopListening();
                    MainActivity.onScreen(activity ->
                        activity.setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED));
                }
            }
        };
        listener.enable();
    }

    private static void stopListening() {
        if (listener != null) {
            listener.disable();
            listener = null;
        }
    }
}
