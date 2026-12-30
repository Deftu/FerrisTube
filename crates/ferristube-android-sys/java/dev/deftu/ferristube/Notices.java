package dev.deftu.ferristube;

import android.Manifest;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.content.Context;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.BitmapShader;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Shader;
import android.os.Build;

/** Notifications about new videos and the like. */
final class Notices {
    /** Holds the ID of the notification that was pressed. */
    static final String PRESSED = "dev.deftu.ferristube.pressed";
    private static final String CHANNEL = "news";
    private static final String SILENT_CHANNEL = "silent-news";
    /** Keeps them apart from the one for playback. */
    private static final String TAG = "news";

    private Notices() {}

    static boolean areAllowed(Context context) {
        return context.getSystemService(NotificationManager.class).areNotificationsEnabled();
    }

    /** Asks the person, which Android only lets an app do twice. */
    static void ask(Context context) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
            && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            MainActivity.onScreen(activity ->
                activity.requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, 0));
        }
    }

    private static NotificationManager prepare(Context context) {
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        manager.createNotificationChannel(
            new NotificationChannel(CHANNEL, "News", NotificationManager.IMPORTANCE_DEFAULT));
        manager.createNotificationChannel(
            new NotificationChannel(SILENT_CHANNEL, "News without a sound", NotificationManager.IMPORTANCE_LOW));
        return manager;
    }

    static void show(Context context, String id, String title, String text, String avatar, String picture,
        boolean isSilent) {
        NotificationManager manager = prepare(context);
        Notification.Builder builder = new Notification.Builder(context, isSilent ? SILENT_CHANNEL : CHANNEL)
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setContentTitle(title)
            .setContentText(text)
            .setContentIntent(Playback.openApp(context, id.hashCode(), id))
            .setAutoCancel(true);
        Bitmap round = avatar == null ? null : round(BitmapFactory.decodeFile(avatar));
        if (round != null) {
            builder.setLargeIcon(round);
        }
        Bitmap large = picture == null ? null : BitmapFactory.decodeFile(picture);
        if (large != null) {
            builder.setStyle(new Notification.BigPictureStyle().bigPicture(large));
        }
        manager.notify(id, TAG.hashCode(), builder.build());
    }

    private static Bitmap round(Bitmap picture) {
        if (picture == null) {
            return null;
        }
        int side = Math.min(picture.getWidth(), picture.getHeight());
        Bitmap round = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888);
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setShader(new BitmapShader(picture, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP));
        new Canvas(round).drawCircle(side / 2f, side / 2f, side / 2f, paint);
        return round;
    }

    static void clear(Context context) {
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        for (android.service.notification.StatusBarNotification shown : manager.getActiveNotifications()) {
            if (shown.getId() == TAG.hashCode()) {
                manager.cancel(shown.getTag(), shown.getId());
            }
        }
    }

    static Notification placeholder(Context context) {
        prepare(context);
        return new Notification.Builder(context, SILENT_CHANNEL).setSmallIcon(android.R.drawable.ic_media_play).build();
    }
}
