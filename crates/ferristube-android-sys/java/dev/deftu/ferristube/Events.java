package dev.deftu.ferristube;

/** What the Rust side hears about. The numbers are those of {@code events.rs}. */
final class Events {
    static final int LINK = 0;
    static final int NOTIFICATION = 1;
    static final int MEDIA = 2;
    static final int PICTURE_IN_PICTURE = 3;
    static final int NETWORK = 4;
    static final int DOWNLOADS = 5;
    static final int LOCAL_NETWORK = 6;
    static final int FACING = 7;
    static final int LISTENING = 8;
    static final int PICKED = 9;
    static final int UPDATES = 10;
    static final int SAVED = 11;

    private Events() {}

    static native void happened(int topic, String text, long number);
}
