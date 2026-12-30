package dev.deftu.ferristube;

import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.net.Uri;
import android.os.Environment;
import android.provider.MediaStore;
import java.io.IOException;
import java.io.OutputStream;

/** The phone's own pictures, where its gallery finds them. An app needs no permission for those it adds. */
final class Pictures {
    private static final String FOLDER = Environment.DIRECTORY_PICTURES + "/FerrisTube";

    private Pictures() {}

    static void save(Context context, String name, byte[] png) throws IOException {
        ContentResolver files = context.getContentResolver();
        ContentValues about = new ContentValues();
        about.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
        about.put(MediaStore.MediaColumns.MIME_TYPE, "image/png");
        about.put(MediaStore.MediaColumns.RELATIVE_PATH, FOLDER);
        about.put(MediaStore.MediaColumns.IS_PENDING, 1);
        Uri place = files.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, about);
        if (place == null) {
            throw new IOException("Android gave no place for the picture");
        }
        try (OutputStream file = files.openOutputStream(place)) {
            if (file == null) {
                throw new IOException("Android didn't open the picture's place");
            }
            file.write(png);
        } catch (IOException | RuntimeException e) {
            files.delete(place, null, null);
            throw e;
        }
        // Until now, no other app sees it.
        about.clear();
        about.put(MediaStore.MediaColumns.IS_PENDING, 0);
        files.update(place, about, null, null);
    }
}
