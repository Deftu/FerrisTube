package dev.deftu.ferristube;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.Service;
import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.PowerManager;
import android.util.Log;

/**
 * Keeps the app running while something plays and nobody sees it, also through pauses. All of it runs on the main
 * thread.
 */
public final class PlaybackService extends Service {
    /** Whoever doesn't come back for this long has stopped listening. */
    private static final long LONG_PAUSE_MILLIS = 10 * 60 * 1000L;
    private static final long LONGEST_AWAKE_MILLIS = 4 * 60 * 60 * 1000L;

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static PlaybackService running;

    private final Runnable rest = this::rest;
    private PowerManager.WakeLock awake;
    private boolean isInForeground;

    /** Shows what has changed. False if none runs, and one has to be started. */
    static boolean refresh() {
        if (running == null) {
            return false;
        }
        running.update();
        return true;
    }

    /** One that is only about to start ends itself, once it has shown the notification that Android insists on. */
    static void end() {
        if (running != null) {
            PlaybackService ended = running;
            // It goes away later on, and until then another one can be asked for.
            running = null;
            MAIN.removeCallbacks(ended.rest);
            ended.removeNotification();
            ended.stopSelf();
        }
    }

    /** After a long pause the notification isn't the service's any more, and would stay. */
    private void removeNotification() {
        isInForeground = false;
        stopForeground(STOP_FOREGROUND_REMOVE);
        getSystemService(NotificationManager.class).cancel(Playback.NOTIFICATION);
    }

    @Override
    public void onCreate() {
        super.onCreate();
        awake = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "ferristube:playback");
        awake.setReferenceCounted(false);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String command = intent == null ? null : intent.getAction();
        if (command != null) {
            Playback.pressed(command);
        }
        Notification notification = Playback.notification();
        if (notification == null) {
            // Android ends an app that started a service like this one and never shows it.
            notification = Notices.placeholder(this);
            show(notification);
            stopForeground(STOP_FOREGROUND_REMOVE);
            isInForeground = false;
            stopSelf();
            return START_NOT_STICKY;
        }
        running = this;
        show(notification);
        follow();
        return START_NOT_STICKY;
    }

    private void update() {
        Notification notification = Playback.notification();
        if (notification == null) {
            return;
        }
        if (!isInForeground && Playback.isAnythingPlaying()) {
            show(notification);
        }
        // Unlike the above, Android never refuses this to an app in the background.
        getSystemService(NotificationManager.class).notify(Playback.NOTIFICATION, notification);
        follow();
    }

    private void follow() {
        MAIN.removeCallbacks(rest);
        if (Playback.isAnythingPlaying()) {
            awake.acquire(LONGEST_AWAKE_MILLIS);
            return;
        }
        awake.release();
        // After a call it has to go on, however long that took.
        if (!Playback.isInterrupted()) {
            MAIN.postDelayed(rest, LONG_PAUSE_MILLIS);
        }
    }

    /** From here on, the person can swipe the notification away, and Android may end the service. */
    private void rest() {
        stopForeground(STOP_FOREGROUND_DETACH);
        isInForeground = false;
    }

    private void show(Notification notification) {
        try {
            startForeground(Playback.NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            isInForeground = true;
        } catch (IllegalStateException | SecurityException e) {
            Log.w("ferristube", "Android doesn't let the sound go on in the background", e);
        }
    }

    // The person swiped the app away.
    @Override
    public void onTaskRemoved(Intent intent) {
        ComponentName opened = intent == null ? null : intent.getComponent();
        // The task of a start from the icon goes each time, while the app stays.
        if (opened != null && !MainActivity.class.getName().equals(opened.getClassName())) {
            return;
        }
        Playback.pressed("stop");
        stopSelf();
    }

    @Override
    public void onDestroy() {
        if (running == this) {
            running = null;
        }
        MAIN.removeCallbacks(rest);
        awake.release();
        removeNotification();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
