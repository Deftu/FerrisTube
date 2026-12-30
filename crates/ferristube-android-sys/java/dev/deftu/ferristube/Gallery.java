package dev.deftu.ferristube;

import android.content.ContentResolver;
import android.content.ContentUris;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.provider.MediaStore;
import android.webkit.MimeTypeMap;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/** The phone's own folders for videos and music, which other apps show too. */
final class Gallery {
    private static final String FOLDER = "/FerrisTube";

    private Gallery() {}

    private static Uri collection(boolean isVideo) {
        String volume = MediaStore.VOLUME_EXTERNAL_PRIMARY;
        return isVideo ? MediaStore.Video.Media.getContentUri(volume) : MediaStore.Audio.Media.getContentUri(volume);
    }

    /** Android refuses a kind that doesn't belong into the folder. */
    private static String kind(String name, boolean isVideo) {
        String kind = MimeTypeMap.getSingleton()
            .getMimeTypeFromExtension(name.substring(name.lastIndexOf('.') + 1));
        String wanted = isVideo ? "video/" : "audio/";
        return kind != null && kind.startsWith(wanted) ? kind
            : name.endsWith(".mkv") ? "video/x-matroska"
            : name.endsWith(".mka") ? "audio/x-matroska"
            : name.endsWith(".opus") ? "audio/ogg" : wanted + "mp4";
    }

    /** Copies the file, which takes a while. Nobody else sees it before it's whole. Returns the name it got. */
    static String save(Context context, String path, String name, boolean isVideo) throws IOException {
        ContentResolver resolver = context.getContentResolver();
        ContentValues about = new ContentValues();
        about.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
        about.put(MediaStore.MediaColumns.MIME_TYPE, kind(name, isVideo));
        about.put(MediaStore.MediaColumns.RELATIVE_PATH,
            (isVideo ? Environment.DIRECTORY_MOVIES : Environment.DIRECTORY_MUSIC) + FOLDER);
        about.put(MediaStore.MediaColumns.IS_PENDING, 1);
        Uri file = resolver.insert(collection(isVideo), about);
        if (file == null) {
            throw new IOException("Android has no place for it");
        }
        try {
            try (InputStream input = new FileInputStream(path); OutputStream output = resolver.openOutputStream(file)) {
                if (output == null) {
                    throw new IOException("Android didn't open the file");
                }
                byte[] buffer = new byte[1 << 18];
                for (int length; (length = input.read(buffer)) >= 0;) {
                    output.write(buffer, 0, length);
                }
            }
            ContentValues done = new ContentValues();
            done.put(MediaStore.MediaColumns.IS_PENDING, 0);
            if (resolver.update(file, done, null, null) != 1) {
                throw new IOException("Android didn't keep the file");
            }
        } catch (IOException | RuntimeException e) {
            resolver.delete(file, null, null);
            throw e;
        }
        try (Cursor found = resolver.query(file, new String[] {MediaStore.MediaColumns.DISPLAY_NAME}, null, null,
            null)) {
            return found != null && found.moveToFirst() ? found.getString(0) : name;
        }
    }

    /** Removes what a copy left behind that never ended, because the phone or the app went off. */
    static void tidy(Context context) {
        tidy(context.getContentResolver(), collection(true));
        tidy(context.getContentResolver(), collection(false));
    }

    @SuppressWarnings("deprecation")
    private static void tidy(ContentResolver resolver, Uri collection) {
        // An app only ever sees its own unfinished files.
        String unfinished = MediaStore.MediaColumns.IS_PENDING + "=1";
        String[] columns = {MediaStore.MediaColumns._ID};
        Cursor found;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Bundle wanted = new Bundle();
            wanted.putInt(MediaStore.QUERY_ARG_MATCH_PENDING, MediaStore.MATCH_ONLY);
            wanted.putString(ContentResolver.QUERY_ARG_SQL_SELECTION, unfinished);
            found = resolver.query(collection, columns, wanted, null);
        } else {
            found = resolver.query(MediaStore.setIncludePending(collection), columns, unfinished, null, null);
        }
        if (found == null) {
            return;
        }
        try (Cursor files = found) {
            while (files.moveToNext()) {
                resolver.delete(ContentUris.withAppendedId(collection, files.getLong(0)), null, null);
            }
        }
    }
}
