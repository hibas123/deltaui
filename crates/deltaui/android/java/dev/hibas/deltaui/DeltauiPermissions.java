package dev.hibas.deltaui;

import android.app.Activity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Build;
import android.provider.Settings;

/** Runtime permissions, for {@code deltaui::permission}. */
public final class DeltauiPermissions {
    private DeltauiPermissions() {}

    /** Whether the runtime permission {@code name} (a {@code android.permission.*}) is granted. */
    public static boolean has(Activity activity, String name) {
        if (Build.VERSION.SDK_INT < 23) {
            return true;
        }
        return activity.checkSelfPermission(name) == PackageManager.PERMISSION_GRANTED;
    }

    /**
     * Shows the system dialog for {@code name}. The answer reaches Rust as a "permission" event
     * from {@code DeltauiActivity.onRequestPermissionsResult}.
     */
    public static void request(Activity activity, String name) {
        if (Build.VERSION.SDK_INT < 23) {
            return;
        }
        activity.requestPermissions(new String[] { name }, DeltauiActivity.PERMISSION_REQUEST);
    }

    /** Opens this app's page in the system settings (for a permission the user denied for good). */
    public static void openAppSettings(Activity activity) {
        Intent i = new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS);
        i.setData(android.net.Uri.parse("package:" + activity.getPackageName()));
        i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        activity.startActivity(i);
    }
}
