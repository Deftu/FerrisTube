package dev.deftu.ferristube;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.IBinder;
import android.os.PowerManager;
import android.util.Log;

/** Keeps the app running while something plays and nobody sees it. */
public final class PlaybackService extends Service {
    private static PlaybackService running;

    private PowerManager.WakeLock awake;

    /** One that is only about to start ends itself, once it has shown the notification that Android insists on. */
    static void end() {
        if (running != null) {
            running.removeNotification();
            running.stopSelf();
        }
    }

    /** While it's paused the notification isn't the service's any more, and would stay. */
    private void removeNotification() {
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
            stopSelf();
            return START_NOT_STICKY;
        }
        show(notification);
        running = this;
        if (Playback.isAnythingPlaying()) {
            awake.acquire(4 * 60 * 60 * 1000L);
        } else {
            awake.release();
            // The person can swipe it away then.
            stopForeground(STOP_FOREGROUND_DETACH);
        }
        return START_NOT_STICKY;
    }

    private void show(Notification notification) {
        try {
            startForeground(Playback.NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        } catch (IllegalStateException | SecurityException e) {
            Log.w("ferristube", "Android doesn't let the sound go on in the background", e);
        }
    }

    // The person swiped the app away.
    @Override
    public void onTaskRemoved(Intent intent) {
        Playback.pressed("stop");
        stopSelf();
    }

    @Override
    public void onDestroy() {
        if (running == this) {
            running = null;
        }
        awake.release();
        removeNotification();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
