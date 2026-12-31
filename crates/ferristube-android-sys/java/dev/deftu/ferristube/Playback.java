package dev.deftu.ferristube;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;

/**
 * What plays, for Android: the notification, the lock screen, headsets and watches. Also who may make sound. All of it
 * runs on the main thread.
 */
final class Playback {
    static final int NOTIFICATION = 1;
    private static final String CHANNEL = "playback";
    private static final int LARGEST_PICTURE = 512;

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static Playback current;
    /** Asked for by the app, whether or not something plays already. */
    private static boolean isInBackground;

    private final Context context;
    private final MediaSession session;
    private final AudioManager audio;
    private final AudioFocusRequest focus;
    private final BroadcastReceiver unplugged = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            pause("lost", 0);
        }
    };
    private boolean hasFocus;
    private boolean listensForUnplugging;
    /** Whether another app only wants to be heard for a moment, as with a call. */
    private boolean isInterrupted;
    private boolean isPlaying;
    private String picturePath;
    private Bitmap picture;
    private MediaMetadata metadata;
    private PlaybackState state;

    private Playback(Context context) {
        this.context = context;
        audio = context.getSystemService(AudioManager.class);
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build())
            .setOnAudioFocusChangeListener(this::focusChanged, MAIN)
            .build();
        session = new MediaSession(context, "FerrisTube");
        session.setCallback(new Commands(), MAIN);
        session.setSessionActivity(openApp(context, 0, null));
    }

    private static void tell(String command, long number) {
        Events.happened(Events.MEDIA, command, number);
    }

    /** Not by the person. The reason only matters to an app that wants to go on by itself. */
    private static void pause(String reason, long number) {
        if (Ears.areWatched()) {
            Ears.tell(reason, number);
        } else {
            tell("pause", 0);
        }
    }

    private static void run(Runnable work) {
        MAIN.post(() -> {
            try {
                work.run();
            } catch (RuntimeException e) {
                // Android refuses some of it to apps in the background, which must not end the app.
                Log.w("ferristube", "Android refused something about what plays", e);
            }
        });
    }

    static PendingIntent openApp(Context context, int request, String notification) {
        Intent intent = new Intent(context, MainActivity.class)
            .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        if (notification != null) {
            intent.putExtra(Notices.PRESSED, notification);
        }
        return PendingIntent.getActivity(context, request, intent,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    // From the Rust side

    static void show(Context context, String title, String artist, String picture, long duration, long position,
        float speed, boolean isPlaying, boolean canGoBack, boolean canGoForward) {
        run(() -> {
            if (current == null) {
                current = new Playback(context);
            }
            current.update(title, artist, picture, duration, position, speed, isPlaying, canGoBack, canGoForward);
        });
    }

    static void setInBackground(Context context, boolean isWanted) {
        run(() -> {
            isInBackground = isWanted;
            if (current != null) {
                current.updateService();
            }
        });
    }

    static void close(Context context) {
        run(() -> {
            if (current != null) {
                current.end();
                current = null;
            }
        });
    }

    /** For the service. Null when it isn't needed any more. */
    static Notification notification() {
        return current == null || current.metadata == null || !isInBackground ? null
            : current.makeNotification();
    }

    private void update(String title, String artist, String path, long duration, long position, float speed,
        boolean isPlaying, boolean canGoBack, boolean canGoForward) {
        if (path == null ? picturePath != null : !path.equals(picturePath)) {
            picturePath = path;
            picture = path == null ? null : read(path);
        }
        MediaMetadata.Builder about = new MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, duration);
        if (picture != null) {
            about.putBitmap(MediaMetadata.METADATA_KEY_ART, picture);
        }
        metadata = about.build();
        session.setMetadata(metadata);

        long actions = PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE
            | PlaybackState.ACTION_STOP;
        // A live stream has no length, and no places to go to.
        actions |= duration > 0 ? PlaybackState.ACTION_SEEK_TO : 0;
        actions |= canGoBack ? PlaybackState.ACTION_SKIP_TO_PREVIOUS : 0;
        actions |= canGoForward ? PlaybackState.ACTION_SKIP_TO_NEXT : 0;
        state = new PlaybackState.Builder().setActions(actions)
            .setState(isPlaying ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED, position,
                isPlaying ? speed : 0)
            .build();
        session.setPlaybackState(state);
        session.setActive(true);
        setPlaying(isPlaying);
        updateService();
    }

    private static Bitmap read(String path) {
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(path, options);
        int side = Math.max(options.outWidth, options.outHeight);
        options.inJustDecodeBounds = false;
        options.inSampleSize = Math.max(1, side / LARGEST_PICTURE);
        return BitmapFactory.decodeFile(path, options);
    }

    private void setPlaying(boolean isPlaying) {
        if (this.isPlaying == isPlaying) {
            return;
        }
        this.isPlaying = isPlaying;
        if (isPlaying) {
            isInterrupted = false;
            if (!hasFocus) {
                hasFocus = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
                if (!hasFocus) {
                    pause("interrupted", 1);
                }
            }
            listenForUnplugging(true);
        } else {
            listenForUnplugging(false);
            if (!isInterrupted) {
                giveBackFocus();
            }
        }
    }

    private void giveBackFocus() {
        if (hasFocus) {
            audio.abandonAudioFocusRequest(focus);
            hasFocus = false;
        }
    }

    private void listenForUnplugging(boolean listens) {
        if (listensForUnplugging == listens) {
            return;
        }
        listensForUnplugging = listens;
        if (listens) {
            context.registerReceiver(unplugged, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
        } else {
            context.unregisterReceiver(unplugged);
        }
    }

    private void focusChanged(int change) {
        switch (change) {
            case AudioManager.AUDIOFOCUS_GAIN:
                if (isInterrupted) {
                    isInterrupted = false;
                    if (Ears.areWatched()) {
                        Ears.tell("interrupted", 0);
                        // It may stay paused, if the headphones have gone meanwhile.
                        run(this::updateService);
                    } else {
                        tell("play", 0);
                    }
                }
                break;
            case AudioManager.AUDIOFOCUS_LOSS:
                hasFocus = false;
                isInterrupted = false;
                pause("interrupted", 1);
                // If it was paused already, nothing else tells the service that this pause can take long.
                run(this::updateService);
                break;
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                isInterrupted = isPlaying;
                pause("interrupted", 1);
                break;
            default:
                // Android makes the sound quieter by itself while another app says something short.
                break;
        }
    }

    private void updateService() {
        if (!isInBackground || metadata == null) {
            PlaybackService.end();
        } else if (!PlaybackService.refresh()) {
            // Android 12 and later refuse this once the app is in the background. So it starts with the first sound, and
            // stays through pauses and from one video to the next.
            context.startForegroundService(new Intent(context, PlaybackService.class));
        }
    }

    static boolean isInterrupted() {
        return current != null && current.isInterrupted;
    }

    static boolean isAnythingPlaying() {
        return current != null && current.isPlaying;
    }

    private Notification makeNotification() {
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        NotificationChannel channel =
            new NotificationChannel(CHANNEL, "Playback", NotificationManager.IMPORTANCE_LOW);
        channel.setShowBadge(false);
        manager.createNotificationChannel(channel);
        Notification.Builder builder = new Notification.Builder(context, CHANNEL)
            .setSmallIcon(isPlaying ? android.R.drawable.ic_media_play : android.R.drawable.ic_media_pause)
            .setContentTitle(metadata.getString(MediaMetadata.METADATA_KEY_TITLE))
            .setContentText(metadata.getString(MediaMetadata.METADATA_KEY_ARTIST))
            .setContentIntent(openApp(context, 0, null))
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setOngoing(isPlaying)
            .setShowWhen(false);
        if (picture != null) {
            builder.setLargeIcon(picture);
        }
        // Android 13 and later take the buttons from the session.
        long actions = state.getActions();
        int count = 0;
        if ((actions & PlaybackState.ACTION_SKIP_TO_PREVIOUS) != 0) {
            builder.addAction(button("previous", "Previous", android.R.drawable.ic_media_previous));
            count++;
        }
        builder.addAction(isPlaying ? button("pause", "Pause", android.R.drawable.ic_media_pause)
            : button("play", "Play", android.R.drawable.ic_media_play));
        count++;
        if ((actions & PlaybackState.ACTION_SKIP_TO_NEXT) != 0) {
            builder.addAction(button("next", "Next", android.R.drawable.ic_media_next));
            count++;
        }
        int[] shown = new int[count];
        for (int i = 0; i < count; i++) {
            shown[i] = i;
        }
        builder.setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken())
            .setShowActionsInCompactView(shown));
        return builder.build();
    }

    private Notification.Action button(String command, String label, int icon) {
        Intent intent = new Intent(context, PlaybackService.class).setAction(command);
        PendingIntent pressed = PendingIntent.getService(context, 0, intent, PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Action.Builder(android.graphics.drawable.Icon.createWithResource("android", icon), label,
            pressed).build();
    }

    static void pressed(String command) {
        tell(command, 0);
    }

    private void end() {
        metadata = null;
        isInterrupted = false;
        setPlaying(false);
        // It's still held if a call has paused the video. The next one would be paused by what Android says about it.
        giveBackFocus();
        updateService();
        session.setActive(false);
        session.release();
    }

    private static final class Commands extends MediaSession.Callback {
        @Override
        public void onPlay() {
            tell("play", 0);
        }

        @Override
        public void onPause() {
            tell("pause", 0);
        }

        @Override
        public void onStop() {
            tell("stop", 0);
        }

        @Override
        public void onSkipToNext() {
            tell("next", 0);
        }

        @Override
        public void onSkipToPrevious() {
            tell("previous", 0);
        }

        @Override
        public void onSeekTo(long position) {
            tell("seek", position);
        }
    }
}
