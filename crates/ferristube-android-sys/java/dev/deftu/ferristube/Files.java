package dev.deftu.ferristube;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/** The phone's own pages for picking a file and for saving one. */
final class Files {
    private static final int REQUEST = 70;
    private static final int SAVE = 71;
    // What the number of the event says.
    private static final int NOTHING = 0;
    private static final int COPY = 1;
    private static final int TROUBLE = 2;

    /** False again if Android has ended the app behind the picker. Nobody waits for the file any more then. */
    private static boolean isPicking;
    /** What is about to be saved. Also gone with the app. */
    private static String toSave;

    private Files() {}

    static void pick(Context context) {
        new Handler(Looper.getMainLooper()).post(() -> {
            MainActivity activity = MainActivity.current();
            if (activity == null) {
                Events.happened(Events.PICKED, "", NOTHING);
                return;
            }
            // Android knows no kind for these files, so the picker can't show only them. Without the flag, a video would
            // go into the small window.
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                .setType("*/*").addFlags(Intent.FLAG_ACTIVITY_NO_USER_ACTION);
            isPicking = true;
            try {
                activity.startActivityForResult(intent, REQUEST);
            } catch (ActivityNotFoundException e) {
                isPicking = false;
                Log.w("ferristube", "There is no file picker", e);
                Events.happened(Events.PICKED, "This phone has no app to pick files with.", TROUBLE);
            }
        });
    }

    static void save(Context context, String path, String name) {
        new Handler(Looper.getMainLooper()).post(() -> {
            MainActivity activity = MainActivity.current();
            if (activity == null) {
                Events.happened(Events.SAVED, "", NOTHING);
                return;
            }
            Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                .setType("text/plain").putExtra(Intent.EXTRA_TITLE, name)
                .addFlags(Intent.FLAG_ACTIVITY_NO_USER_ACTION);
            toSave = path;
            try {
                activity.startActivityForResult(intent, SAVE);
            } catch (ActivityNotFoundException e) {
                toSave = null;
                Log.w("ferristube", "There is no page to save files with", e);
                Events.happened(Events.SAVED, "this phone has no app to save files with", TROUBLE);
            }
        });
    }

    private static void onPlace(Context context, int result, Intent intent) {
        String path = toSave;
        toSave = null;
        Uri place = result == Activity.RESULT_OK && intent != null ? intent.getData() : null;
        if (place == null || path == null) {
            Events.happened(Events.SAVED, "", NOTHING);
            return;
        }
        new Thread(() -> {
            try (InputStream from = new FileInputStream(path);
                    OutputStream to = context.getContentResolver().openOutputStream(place, "wt")) {
                byte[] part = new byte[1 << 16];
                for (int count = from.read(part); count >= 0; count = from.read(part)) {
                    to.write(part, 0, count);
                }
                to.flush();
                Events.happened(Events.SAVED, "", COPY);
            } catch (IOException | RuntimeException e) {
                Log.w("ferristube", "The file wasn't saved", e);
                Events.happened(Events.SAVED, "the file can't be written there", TROUBLE);
            }
        }, "file").start();
    }

    static void onResult(Context context, int request, int result, Intent intent) {
        if (request == SAVE) {
            onPlace(context, result, intent);
            return;
        }
        if (request != REQUEST) {
            return;
        }
        boolean isAwaited = isPicking;
        isPicking = false;
        Uri link = result == Activity.RESULT_OK && intent != null ? intent.getData() : null;
        if (link == null) {
            if (isAwaited) {
                Events.happened(Events.PICKED, "", NOTHING);
            }
            return;
        }
        if (!isAwaited) {
            Links.receive(context, link);
            return;
        }
        new Thread(() -> {
            try {
                File file = Links.copy(context, link);
                if (file == null) {
                    Events.happened(Events.PICKED, "This isn't a FerrisTube extension.", TROUBLE);
                } else {
                    Events.happened(Events.PICKED, file.getPath(), COPY);
                }
            } catch (IOException | RuntimeException e) {
                Log.w("ferristube", "The picked file can't be read", e);
                Events.happened(Events.PICKED, "This file can't be read.", TROUBLE);
            }
        }, "file").start();
    }
}
