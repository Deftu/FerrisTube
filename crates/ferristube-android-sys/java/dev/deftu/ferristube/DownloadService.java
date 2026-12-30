package dev.deftu.ferristube;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.IBinder;
import android.os.PowerManager;
import android.util.Log;

/** Keeps the app running while something downloads and nobody sees it. */
public final class DownloadService extends Service {
    /** Longer than Android lets it run. */
    private static final long LONGEST = 7 * 60 * 60 * 1000L;

    private static DownloadService running;

    private PowerManager.WakeLock awake;

    /** Returns false if it has to be started first. */
    static boolean update(Notification notification) {
        if (running == null) {
            return false;
        }
        running.getSystemService(NotificationManager.class).notify(Downloads.NOTIFICATION, notification);
        running.stayAwake();
        return true;
    }

    /** One that is only about to start ends itself, once it has shown the notification that Android insists on. */
    static void end() {
        if (running != null) {
            running.finish();
        }
    }

    private void finish() {
        if (running == this) {
            running = null;
        }
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }

    private void stayAwake() {
        if (Downloads.isBusy()) {
            awake.acquire(LONGEST);
        } else {
            awake.release();
        }
    }

    @Override
    public void onCreate() {
        super.onCreate();
        awake = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "ferristube:downloads");
        awake.setReferenceCounted(false);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && Downloads.PAUSE.equals(intent.getAction())) {
            Downloads.tell(Downloads.PAUSE);
        }
        Notification notification = Downloads.notification();
        if (notification == null) {
            // Android ends an app that started a service like this one and never shows it.
            show(Notices.placeholder(this));
            finish();
            return START_NOT_STICKY;
        }
        if (show(notification)) {
            running = this;
            stayAwake();
        } else {
            Downloads.tell(Downloads.STOPPED);
            stopSelf();
        }
        return START_NOT_STICKY;
    }

    private boolean show(Notification notification) {
        try {
            startForeground(Downloads.NOTIFICATION, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
            return true;
        } catch (IllegalStateException | SecurityException e) {
            Log.w("ferristube", "Android doesn't let the downloads go on in the background", e);
            return false;
        }
    }

    /** Android 15 and later end it after six hours in the background, and the app with it if it doesn't stop. */
    @Override
    public void onTimeout(int startId, int kind) {
        Downloads.tell(Downloads.STOPPED);
        finish();
    }

    @Override
    public void onDestroy() {
        if (running == this) {
            running = null;
        }
        awake.release();
        super.onDestroy();
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }
}
