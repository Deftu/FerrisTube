package dev.deftu.ferristube;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.storage.StorageManager;
import android.provider.Settings;
import android.util.Log;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * A new version of the app itself, for Android's installer. What is downloaded goes right into a session of it, which
 * nobody but the app and Android can read or change.
 */
final class Updates {
    private static final int REQUEST = 71;
    // What the number of the event says, besides the installer's own, which are -1 and from 1 on.
    private static final int FORBIDDEN = 100;
    private static final int ALLOWED = 101;
    private static final int UNVERIFIED = 102;
    private static final int UNANSWERED = 103;
    /** Comes with Android 16's second release. */
    private static final String VERIFICATION = "android.content.pm.extra.DEVELOPER_VERIFICATION_FAILURE_REASON";

    /** Of the only file in a session. */
    private static final String NAME = "base.apk";
    private static final String CHANNEL = "updates";
    private static final int NOTIFICATION = 4;
    private static final String MEMORY = "updates";
    /** The version that asked for the installation. */
    private static final String FROM = "from";

    /** After a yes, Android needs a moment until it closes the app. */
    private static final long PATIENCE_MILLIS = 3000;

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final Map<Integer, Writing> WRITTEN = new HashMap<>();
    /** Android's question, if it came while nobody could see it. */
    private static Intent question;
    private static boolean isQuestionUp;
    /** The session that Android has now. Answers about another one come too late. */
    private static volatile int committed = -1;
    /** False while Android has started the app only for an answer, without its Rust side. */
    private static boolean isHeard;
    private static boolean isAsking;

    private static final class Writing {
        final PackageInstaller.Session session;
        final OutputStream file;

        Writing(PackageInstaller.Session session, OutputStream file) {
            this.session = session;
            this.file = file;
        }
    }

    private Updates() {}

    private static PackageInstaller installer(Context context) {
        return context.getPackageManager().getPackageInstaller();
    }

    // From the Rust side, never on the main thread

    static long level(Context context) {
        return Build.VERSION.SDK_INT;
    }

    /** Whether the installed app has this certificate, or had it before its key was rotated. */
    static boolean isSignedWith(Context context, byte[] certificate) {
        return context.getPackageManager()
            .hasSigningCertificate(context.getPackageName(), certificate, PackageManager.CERT_INPUT_SHA256);
    }

    static void listen(Context context) {
        isHeard = true;
    }

    /** The number of a new session, or how many bytes are missing, below 0. */
    static long begin(Context context, long size) throws IOException {
        long missing = missing(context, size);
        if (missing > 0) {
            return -missing;
        }
        PackageInstaller.SessionParams params =
            new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(context.getPackageName());
        params.setSize(size);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED);
        }
        int id = -1;
        try {
            id = installer(context).createSession(params);
            PackageInstaller.Session session = installer(context).openSession(id);
            // Android takes all of the room now, so that it can't run out halfway.
            OutputStream file = session.openWrite(NAME, 0, size);
            synchronized (WRITTEN) {
                WRITTEN.put(id, new Writing(session, file));
            }
            return id;
        } catch (IOException e) {
            if (id >= 0) {
                abandon(context, id);
            }
            missing = missing(context, size);
            if (missing > 0) {
                return -missing;
            }
            throw e;
        }
    }

    private static long missing(Context context, long size) throws IOException {
        // With what other apps only keep in case they need it again.
        return size - context.getSystemService(StorageManager.class).getAllocatableBytes(StorageManager.UUID_DEFAULT);
    }

    static void write(Context context, int id, byte[] part) throws IOException {
        Writing writing;
        synchronized (WRITTEN) {
            writing = WRITTEN.get(id);
        }
        if (writing == null) {
            throw new IOException("the session is gone");
        }
        writing.file.write(part);
    }

    /** Everything is on the disk afterwards. Nothing is installed yet. */
    static void finish(Context context, int id) throws IOException {
        Writing writing;
        synchronized (WRITTEN) {
            writing = WRITTEN.remove(id);
        }
        if (writing == null) {
            throw new IOException("the session is gone");
        }
        try (PackageInstaller.Session session = writing.session; OutputStream file = writing.file) {
            session.fsync(file);
        }
    }

    static void abandon(Context context, int id) {
        Writing writing;
        synchronized (WRITTEN) {
            writing = WRITTEN.remove(id);
        }
        if (writing != null) {
            try {
                writing.file.close();
            } catch (IOException e) {
                Log.w("ferristube", "An update isn't closed", e);
            }
            writing.session.close();
        }
        if (committed == id) {
            committed = -1;
        }
        try {
            installer(context).abandonSession(id);
        } catch (SecurityException e) {
            // Android says so of one that is gone already.
            Log.i("ferristube", "The session " + id + " is gone");
        }
    }

    /** Android keeps them for days, over every start of the app and of the phone. */
    static int[] sessions(Context context) {
        List<PackageInstaller.SessionInfo> known = installer(context).getMySessions();
        int[] numbers = new int[known.size()];
        for (int i = 0; i < numbers.length; i++) {
            numbers[i] = known.get(i).getSessionId();
        }
        return numbers;
    }

    /** SHA-256 of what is in a session. Null if it's gone, or somebody still writes to it. */
    static byte[] hash(Context context, int id) throws NoSuchAlgorithmException {
        synchronized (WRITTEN) {
            if (WRITTEN.containsKey(id)) {
                return null;
            }
        }
        MessageDigest hash = MessageDigest.getInstance("SHA-256");
        try (PackageInstaller.Session session = installer(context).openSession(id);
            InputStream file = session.openRead(NAME)) {
            byte[] buffer = new byte[1 << 16];
            for (int length; (length = file.read(buffer)) >= 0;) {
                hash.update(buffer, 0, length);
            }
            return hash.digest();
        } catch (IOException | SecurityException | IllegalStateException e) {
            Log.i("ferristube", "The session " + id + " can't be read: " + e);
            return null;
        }
    }

    /**
     * Hands it to Android, which ends the app if it all works. Once more for the same session, and Android asks again.
     * False if the person has left the app in the meantime.
     */
    static boolean commit(Context context, int id) throws IOException, PackageManager.NameNotFoundException {
        if (!MainActivity.isInFront()) {
            return false;
        }
        Intent answer = new Intent(context, UpdateReceiver.class).setAction(UpdateReceiver.ANSWER);
        int flags = PendingIntent.FLAG_UPDATE_CURRENT;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // Android writes the answer into it.
            flags |= PendingIntent.FLAG_MUTABLE;
        }
        try (PackageInstaller.Session session = installer(context).openSession(id)) {
            memory(context).edit().putLong(FROM, version(context)).commit();
            committed = id;
            session.commit(PendingIntent.getBroadcast(context, id, answer, flags).getIntentSender());
        } catch (IOException | RuntimeException e) {
            forget(context);
            throw e;
        }
        return true;
    }

    static boolean mayInstall(Context context) {
        return context.getPackageManager().canRequestPackageInstalls();
    }

    /** Opens the page of Android's settings where the person allows it. */
    static void askToInstall(Context context) {
        MAIN.post(() -> {
            MainActivity activity = MainActivity.current();
            if (activity == null) {
                tell("", FORBIDDEN);
                return;
            }
            // Without the flag, a video would go into the small window.
            Intent page = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.fromParts("package", context.getPackageName(), null))
                .addFlags(Intent.FLAG_ACTIVITY_NO_USER_ACTION);
            isAsking = true;
            try {
                activity.startActivityForResult(page, REQUEST);
            } catch (ActivityNotFoundException e) {
                isAsking = false;
                Log.w("ferristube", "There is no page to allow installing on", e);
                tell("", FORBIDDEN);
            }
        });
    }

    // From Android, on the main thread

    static void onResult(Context context, int request) {
        if (request == REQUEST && isAsking) {
            isAsking = false;
            tell("", mayInstall(context) ? ALLOWED : FORBIDDEN);
        }
    }

    @SuppressWarnings("deprecation")
    static void onAnswer(Context context, Intent answer) {
        int status = answer.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        String message = answer.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
        Log.i("ferristube", "Android's installer: " + status + " " + message);
        if (status == PackageInstaller.STATUS_SUCCESS) {
            return;
        }
        if (answer.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1) != committed) {
            return;
        }
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            question = answer.getParcelableExtra(Intent.EXTRA_INTENT);
            ask();
        } else {
            question = null;
            isQuestionUp = false;
            forget(context);
            committed = -1;
            if (answer.hasExtra(VERIFICATION)) {
                status = UNVERIFIED;
            }
        }
        tell(message == null ? "" : message, status);
    }

    /** When the person comes back to the app, maybe from the question. */
    static void onFront() {
        if (isQuestionUp) {
            isQuestionUp = false;
            int asked = committed;
            // Android says nothing if the question went away without an answer.
            MAIN.postDelayed(() -> {
                if (asked == committed && !isQuestionUp && MainActivity.isInFront()) {
                    tell("", UNANSWERED);
                }
            }, PATIENCE_MILLIS);
        }
        ask();
    }

    private static void ask() {
        if (question == null || !MainActivity.isInFront()) {
            return;
        }
        Intent asked = question;
        question = null;
        try {
            MainActivity.current().startActivity(asked.addFlags(Intent.FLAG_ACTIVITY_NO_USER_ACTION));
            isQuestionUp = true;
        } catch (ActivityNotFoundException | SecurityException e) {
            Log.w("ferristube", "Android's question can't be shown", e);
            tell("", PackageInstaller.STATUS_FAILURE);
        }
    }

    /** The first thing that runs in the new version. Android has closed the old one and doesn't open it again. */
    static void onReplaced(Context context) {
        long from = memory(context).getLong(FROM, Long.MAX_VALUE);
        forget(context);
        try {
            if (version(context) <= from) {
                return;
            }
        } catch (PackageManager.NameNotFoundException e) {
            return;
        }
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        manager.createNotificationChannel(
            new NotificationChannel(CHANNEL, "Updates", NotificationManager.IMPORTANCE_DEFAULT));
        manager.notify(NOTIFICATION, new Notification.Builder(context, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_download_done)
            .setContentTitle("FerrisTube is up to date")
            .setContentText("Tap to open it.")
            .setContentIntent(Playback.openApp(context, NOTIFICATION, null))
            .setAutoCancel(true)
            .build());
    }

    /** The app is open, so nobody has to be told any more. */
    static void onOpened(Context context) {
        context.getSystemService(NotificationManager.class).cancel(NOTIFICATION);
    }

    private static void tell(String text, int number) {
        if (isHeard) {
            Events.happened(Events.UPDATES, text, number);
        }
    }

    private static SharedPreferences memory(Context context) {
        return context.getSharedPreferences(MEMORY, Context.MODE_PRIVATE);
    }

    private static void forget(Context context) {
        memory(context).edit().remove(FROM).commit();
    }

    private static long version(Context context) throws PackageManager.NameNotFoundException {
        PackageInfo info = context.getPackageManager().getPackageInfo(context.getPackageName(), 0);
        return info.getLongVersionCode();
    }
}
