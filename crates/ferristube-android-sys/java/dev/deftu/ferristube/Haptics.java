package dev.deftu.ferristube;

import android.content.Context;
import android.os.Build;
import android.view.HapticFeedbackConstants;
import android.view.View;

/** Short vibrations that go with a touch. Android leaves them out if the person has turned them off. */
final class Haptics {
    private static final int TICK = 0;
    private static final int LONG_PRESS = 1;
    private static final int CONFIRM = 2;

    private Haptics() {}

    static void play(Context context, int kind) {
        MainActivity.onScreen(activity -> {
            View view = activity.getWindow().getDecorView();
            view.performHapticFeedback(constant(kind));
        });
    }

    private static int constant(int kind) {
        if (kind == TICK) {
            return HapticFeedbackConstants.CLOCK_TICK;
        }
        if (kind == LONG_PRESS) {
            return HapticFeedbackConstants.LONG_PRESS;
        }
        boolean hasMore = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R;
        if (kind == CONFIRM) {
            return hasMore ? HapticFeedbackConstants.CONFIRM : HapticFeedbackConstants.VIRTUAL_KEY;
        }
        return hasMore ? HapticFeedbackConstants.REJECT : HapticFeedbackConstants.LONG_PRESS;
    }
}
