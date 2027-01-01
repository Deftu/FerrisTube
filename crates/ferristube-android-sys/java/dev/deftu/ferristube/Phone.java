package dev.deftu.ferristube;

import android.Manifest;
import android.app.ActivityManager;
import android.app.AlertDialog;
import android.app.ApplicationExitInfo;
import android.app.LocaleManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.content.res.Resources;
import android.net.ConnectivityManager;
import android.os.BatteryManager;
import android.os.Build;
import android.provider.Settings;
import android.text.Html;
import android.text.format.DateFormat;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.text.SimpleDateFormat;
import java.util.GregorianCalendar;
import java.util.List;
import java.util.Locale;

/** Questions about the phone and its settings. */
final class Phone {
    private Phone() {}

    static boolean isOnBattery(Context context) {
        Intent battery = context.registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        return battery != null && battery.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) == 0;
    }

    /** The app has no window of its own then, so Android has to show it. */
    static void sayCannotDraw(Context context) {
        MainActivity.onScreen(activity -> {
            activity.giveUpDrawing();
            new AlertDialog.Builder(activity)
                .setTitle("FerrisTube doesn't run on this phone")
                .setMessage("It needs Vulkan or OpenGL ES 3 to draw, and this phone has neither.")
                .setPositiveButton("Close", null)
                .setOnDismissListener(dialog -> activity.finish())
                .show();
        });
    }

    /** Also true for a hotspot that the person marked as metered. */
    static boolean isOnMobileData(Context context) {
        ConnectivityManager network = context.getSystemService(ConnectivityManager.class);
        return network != null && network.isActiveNetworkMetered();
    }

    static boolean areAnimationsOn(Context context) {
        return Settings.Global.getFloat(context.getContentResolver(), Settings.Global.ANIMATOR_DURATION_SCALE, 1) > 0;
    }

    /** Like "5 Mar 2007", in the person's language and order. */
    static String writeDate(Context context, int year, int month, int day) {
        Locale locale = context.getResources().getConfiguration().getLocales().get(0);
        String pattern = DateFormat.getBestDateTimePattern(locale, "dMMMy");
        return new SimpleDateFormat(pattern, locale).format(new GregorianCalendar(year, month - 1, day).getTime());
    }

    /** What the person speaks, the most wanted first. What they chose for this app alone comes before the rest. */
    static String languages(Context context) {
        String all = Resources.getSystem().getConfiguration().getLocales().toLanguageTags();
        LocaleManager manager =
                Build.VERSION.SDK_INT >= 33 ? context.getSystemService(LocaleManager.class) : null;
        return manager == null ? all : manager.getApplicationLocales().toLanguageTags() + "," + all;
    }

    /** The one from the settings, or else the model. */
    static String deviceName(Context context) {
        String name = Settings.Global.getString(context.getContentResolver(), Settings.Global.DEVICE_NAME);
        return name == null || name.trim().isEmpty() ? Build.MODEL : name;
    }

    /** How the app ended the last time: when, whether by a crash or a freeze, and in the next line why. Nothing before Android 11. */
    static String lastEnd(Context context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            return null;
        }
        List<ApplicationExitInfo> ends =
            context.getSystemService(ActivityManager.class).getHistoricalProcessExitReasons(null, 0, 1);
        if (ends.isEmpty()) {
            return null;
        }
        ApplicationExitInfo end = ends.get(0);
        String why = crash(end.getReason());
        String words = why == null ? "Android's reason " + end.getReason() : why;
        boolean isFreeze = end.getReason() == ApplicationExitInfo.REASON_ANR;
        return end.getTimestamp() + " " + (why == null ? "usual" : isFreeze ? "freeze" : "crash") + "\n"
            + words + ", status " + end.getStatus() + ", " + end.getDescription();
    }

    private static String crash(int reason) {
        switch (reason) {
            case ApplicationExitInfo.REASON_CRASH:
                return "an error in Java";
            case ApplicationExitInfo.REASON_CRASH_NATIVE:
                return "native code crashed";
            case ApplicationExitInfo.REASON_ANR:
                return "the app didn't answer any more";
            case ApplicationExitInfo.REASON_INITIALIZATION_FAILURE:
                return "the app couldn't start";
            default:
                return null;
        }
    }

    /** The names of the licences in the package, one on each line. */
    static String licences(Context context) throws IOException {
        return String.join("\n", context.getAssets().list("licenses"));
    }

    /** One of them as plain text. */
    static String licence(Context context, String name) throws IOException {
        try (InputStream file = context.getAssets().open("licenses/" + name)) {
            ByteArrayOutputStream text = new ByteArrayOutputStream();
            byte[] part = new byte[1 << 16];
            for (int count = file.read(part); count >= 0; count = file.read(part)) {
                text.write(part, 0, count);
            }
            String whole = new String(text.toByteArray(), StandardCharsets.UTF_8);
            return name.endsWith(".html") ? Html.fromHtml(whole, Html.FROM_HTML_MODE_LEGACY).toString() : whole;
        }
    }

    static String filesFolder(Context context) {
        return context.getFilesDir().getPath();
    }

    static String cacheFolder(Context context) {
        return context.getCacheDir().getPath();
    }

    static boolean mayUseMicrophone(Context context) {
        return context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED;
    }

    static void askForMicrophone(Context context) {
        MainActivity.onScreen(
            activity -> activity.requestPermissions(new String[] {Manifest.permission.RECORD_AUDIO}, 0));
    }

    /** Where the person can let this app open links. Android leaves that off for sites that don't belong to the app. */
    static void openLinkSettings(Context context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            openAppSettings(context);
            return;
        }
        context.startActivity(new Intent(Settings.ACTION_APP_OPEN_BY_DEFAULT_SETTINGS,
            android.net.Uri.fromParts("package", context.getPackageName(), null))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
    }

    /** Whether Android itself shows what was copied. */
    static boolean showsCopies(Context context) {
        return Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU;
    }

    /** For a screen reader. Without one, nothing happens. */
    static void announce(Context context, String text) {
        MainActivity.onScreen(activity -> activity.getWindow().getDecorView().announceForAccessibility(text));
    }

    /** The page of Android's settings where the person can allow what they refused before. */
    static void openAppSettings(Context context) {
        context.startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
            android.net.Uri.fromParts("package", context.getPackageName(), null))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
    }
}
