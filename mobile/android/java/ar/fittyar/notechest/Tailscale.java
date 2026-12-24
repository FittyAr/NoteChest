package ar.fittyar.notechest;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.ConnectivityManager;
import android.net.LinkAddress;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;

import java.net.Inet4Address;

/** The Tailscale app of the phone, for those who reach their devices through it. */
public final class Tailscale {
    private static final String APP = "com.tailscale.ipn";
    /** Its own way for other apps to connect it. It opens its screen if it needs the user. */
    private static final String CONNECT = APP + ".CONNECT_VPN";

    private Tailscale() { }

    /** "=" if a VPN with an address of Tailscale (100.64.0.0/10) is on. */
    @SuppressWarnings("deprecation") // The callbacks that replace it are for watching all the time.
    public static String on(Activity activity, String unused) {
        ConnectivityManager networks = activity.getSystemService(ConnectivityManager.class);
        for (Network network : networks.getAllNetworks()) {
            NetworkCapabilities what = networks.getNetworkCapabilities(network);
            LinkProperties link = networks.getLinkProperties(network);
            if (what == null || link == null
                    || !what.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) continue;
            for (LinkAddress address : link.getLinkAddresses()) {
                if (!(address.getAddress() instanceof Inet4Address)) continue;
                byte[] ip = address.getAddress().getAddress();
                if (ip[0] == 100 && (ip[1] & 0xC0) == 64) return "=";
            }
        }
        return null;
    }

    /** Returns null, or what failed. */
    public static String connect(Activity activity, String unused) {
        try {
            activity.startActivity(new Intent(CONNECT).setPackage(APP)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            return null;
        } catch (ActivityNotFoundException | SecurityException old) {
            // Versions without it: the user connects it there.
        }
        Intent open = activity.getPackageManager().getLaunchIntentForPackage(APP);
        if (open == null) return "not installed";
        try {
            activity.startActivity(open);
            return null;
        } catch (RuntimeException error) {
            return error.toString();
        }
    }
}
