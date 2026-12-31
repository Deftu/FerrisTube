package dev.deftu.ferristube;

import android.content.ActivityNotFoundException;
import android.content.ComponentName;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import android.util.Log;
import android.util.Patterns;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.regex.Matcher;

/** Links and files that go from other apps to this one, and links that go the other way. */
final class Links {
    private static final String EXTENSION = ".ferristube";
    /** Larger than any extension may be. */
    private static final long LARGEST_FILE = 64L << 20;

    private Links() {}

    static void receive(Context context, Intent intent) {
        if (intent == null || intent.getAction() == null
            || (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) {
            return;
        }
        if (Intent.ACTION_VIEW.equals(intent.getAction())) {
            receive(context, intent.getData());
        } else if (Intent.ACTION_SEND.equals(intent.getAction())) {
            Uri file = stream(intent);
            if (file != null) {
                receive(context, file);
                return;
            }
            // YouTube's app and most others share a title and the link behind it.
            Matcher link = Patterns.WEB_URL.matcher(String.valueOf(intent.getCharSequenceExtra(Intent.EXTRA_TEXT)));
            if (link.find()) {
                Events.happened(Events.LINK, link.group(), 0);
            }
        }
    }

    @SuppressWarnings("deprecation")
    private static Uri stream(Intent intent) {
        return intent.getParcelableExtra(Intent.EXTRA_STREAM);
    }

    static void receive(Context context, Uri link) {
        if (link == null) {
            return;
        }
        if (!ContentResolver.SCHEME_CONTENT.equals(link.getScheme())) {
            if (!ContentResolver.SCHEME_FILE.equals(link.getScheme())) {
                Events.happened(Events.LINK, link.toString(), 0);
            }
            return;
        }
        // Reading it can take a while, and the right to do so goes with the activity.
        new Thread(() -> {
            try {
                File file = copy(context, link);
                // Of a file of another kind, the app only hears its name.
                Events.happened(Events.LINK, file == null ? "/" + name(context, link) : file.getPath(), 0);
            } catch (IOException | RuntimeException e) {
                Log.w("ferristube", "A file from another app can't be read", e);
                // Nothing is there, which the app then says.
                Events.happened(Events.LINK, new File(context.getCacheDir(), "unreadable" + EXTENSION).getPath(), 0);
            }
        }, "file").start();
    }

    /** Null if it's no file for this app. */
    static File copy(Context context, Uri link) throws IOException {
        String name = name(context, link);
        if (!name.toLowerCase(Locale.ROOT).endsWith(EXTENSION)) {
            Log.w("ferristube", "Another app sent a file of another kind");
            return null;
        }
        File folder = new File(context.getCacheDir(), "received");
        if (!folder.isDirectory() && !folder.mkdirs()) {
            throw new IOException("there is no place for it");
        }
        File file = new File(folder, name);
        try (InputStream input = context.getContentResolver().openInputStream(link);
            OutputStream output = new FileOutputStream(file)) {
            if (input == null) {
                throw new IOException("the other app is gone");
            }
            byte[] buffer = new byte[1 << 16];
            long total = 0;
            for (int length; (length = input.read(buffer)) >= 0;) {
                total += length;
                if (total > LARGEST_FILE) {
                    throw new IOException("it's too large");
                }
                output.write(buffer, 0, length);
            }
        } catch (IOException e) {
            file.delete();
            throw e;
        }
        return file;
    }

    /** The other app chooses it, so it can hold anything. */
    private static String name(Context context, Uri link) {
        String name = null;
        try (Cursor found = context.getContentResolver().query(link, new String[] {OpenableColumns.DISPLAY_NAME}, null,
            null, null)) {
            if (found != null && found.moveToFirst()) {
                name = found.getString(0);
            }
        }
        if (name == null) {
            name = String.valueOf(link.getLastPathSegment());
        }
        return new File(name.replace('\\', '/')).getName().replaceAll("[^\\p{L}\\p{N}._ -]", "_");
    }

    /** In a browser, also if this app opens such links itself. */
    static void open(Context context, String link) {
        Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(link)).addCategory(Intent.CATEGORY_BROWSABLE)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        // Every browser opens this address, and no other app does.
        Intent any = new Intent(Intent.ACTION_VIEW, Uri.parse("https://example.com")).addCategory(
            Intent.CATEGORY_BROWSABLE);
        PackageManager packages = context.getPackageManager();
        ResolveInfo usual = packages.resolveActivity(any, PackageManager.MATCH_DEFAULT_ONLY);
        List<ComponentName> own = new ArrayList<>();
        own.add(new ComponentName(context, MainActivity.class));
        if (usual != null && !"android".equals(usual.activityInfo.packageName)
            && !context.getPackageName().equals(usual.activityInfo.packageName)) {
            intent.setPackage(usual.activityInfo.packageName);
        }
        try {
            context.startActivity(intent);
        } catch (ActivityNotFoundException e) {
            intent.setPackage(null);
            context.startActivity(chooser(intent, null).putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS,
                own.toArray(new ComponentName[0])));
        }
    }

    static void share(Context context, String title, String text) {
        Intent intent = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text);
        if (title != null) {
            intent.putExtra(Intent.EXTRA_SUBJECT, title).putExtra(Intent.EXTRA_TITLE, title);
        }
        context.startActivity(chooser(intent, title));
    }

    private static Intent chooser(Intent intent, String title) {
        return Intent.createChooser(intent, title).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
    }
}
