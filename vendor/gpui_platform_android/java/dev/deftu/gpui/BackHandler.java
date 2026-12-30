package dev.deftu.gpui;

import android.app.Activity;
import android.os.Build;
import android.window.BackEvent;
import android.window.OnBackAnimationCallback;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

/**
 * Passes the back gesture on. While it's enabled the app gets the gesture, otherwise Android shows its own
 * animation back to the home screen and leaves the app.
 */
class BackHandler {
    protected final Activity activity;
    protected final GpuiView view;
    private boolean isEnabled;

    private BackHandler(Activity activity, GpuiView view) {
        this.activity = activity;
        this.view = view;
    }

    static BackHandler create(Activity activity, GpuiView view) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            return new Animated(activity, view);
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            return new Plain(activity, view);
        }
        return new BackHandler(activity, view);
    }

    final void setEnabled(boolean isEnabled) {
        if (this.isEnabled != isEnabled) {
            this.isEnabled = isEnabled;
            changed(isEnabled);
        }
    }

    protected void changed(boolean isEnabled) {}

    /** Back without a gesture. Says whether the app took it. */
    final boolean press() {
        if (!isEnabled || !view.startBack(Float.NaN, Float.NaN)) {
            return false;
        }
        view.endBack(true);
        return true;
    }

    protected final void pressOrLeave() {
        if (!press()) {
            activity.moveTaskToBack(true);
        }
    }

    private static final class Plain extends BackHandler {
        private final OnBackInvokedCallback callback = this::pressOrLeave;

        Plain(Activity activity, GpuiView view) {
            super(activity, view);
        }

        @Override
        protected void changed(boolean isEnabled) {
            OnBackInvokedDispatcher dispatcher = activity.getOnBackInvokedDispatcher();
            if (isEnabled) {
                dispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, callback);
            } else {
                dispatcher.unregisterOnBackInvokedCallback(callback);
            }
        }
    }

    private static final class Animated extends BackHandler {
        private final OnBackAnimationCallback callback = new OnBackAnimationCallback() {
            private boolean isTaken;

            @Override
            public void onBackStarted(BackEvent event) {
                isTaken = view.startBack(event.getTouchX(), event.getTouchY());
            }

            @Override
            public void onBackProgressed(BackEvent event) {
                if (isTaken) {
                    view.progressBack(event.getProgress());
                }
            }

            @Override
            public void onBackInvoked() {
                if (isTaken) {
                    isTaken = false;
                    view.endBack(true);
                } else {
                    // The back button comes without a start.
                    pressOrLeave();
                }
            }

            @Override
            public void onBackCancelled() {
                if (isTaken) {
                    isTaken = false;
                    view.endBack(false);
                }
            }
        };

        Animated(Activity activity, GpuiView view) {
            super(activity, view);
        }

        @Override
        protected void changed(boolean isEnabled) {
            OnBackInvokedDispatcher dispatcher = activity.getOnBackInvokedDispatcher();
            if (isEnabled) {
                dispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, callback);
            } else {
                dispatcher.unregisterOnBackInvokedCallback(callback);
            }
        }
    }
}
