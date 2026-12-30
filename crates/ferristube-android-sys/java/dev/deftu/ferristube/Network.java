package dev.deftu.ferristube;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.NetworkCapabilities;

/** Tells the Rust side what the phone is connected to. */
final class Network {
    private static final int NONE = 0;
    private static final int COSTS_MONEY = 1;
    private static final int FREE = 2;

    private static Watcher watcher;

    private Network() {}

    static synchronized void watch(Context context) {
        if (watcher != null) {
            return;
        }
        ConnectivityManager connections = context.getSystemService(ConnectivityManager.class);
        watcher = new Watcher();
        // Android says nothing about a connection that isn't there.
        if (connections.getActiveNetwork() == null) {
            watcher.tell();
        }
        connections.registerDefaultNetworkCallback(watcher);
    }

    private static final class Watcher extends ConnectivityManager.NetworkCallback {
        private int kind = NONE;
        /** By the data saver, or because the phone sleeps. */
        private boolean isBlocked;
        private int told = -1;

        private synchronized void tell() {
            int now = isBlocked ? NONE : kind;
            if (now != told) {
                told = now;
                Events.happened(Events.NETWORK, "", now);
            }
        }

        @Override
        public synchronized void onCapabilitiesChanged(android.net.Network network, NetworkCapabilities can) {
            // Some phones call unlimited mobile data free, which isn't what people mean by Wi-Fi.
            boolean isFree = can.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
                && !can.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR);
            kind = isFree ? FREE : COSTS_MONEY;
            tell();
        }

        @Override
        public synchronized void onBlockedStatusChanged(android.net.Network network, boolean isBlocked) {
            this.isBlocked = isBlocked;
            tell();
        }

        @Override
        public synchronized void onLost(android.net.Network network) {
            kind = NONE;
            isBlocked = false;
            tell();
        }
    }
}
