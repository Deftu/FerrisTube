package dev.deftu.ferristube;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.graphics.drawable.Icon;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

/** What downloads, for Android: the notification with the progress, and one when all of it is done. */
final class Downloads {
    static final int NOTIFICATION = 2;
    static final String OPEN = "open-downloads";
    static final String PAUSE = "pause";
    /** Android let the service run for as long as it does, or not at all. */
    static final String STOPPED = "stopped";
    private static final int DONE = 3;
    private static final String CHANNEL = "downloads";

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static Notification shown;
    private static boolean isBusy;

    private Downloads() {}

    static void tell(String what) {
        Events.happened(Events.DOWNLOADS, what, 0);
    }

    /** For the service. Null when it isn't needed any more. */
    static Notification notification() {
        return shown;
    }

    /** Whether something comes over the network right now, and not only waits for it. */
    static boolean isBusy() {
        return isBusy;
    }

    // From the Rust side

    /** A percentage below 0 is one that nobody knows yet. */
    static void show(Context context, String title, String text, int percent, boolean isBusy) {
        MAIN.post(() -> {
            Downloads.isBusy = isBusy;
            shown = progress(context, title, text, percent);
            if (DownloadService.update(shown)) {
                return;
            }
            try {
                context.startForegroundService(new Intent(context, DownloadService.class));
            } catch (IllegalStateException | SecurityException e) {
                // Android 12 and later only let an app start it that the person sees.
                Log.w("ferristube", "Android doesn't let the downloads go on in the background", e);
                shown = null;
                tell(STOPPED);
            }
        });
    }

    static void end(Context context) {
        MAIN.post(() -> {
            shown = null;
            isBusy = false;
            DownloadService.end();
        });
    }

    static void tellDone(Context context, String title, String text) {
        MAIN.post(() -> prepare(context).notify(DONE, builder(context, title, text)
            .setSmallIcon(android.R.drawable.stat_sys_download_done).setAutoCancel(true).build()));
    }

    /** Once the person has seen the list. */
    static void forgetDone(Context context) {
        MAIN.post(() -> context.getSystemService(NotificationManager.class).cancel(DONE));
    }

    private static NotificationManager prepare(Context context) {
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        NotificationChannel channel =
            new NotificationChannel(CHANNEL, "Downloads", NotificationManager.IMPORTANCE_LOW);
        channel.setShowBadge(false);
        manager.createNotificationChannel(channel);
        return manager;
    }

    private static Notification.Builder builder(Context context, String title, String text) {
        return new Notification.Builder(context, CHANNEL).setContentTitle(title).setContentText(text)
            .setContentIntent(Playback.openApp(context, OPEN.hashCode(), OPEN)).setShowWhen(false);
    }

    private static Notification progress(Context context, String title, String text, int percent) {
        prepare(context);
        Intent pause = new Intent(context, DownloadService.class).setAction(PAUSE);
        Icon icon = Icon.createWithResource("android", android.R.drawable.ic_media_pause);
        PendingIntent pressed = PendingIntent.getService(context, 0, pause, PendingIntent.FLAG_IMMUTABLE);
        Notification.Builder builder = builder(context, title, text)
            .setSmallIcon(isBusy ? android.R.drawable.stat_sys_download : android.R.drawable.ic_media_pause)
            .setOngoing(true).setOnlyAlertOnce(true).setCategory(Notification.CATEGORY_PROGRESS)
            .addAction(new Notification.Action.Builder(icon, "Pause", pressed).build());
        if (isBusy) {
            builder.setProgress(100, Math.max(percent, 0), percent < 0);
        }
        return builder.build();
    }
}
