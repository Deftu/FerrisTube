package dev.deftu.ferristube;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.LinkAddress;
import android.net.LinkProperties;
import android.net.NetworkCapabilities;
import android.net.wifi.WifiManager;
import java.net.InetAddress;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;

/** The network around the phone, where the person's computers can be. */
final class LocalNetwork {
    private static Watcher watcher;
    private static WifiManager.MulticastLock hearing;

    private LocalNetwork() {}

    static synchronized void watch(Context context) {
        if (watcher != null) {
            return;
        }
        ConnectivityManager connections = context.getSystemService(ConnectivityManager.class);
        watcher = new Watcher();
        // Android says nothing about a connection that isn't there.
        if (connections.getActiveNetwork() == null) {
            watcher.tell(Collections.emptySet());
        }
        // Everything the app sends goes to this one, so a Wi-Fi beside it doesn't count.
        connections.registerDefaultNetworkCallback(watcher);
    }

    /**
     * Without this lock, a phone's Wi-Fi passes over everything that is meant for all devices, to save the battery. Each
     * call that wants it needs another one that doesn't, as two parts of the app can listen at once.
     */
    static synchronized void hear(Context context, boolean isWanted) {
        if (hearing == null) {
            WifiManager wifi = context.getSystemService(WifiManager.class);
            if (wifi == null) {
                return;
            }
            hearing = wifi.createMulticastLock("ferristube:computers");
        }
        if (isWanted) {
            hearing.acquire();
        } else if (hearing.isHeld()) {
            hearing.release();
        }
    }

    private static final class Watcher extends ConnectivityManager.NetworkCallback {
        private boolean isLocal;
        /** Null until Android has said them, which it does right after it named the network. */
        private Set<InetAddress> addresses;
        private Set<InetAddress> told;

        synchronized void tell(Set<InetAddress> now) {
            if (!now.equals(told)) {
                told = now;
                Events.happened(Events.LOCAL_NETWORK, "", now.isEmpty() ? 0 : 1);
            }
        }

        private void settle() {
            if (addresses != null) {
                tell(isLocal ? addresses : Collections.emptySet());
            }
        }

        @Override
        public synchronized void onAvailable(android.net.Network network) {
            addresses = null;
        }

        @Override
        public synchronized void onCapabilitiesChanged(android.net.Network network, NetworkCapabilities can) {
            isLocal = can.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
                || can.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET);
            settle();
        }

        @Override
        public synchronized void onLinkPropertiesChanged(android.net.Network network, LinkProperties properties) {
            Set<InetAddress> now = new HashSet<>();
            // Not the addresses as Android has them, whose time to live changes all the time.
            for (LinkAddress address : properties.getLinkAddresses()) {
                now.add(address.getAddress());
            }
            addresses = now;
            settle();
        }

        @Override
        public synchronized void onLost(android.net.Network network) {
            addresses = null;
            tell(Collections.emptySet());
        }
    }
}
