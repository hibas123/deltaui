package dev.hibas.deltaui;

import android.app.Activity;
import android.graphics.Rect;
import android.os.Build;
import android.view.DisplayCutout;
import android.view.RoundedCorner;
import android.view.WindowInsets;

import java.util.ArrayList;

/** Camera cutouts and rounded display corners, for {@code deltaui::geometry}. */
public final class DeltauiGeometry {
    private DeltauiGeometry() {}

    /**
     * The display cutouts as {@code left, top, right, bottom} in logical px (dp) per cutout,
     * flattened; empty without one (or before Android 9).
     */
    public static String[] cutouts(Activity activity) {
        ArrayList<String> out = new ArrayList<String>();
        if (Build.VERSION.SDK_INT >= 28) {
            WindowInsets insets = activity.getWindow().getDecorView().getRootWindowInsets();
            DisplayCutout cutout = insets == null ? null : insets.getDisplayCutout();
            float density = activity.getResources().getDisplayMetrics().density;
            if (cutout != null) {
                for (Rect r : cutout.getBoundingRects()) {
                    out.add(String.valueOf(r.left / density));
                    out.add(String.valueOf(r.top / density));
                    out.add(String.valueOf(r.right / density));
                    out.add(String.valueOf(r.bottom / density));
                }
            }
        }
        return out.toArray(new String[0]);
    }

    /**
     * The radii in logical px of the four rounded corners (top left, top right, bottom right,
     * bottom left); 0 for a square one (or before Android 12, which can't tell).
     */
    public static String[] corners(Activity activity) {
        float[] radii = new float[4];
        if (Build.VERSION.SDK_INT >= 31) {
            WindowInsets insets = activity.getWindow().getDecorView().getRootWindowInsets();
            float density = activity.getResources().getDisplayMetrics().density;
            if (insets != null) {
                int[] positions = {
                    RoundedCorner.POSITION_TOP_LEFT, RoundedCorner.POSITION_TOP_RIGHT,
                    RoundedCorner.POSITION_BOTTOM_RIGHT, RoundedCorner.POSITION_BOTTOM_LEFT,
                };
                for (int i = 0; i < 4; i++) {
                    RoundedCorner c = insets.getRoundedCorner(positions[i]);
                    if (c != null) radii[i] = c.getRadius() / density;
                }
            }
        }
        return new String[] {
            String.valueOf(radii[0]), String.valueOf(radii[1]),
            String.valueOf(radii[2]), String.valueOf(radii[3]),
        };
    }
}
