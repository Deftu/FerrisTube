package dev.deftu.ferristube;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Hears from Android how the installation of a new version goes. Android also starts the app for that. */
public final class UpdateReceiver extends BroadcastReceiver {
    static final String ANSWER = "dev.deftu.ferristube.INSTALLER_ANSWERED";

    @Override
    public void onReceive(Context context, Intent intent) {
        if (Intent.ACTION_MY_PACKAGE_REPLACED.equals(intent.getAction())) {
            Updates.onReplaced(context);
        } else if (ANSWER.equals(intent.getAction())) {
            Updates.onAnswer(context, intent);
        }
    }
}
