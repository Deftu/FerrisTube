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
import java.io.IOException;

/** The phone's own file picker. */
final class Files {
    private static final int REQUEST = 70;
    // What the number of the event says.
    private static final int NOTHING = 0;
    private static final int COPY = 1;
    private static final int TROUBLE = 2;

    /** False again if Android has ended the app behind the picker. Nobody waits for the file any more then. */
    private static boolean isPicking;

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

    static void onResult(Context context, int request, int result, Intent intent) {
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
