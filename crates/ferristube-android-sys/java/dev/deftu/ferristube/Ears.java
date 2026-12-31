package dev.deftu.ferristube;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.AudioDeviceCallback;
import android.media.AudioDeviceInfo;
import android.media.AudioManager;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;

/**
 * What somebody listens with, and how loud it is. Nothing is registered until the app asks for it. All of it runs on the
 * main thread.
 */
final class Ears {
    /** Sent by Android itself, which has no public names for them. */
    private static final String[] VOLUME_CHANGES = {"android.media.VOLUME_CHANGED_ACTION",
        "android.media.STREAM_MUTE_CHANGED_ACTION", "android.media.STREAM_DEVICES_CHANGED_ACTION"};

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static Headphones headphones;
    private static Volume volume;

    private Ears() {}

    static void watch(Context context, boolean wantsHeadphones, boolean wantsVolume) {
        MAIN.post(() -> {
            AudioManager audio = context.getSystemService(AudioManager.class);
            if (wantsHeadphones && headphones == null) {
                headphones = new Headphones(audio);
                audio.registerAudioDeviceCallback(headphones, MAIN);
            } else if (!wantsHeadphones && headphones != null) {
                audio.unregisterAudioDeviceCallback(headphones);
                headphones = null;
            }
            if (wantsVolume && volume == null) {
                volume = new Volume(audio);
                IntentFilter changes = new IntentFilter();
                for (String change : VOLUME_CHANGES) {
                    changes.addAction(change);
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    context.registerReceiver(volume, changes, Context.RECEIVER_NOT_EXPORTED);
                } else {
                    context.registerReceiver(volume, changes);
                }
            } else if (!wantsVolume && volume != null) {
                context.unregisterReceiver(volume);
                volume = null;
            }
        });
    }

    /** Whether the app wants to know why it has to pause. */
    static boolean areWatched() {
        return headphones != null || volume != null;
    }

    static void tell(String what, long number) {
        Events.happened(Events.LISTENING, what, number);
    }

    private static boolean isHeadphones(AudioDeviceInfo device) {
        if (!device.isSink()) {
            return false;
        }
        switch (device.getType()) {
            case AudioDeviceInfo.TYPE_WIRED_HEADSET:
            case AudioDeviceInfo.TYPE_WIRED_HEADPHONES:
            case AudioDeviceInfo.TYPE_USB_HEADSET:
            case AudioDeviceInfo.TYPE_USB_DEVICE:
            case AudioDeviceInfo.TYPE_BLUETOOTH_A2DP:
            case AudioDeviceInfo.TYPE_HEARING_AID:
            case AudioDeviceInfo.TYPE_BLE_HEADSET:
                return true;
            default:
                return false;
        }
    }

    private static final class Headphones extends AudioDeviceCallback {
        private final AudioManager audio;
        /** Android begins with everything that is there already. */
        private boolean knowsFirst;

        Headphones(AudioManager audio) {
            this.audio = audio;
        }

        @Override
        public void onAudioDevicesAdded(AudioDeviceInfo[] added) {
            boolean hasCome = false;
            for (AudioDeviceInfo device : added) {
                hasCome |= isHeadphones(device);
            }
            if (!knowsFirst || hasCome) {
                tell("headphones", (areThere() ? 1 : 0) | (hasCome && knowsFirst ? 2 : 0));
            }
            knowsFirst = true;
        }

        @Override
        public void onAudioDevicesRemoved(AudioDeviceInfo[] removed) {
            for (AudioDeviceInfo device : removed) {
                if (isHeadphones(device)) {
                    tell("headphones", areThere() ? 1 : 0);
                    return;
                }
            }
        }

        private boolean areThere() {
            for (AudioDeviceInfo device : audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
                if (isHeadphones(device)) {
                    return true;
                }
            }
            return false;
        }
    }

    private static final class Volume extends BroadcastReceiver {
        private final AudioManager audio;
        private boolean isSilent;

        Volume(AudioManager audio) {
            this.audio = audio;
            isSilent = isSilentNow();
        }

        private boolean isSilentNow() {
            return audio.getStreamVolume(AudioManager.STREAM_MUSIC) == 0;
        }

        @Override
        public void onReceive(Context context, Intent intent) {
            boolean isSilent = isSilentNow();
            if (isSilent != this.isSilent) {
                this.isSilent = isSilent;
                tell("silent", isSilent ? 1 : 0);
            }
        }
    }
}
