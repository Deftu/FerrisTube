package dev.deftu.ferristube;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

/**
 * What the app's icons start. Nobody sees it. Once an icon is switched off, Android ends everything in the task that it
 * has opened. So this one has a task for itself, and opens the app in another, by its own name.
 */
public final class StartActivity extends Activity {
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        // As from a launcher, or Android would close it on the way back instead of keeping it.
        startActivity(new Intent(this, MainActivity.class).setAction(Intent.ACTION_MAIN)
            .addCategory(Intent.CATEGORY_LAUNCHER).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        finish();
    }
}
