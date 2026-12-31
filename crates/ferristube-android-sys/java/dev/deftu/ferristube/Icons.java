package dev.deftu.ferristube;

import android.content.ComponentName;
import android.content.Context;
import android.content.pm.PackageManager;

/** Which of the app's icons a launcher shows. Each one belongs to an alias of the activity, in the manifest. */
final class Icons {
    /** The first is on in the manifest, and the others are off. */
    private static final String[] ALIASES = {"FerrisTubeIcon", "YouTubeIcon", "ClassicTvIcon"};

    private Icons() {}

    private static ComponentName component(Context context, String alias) {
        return new ComponentName(context, Icons.class.getPackage().getName() + "." + alias);
    }

    private static boolean isOn(Context context, String alias) {
        int state = context.getPackageManager().getComponentEnabledSetting(component(context, alias));
        return state == PackageManager.COMPONENT_ENABLED_STATE_ENABLED
            || (state == PackageManager.COMPONENT_ENABLED_STATE_DEFAULT && alias.equals(ALIASES[0]));
    }

    private static void turn(Context context, String alias, boolean isOn) {
        context.getPackageManager().setComponentEnabledSetting(component(context, alias),
            isOn ? PackageManager.COMPONENT_ENABLED_STATE_ENABLED : PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
            PackageManager.DONT_KILL_APP);
    }

    /** Two are on if a change was cut off. Null if none is. */
    static String current(Context context) {
        for (int index = ALIASES.length - 1; index >= 0; index--) {
            if (isOn(context, ALIASES[index])) {
                return ALIASES[index];
            }
        }
        return null;
    }

    /** The new one first, so that there's never a moment without any. */
    static synchronized void change(Context context, String chosen) {
        if (!isOn(context, chosen)) {
            turn(context, chosen, true);
        }
        for (String alias : ALIASES) {
            if (!alias.equals(chosen) && isOn(context, alias)) {
                turn(context, alias, false);
            }
        }
    }

    static void repair(Context context) {
        String current = current(context);
        change(context, current == null ? ALIASES[0] : current);
    }
}
