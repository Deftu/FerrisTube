package dev.deftu.ferristube;

/** What the Rust side hears about. The numbers are those of {@code events.rs}. */
final class Events {
    static final int LINK = 0;
    static final int NOTIFICATION = 1;
    static final int MEDIA = 2;
    static final int PICTURE_IN_PICTURE = 3;

    private Events() {}

    static native void happened(int topic, String text, long number);
}
