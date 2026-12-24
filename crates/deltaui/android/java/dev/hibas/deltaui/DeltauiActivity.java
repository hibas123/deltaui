package dev.hibas.deltaui;

import android.annotation.SuppressLint;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.ClipData;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Parcelable;
import android.view.Display;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.View;
import android.view.WindowManager;
import android.view.WindowInsetsController;
import android.provider.OpenableColumns;
import android.system.ErrnoException;
import android.system.Os;
import android.webkit.MimeTypeMap;

import com.google.androidgamesdk.GameActivity;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;

/**
 * {@link GameActivity} plus what deltaui needs from Java: the system's document pickers (the
 * Storage Access Framework). Apps extend this instead of {@code GameActivity}:
 *
 * <pre>
 * public class MainActivity extends DeltauiActivity {
 *     static { System.loadLibrary("my_app"); }
 * }
 * </pre>
 *
 * The Rust side calls the {@code deltaui*} methods through JNI and polls for the result.
 */
public class DeltauiActivity extends GameActivity {
    /** The last picker's answer: {request, "1" if chosen, uri, uri, ...}; null when none. */
    private static String[] result;

    /** What other apps sent: kind ("text", "url" or "file"), value, kind, value, ... */
    private static final ArrayList<String> incoming = new ArrayList<String>();

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        // Before the native side starts (it reads its settings from the environment).
        applyEnvExtras(getIntent());
        super.onCreate(savedInstanceState);
        // The empty surface of a cold start shows the wallpaper (or black) until the first frame
        // is ready: cover it, in the color the app asked for last time.
        // Only when a color was remembered: the first start ever has nothing to say what the
        // app looks like (black over a transparent app would hide its wallpaper).
        android.content.SharedPreferences prefs = getSharedPreferences("deltaui", MODE_PRIVATE);
        if (prefs.contains("cover_color")) {
            coverColor = prefs.getInt("cover_color", coverColor);
            showCover();
            // Fallback if the surface never gets a frame.
            coverHandler.postDelayed(removeCover, 3000);
        }
        // The soft keyboard talks to this stand-in for the focused text field (see DeltauiEditor).
        editor = new DeltauiEditor(this, mSurfaceView);
        addContentView(editor, new android.view.ViewGroup.LayoutParams(1, 1));
        // After a restart of the process the system hands us the original intent again.
        if (savedInstanceState == null) {
            collectIncoming(getIntent());
        }
    }

    /**
     * Whether to request immediate delivery for finger gestures. Called when a finger goes down.
     * Apps that need Android's batched delivery can override this.
     */
    protected boolean deltauiDirectTouchEnabled() {
        return true;
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent event) {
        if (event.getActionMasked() == MotionEvent.ACTION_DOWN
                && event.getToolType(0) == MotionEvent.TOOL_TYPE_FINGER
                && deltauiDirectTouchEnabled()) {
            // Let the render loop use recent motion even when Android would batch it.
            getWindow().getDecorView().requestUnbufferedDispatch(event);
        }
        return super.dispatchTouchEvent(event);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        collectIncoming(intent);
        addEvent("intent", describe(intent));
    }

    /**
     * The system bars, cutouts or keyboard changed: the native side reads the insets again. It
     * reads them only when told so, since a read costs about ten JNI calls.
     */
    @Override
    public androidx.core.view.WindowInsetsCompat onApplyWindowInsets(
            View view, androidx.core.view.WindowInsetsCompat insets) {
        androidx.core.view.WindowInsetsCompat result = super.onApplyWindowInsets(view, insets);
        addEvent("insets");
        return result;
    }

    /** The user is leaving by their own choice (Home, recents), not because another activity came. */
    @Override
    protected void onUserLeaveHint() {
        super.onUserLeaveHint();
        addEvent("leave", "", "", "");
    }

    /** Action, categories and string extras of an intent, as three strings (one entry per line). */
    private static String[] describe(Intent intent) {
        StringBuilder categories = new StringBuilder();
        StringBuilder extras = new StringBuilder();
        if (intent.getCategories() != null) {
            for (String category : intent.getCategories()) {
                categories.append(category).append('\n');
            }
        }
        Bundle bundle = intent.getExtras();
        if (bundle != null) {
            for (String key : bundle.keySet()) {
                Object value = bundle.get(key);
                if (value instanceof String || value instanceof Number || value instanceof Boolean) {
                    extras.append(key).append('=').append(value).append('\n');
                }
            }
        }
        String action = intent.getAction();
        return new String[] {action == null ? "" : action, categories.toString(), extras.toString()};
    }

    // --- The soft keyboard (see DeltauiEditor) ---

    private DeltauiEditor editor;

    // GameActivity gives its surface the focus whenever the window gets it (after rotation, split
    // screen, the notification shade), which would end the keyboard's session with the field. The
    // editor takes it back right away: the window's input starts after this returns, so the system
    // sees the editor and keeps the keyboard.
    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus && editor != null) {
            editor.refocus();
        }
    }

    /** Implemented by the Rust side: the keyboard changed the text, selection or composing. */
    static native void deltauiImeChanged(int number, String text, int selStart, int selEnd,
            int composeStart, int composeEnd);

    /** Implemented by the Rust side: an editor action (kind 0) or a context-menu action (1). */
    static native void deltauiImeAction(int kind, int id);

    /** What the keyboard of a custom view did (see {@code DeltauiEditor.RawConnection}). */
    static native void deltauiImeRaw(int kind, String text, int before, int after);

    /** Called from the native side: a text field took the focus. */
    public void deltauiEditorStart(final int number, final String text, final int selStart, final int selEnd,
            final int inputType, final int imeOptions) {
        runOnUiThread(() -> editor.start(number, text, selStart, selEnd, inputType, imeOptions));
    }

    /** Called from the native side: a custom view that takes typed text took the focus. */
    public void deltauiEditorStartRaw(final int inputType, final int imeOptions) {
        runOnUiThread(() -> editor.startRaw(inputType, imeOptions));
    }

    /** Called from the native side: no text field has the focus. */
    public void deltauiEditorStop() {
        runOnUiThread(() -> {
            editor.stop();
        });
    }

    /** Called from the native side: the focused field changed on its own. */
    public void deltauiEditorUpdate(final int number, final String text, final int selStart, final int selEnd,
            final boolean restart) {
        runOnUiThread(() -> editor.update(number, text, selStart, selEnd, restart));
    }

    /** Called from native: the focused field takes another kind of text now. */
    public void deltauiEditorType(final int inputType, final int imeOptions) {
        runOnUiThread(() -> editor.type(inputType, imeOptions));
    }

    /** Called from the native side: the field the keyboard edits was tapped. */
    public void deltauiEditorShow() {
        runOnUiThread(() -> editor.show());
    }

    /** Called from the native side: where the caret is, in window pixels. */
    public void deltauiEditorCaret(final float x, final float top, final float bottom) {
        runOnUiThread(() -> editor.caret(x, top, bottom));
    }

    /** Lifecycle events for the native side: groups of four strings (kind, three details). */
    private static final ArrayList<String> events = new ArrayList<String>();

    private static void addEvent(String kind, String... details) {
        synchronized (events) {
            events.add(kind);
            for (int i = 0; i < 3; i++) {
                events.add(i < details.length ? details[i] : "");
            }
        }
        try {
            deltauiEventArrived();
        } catch (UnsatisfiedLinkError e) {
            // Not registered yet: nobody listens at this point.
        }
    }

    /** Implemented by the Rust side: events are waiting in {@link #deltauiTakeEvents}. */
    private static native void deltauiEventArrived();

    /** The events since the last call, groups of four strings; null when there are none. */
    public static String[] deltauiTakeEvents() {
        synchronized (events) {
            if (events.isEmpty()) {
                return null;
            }
            String[] all = events.toArray(new String[0]);
            events.clear();
            return all;
        }
    }

    /**
     * Benchmarks and tests: {@code am start ... --es env_DELTAUI_PAGE lists} sets the environment
     * variable {@code DELTAUI_PAGE} for the app. Only for debuggable builds and builds whose
     * manifest has the meta-data {@code dev.hibas.deltaui.allow_env} (the profile build); a
     * release build ignores the extras, since any app may start this activity.
     */
    private void applyEnvExtras(Intent intent) {
        if (intent == null || intent.getExtras() == null) {
            return;
        }
        boolean allowed = (getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        if (!allowed) {
            try {
                Bundle meta = getPackageManager()
                        .getApplicationInfo(getPackageName(), PackageManager.GET_META_DATA)
                        .metaData;
                allowed = meta != null && meta.getBoolean("dev.hibas.deltaui.allow_env", false);
            } catch (PackageManager.NameNotFoundException e) {
                // Not allowed.
            }
        }
        if (!allowed) {
            return;
        }
        for (String key : intent.getExtras().keySet()) {
            if (!key.startsWith("env_")) {
                continue;
            }
            try {
                Os.setenv(key.substring(4), String.valueOf(intent.getExtras().get(key)), true);
            } catch (ErrnoException e) {
                // Skipped.
            }
        }
    }

    /** Implemented by the Rust side (registered at startup): something arrived, come and get it. */
    private static native void deltauiIncomingArrived();

    private static void addIncoming(String kind, String value) {
        synchronized (incoming) {
            incoming.add(kind);
            incoming.add(value);
        }
    }

    private static void tellNative() {
        try {
            deltauiIncomingArrived();
        } catch (UnsatisfiedLinkError e) {
            // Not registered yet (the app is still starting): it asks for the queue itself.
        }
    }

    private static boolean isLink(String text) {
        String t = text.trim();
        return (t.startsWith("http://") || t.startsWith("https://")) && t.indexOf(' ') < 0
                && t.indexOf('\n') < 0;
    }

    /** Reads a share ({@code SEND}, {@code SEND_MULTIPLE}) or "open with" ({@code VIEW}). */
    private void collectIncoming(Intent intent) {
        if (intent == null || intent.getBooleanExtra("deltaui_seen", false)) {
            return;
        }
        String action = intent.getAction();
        CharSequence subject = intent.getCharSequenceExtra(Intent.EXTRA_SUBJECT);
        addIncoming("subject", subject == null ? "" : subject.toString());
        if (Intent.ACTION_SEND.equals(action)) {
            Parcelable stream = intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (stream instanceof Uri) {
                addIncoming("file", stream.toString());
            }
            String text = intent.getStringExtra(Intent.EXTRA_TEXT);
            if (text != null && !text.isEmpty()) {
                addIncoming(isLink(text) ? "url" : "text", isLink(text) ? text.trim() : text);
            }
        } else if (Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            ArrayList<Parcelable> streams = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (streams != null) {
                for (Parcelable stream : streams) {
                    if (stream instanceof Uri) {
                        addIncoming("file", stream.toString());
                    }
                }
            }
        } else if (Intent.ACTION_VIEW.equals(action) && intent.getData() != null) {
            Uri data = intent.getData();
            String scheme = data.getScheme();
            if ("content".equals(scheme) || "file".equals(scheme)) {
                addIncoming("file", data.toString());
            } else {
                // http(s) and the app's own scheme (sign-in redirects, pairing links).
                addIncoming("url", data.toString());
            }
        } else {
            return;
        }
        // Handled: a later `onCreate` with the same intent doesn't deliver it again.
        intent.putExtra("deltaui_seen", true);
        tellNative();
    }

    /** What arrived since the last call: kind, value, kind, value, ...; null when nothing. */
    public static String[] deltauiTakeIncoming() {
        synchronized (incoming) {
            if (incoming.isEmpty()) {
                return null;
            }
            String[] all = incoming.toArray(new String[0]);
            incoming.clear();
            return all;
        }
    }

    private static final int NOTIFICATION_REQUEST = 4242;
    /** The answer to the notification permission prompt: -1 none yet, 0 denied, 1 granted. */
    private static volatile int notificationAnswer = -1;

    /** Whether the app may show notifications (the permission, and not switched off). */
    public boolean deltauiNotificationsAllowed() {
        NotificationManager manager = getSystemService(NotificationManager.class);
        if (Build.VERSION.SDK_INT >= 33
                && checkSelfPermission("android.permission.POST_NOTIFICATIONS")
                        != PackageManager.PERMISSION_GRANTED) {
            return false;
        }
        return manager.areNotificationsEnabled();
    }

    /** Asks for the permission to show notifications (Android 13 and later); see {@link #deltauiTakeNotificationAnswer}. */
    public void deltauiAskNotifications() {
        notificationAnswer = -1;
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (deltauiNotificationsAllowed()) {
                    notificationAnswer = 1;
                } else if (Build.VERSION.SDK_INT >= 33
                        && checkSelfPermission("android.permission.POST_NOTIFICATIONS")
                                != PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(new String[] {"android.permission.POST_NOTIFICATIONS"},
                            NOTIFICATION_REQUEST);
                } else {
                    // Switched off in the system settings: nothing to ask.
                    notificationAnswer = 0;
                }
            }
        });
    }

    /** The answer to {@link #deltauiAskNotifications}: -1 while there is none. */
    public static int deltauiTakeNotificationAnswer() {
        return notificationAnswer;
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code == NOTIFICATION_REQUEST) {
            notificationAnswer =
                    results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED ? 1 : 0;
        }
        if (code == PERMISSION_REQUEST) {
            // `DeltauiPermissions.request`: tell the Rust side what the user answered.
            for (int i = 0; i < permissions.length && i < results.length; i++) {
                addEvent("permission", permissions[i],
                        results[i] == PackageManager.PERMISSION_GRANTED ? "1" : "0", "");
            }
        }
    }

    /** Request code of {@link DeltauiPermissions#request}. */
    static final int PERMISSION_REQUEST = 4243;

    /** Shows a notification; tapping it brings the app back. */
    @SuppressLint("DiscouragedApi") // The icon is the app's, found by name (see res/raw/keep.xml).
    public void deltauiNotify(int id, String title, String body) {
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(
                "deltaui", "Notifications", NotificationManager.IMPORTANCE_DEFAULT));
        Intent open = new Intent(this, getClass());
        open.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        PendingIntent tap = PendingIntent.getActivity(this, 0, open,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        // The app's own flat icon (drawable "ic_notification": white on transparent); the
        // colored launcher icon would show up as a gray square in the status bar.
        int icon = getResources().getIdentifier("ic_notification", "drawable", getPackageName());
        if (icon == 0) {
            icon = android.R.drawable.ic_dialog_info;
        }
        Notification notification = new Notification.Builder(this, "deltaui")
                .setSmallIcon(icon)
                .setContentTitle(title)
                .setContentText(body)
                .setContentIntent(tap)
                .setAutoCancel(true)
                .build();
        manager.notify(id, notification);
    }

    /** Removes a notification. */
    public void deltauiCancelNotification(int id) {
        getSystemService(NotificationManager.class).cancel(id);
    }

    /**
     * Dark icons on the status and navigation bars (for a light app) or light ones (for a dark
     * app). Matters from Android 15 on, where the app draws behind the bars.
     */
    @SuppressWarnings("deprecation")
    public void deltauiSystemBarsLight(final boolean light) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                View decor = getWindow().getDecorView();
                if (Build.VERSION.SDK_INT >= 30) {
                    WindowInsetsController controller = decor.getWindowInsetsController();
                    if (controller != null) {
                        int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                                | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                        controller.setSystemBarsAppearance(light ? mask : 0, mask);
                    }
                } else {
                    int flags = decor.getSystemUiVisibility();
                    int mask = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
                            | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
                    decor.setSystemUiVisibility(light ? flags | mask : flags & ~mask);
                }
            }
        });
    }

    /**
     * Shows or hides the status and navigation bar. Hidden bars reappear transiently with a
     * swipe from the edge. Called from the native side (see android.rs).
     */
    @SuppressWarnings("deprecation")
    public void deltauiSystemBarsVisible(final boolean status, final boolean navigation) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                View decor = getWindow().getDecorView();
                if (Build.VERSION.SDK_INT >= 30) {
                    WindowInsetsController controller = decor.getWindowInsetsController();
                    if (controller == null) {
                        return;
                    }
                    controller.setSystemBarsBehavior(
                            WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                    if (status) {
                        controller.show(android.view.WindowInsets.Type.statusBars());
                    } else {
                        controller.hide(android.view.WindowInsets.Type.statusBars());
                    }
                    if (navigation) {
                        controller.show(android.view.WindowInsets.Type.navigationBars());
                    } else {
                        controller.hide(android.view.WindowInsets.Type.navigationBars());
                    }
                } else {
                    int flags = decor.getSystemUiVisibility();
                    int hide = (status ? 0 : View.SYSTEM_UI_FLAG_FULLSCREEN)
                            | (navigation ? 0 : View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                                    | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY);
                    int mask = View.SYSTEM_UI_FLAG_FULLSCREEN
                            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                            | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;
                    decor.setSystemUiVisibility((flags & ~mask) | hide);
                }
            }
        });
    }

    /**
     * Makes the activity's window translucent, so what is behind the app shows through where it
     * draws with alpha below 1, and with {@code wallpaper} the system wallpaper is behind it.
     * Called from the native side before the surface is created (see android.rs). For the
     * wallpaper to show from the very first frame also set
     * {@code android:windowShowWallpaper} and {@code android:windowIsTranslucent} in the
     * activity's theme.
     */
    public void deltauiTransparent(final boolean transparent, final boolean wallpaper) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (transparent) {
                    getWindow().setFormat(android.graphics.PixelFormat.TRANSLUCENT);
                }
                if (wallpaper) {
                    getWindow().addFlags(WindowManager.LayoutParams.FLAG_SHOW_WALLPAPER);
                } else {
                    getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SHOW_WALLPAPER);
                }
            }
        });
    }

    // --- Refresh rate

    /** Whether the app currently asks for the display's highest refresh rate. */
    private volatile boolean wantHighRefresh;

    // --- Cover while the surface is empty

    /** Opaque view over the content while the surface has no frame; null when not shown. */
    private View cover;
    private int coverColor = android.graphics.Color.BLACK;
    private final android.os.Handler coverHandler = new android.os.Handler(android.os.Looper.getMainLooper());
    private final Runnable removeCover = new Runnable() {
        @Override
        public void run() {
            if (cover != null) {
                ((android.view.ViewGroup) cover.getParent()).removeView(cover);
                cover = null;
            }
        }
    };

    /**
     * The color of the cover shown while the surface has no frame (default black). Android
     * destroys the surface in the background; without a cover the empty surface is a hole that
     * shows the wallpaper until the first frame is drawn after coming back.
     */
    public void deltauiCoverColor(final int color) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                coverColor = color;
                if (cover != null) {
                    cover.setBackgroundColor(color);
                }
                // The next cold start covers its empty surface with it right away.
                getSharedPreferences("deltaui", MODE_PRIVATE).edit().putInt("cover_color", color).apply();
            }
        });
    }

    // --- The last frame as the cover (opt in)

    private boolean coverLastFrame;
    private android.graphics.Bitmap lastFrame;

    /**
     * With {@code on}, the cover shows the app's last frame instead of a flat color while the
     * surface is gone (a closing animation of the app being left shows the app). Off by default.
     */
    public void deltauiCoverLastFrame(final boolean on) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                coverLastFrame = on;
                if (!on) {
                    lastFrame = null;
                }
            }
        });
    }

    @Override
    protected void onPause() {
        if (coverLastFrame) {
            snapshotSurface();
        }
        super.onPause();
    }

    /** Copies what the surface shows, for the cover. */
    private void snapshotSurface() {
        if (Build.VERSION.SDK_INT < 24 || mSurfaceView == null
                || !mSurfaceView.getHolder().getSurface().isValid()) {
            return;
        }
        int w = mSurfaceView.getWidth(), h = mSurfaceView.getHeight();
        if (w <= 0 || h <= 0) {
            return;
        }
        final android.graphics.Bitmap bitmap =
                android.graphics.Bitmap.createBitmap(w, h, android.graphics.Bitmap.Config.ARGB_8888);
        android.view.PixelCopy.request(mSurfaceView, bitmap, result -> {
            if (result == android.view.PixelCopy.SUCCESS) {
                lastFrame = bitmap;
            }
        }, coverHandler);
    }

    /** Called by the native side once a frame was presented on the current surface. */
    public void deltauiFirstFramePresented() {
        // One more display frame, so the buffer is on screen when the cover goes.
        coverHandler.postDelayed(removeCover, 32);
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        super.surfaceDestroyed(holder);
        coverHandler.removeCallbacks(removeCover);
        showCover();
        if (coverLastFrame && lastFrame != null && cover != null) {
            cover.setBackground(new android.graphics.drawable.BitmapDrawable(getResources(), lastFrame));
        }
    }

    /** Puts the cover over the content, if it is not there yet. */
    private void showCover() {
        if (cover == null) {
            cover = new View(this);
            cover.setBackgroundColor(coverColor);
            addContentView(cover, new android.view.ViewGroup.LayoutParams(
                    android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                    android.view.ViewGroup.LayoutParams.MATCH_PARENT));
        }
    }

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        super.surfaceCreated(holder);
        applyFrameRate(holder.getSurface());
        // Fallback if the native side never reports a frame (it failed to render).
        coverHandler.removeCallbacks(removeCover);
        coverHandler.postDelayed(removeCover, 700);
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        super.surfaceChanged(holder, format, width, height);
        applyFrameRate(holder.getSurface());
    }

    /**
     * The app asks for the display's highest refresh rate while something moves (a scroll, an
     * animation) and for no preference otherwise, which lets the system pick a lower rate that
     * saves power. Called from the native side (see refresh.rs).
     */
    public void deltauiHighRefresh(final boolean high) {
        wantHighRefresh = high;
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (mSurfaceView != null) {
                    applyFrameRate(mSurfaceView.getHolder().getSurface());
                }
            }
        });
    }

    private void applyFrameRate(Surface surface) {
        if (Build.VERSION.SDK_INT < 30 || surface == null || !surface.isValid()) {
            return;
        }
        float rate = 0f;
        if (wantHighRefresh) {
            // The highest rate at the current resolution. Without a request Android may keep a
            // 60 Hz mode for an app it knows nothing about.
            Display display = getDisplay();
            if (display == null) {
                return;
            }
            Display.Mode current = display.getMode();
            rate = current.getRefreshRate();
            for (Display.Mode mode : display.getSupportedModes()) {
                if (mode.getPhysicalWidth() == current.getPhysicalWidth()
                        && mode.getPhysicalHeight() == current.getPhysicalHeight()
                        && mode.getRefreshRate() > rate) {
                    rate = mode.getRefreshRate();
                }
            }
        }
        surface.setFrameRate(rate, Surface.FRAME_RATE_COMPATIBILITY_DEFAULT);
        // Some systems (vendor policies) only look at the window's attributes.
        final float preferred = rate;
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                WindowManager.LayoutParams attributes = getWindow().getAttributes();
                if (attributes.preferredRefreshRate != preferred) {
                    attributes.preferredRefreshRate = preferred;
                    getWindow().setAttributes(attributes);
                }
            }
        });
    }

    private boolean excludeLeft;
    private boolean excludeRight;
    private boolean excludeListener;

    /**
     * Keeps the system's Back gesture off a strip of the left or right screen edge (a drawer
     * opens by a swipe from there). Android only honors 200dp of height per edge: the strip
     * is centered.
     */
    public void deltauiExcludeEdge(final boolean right, final boolean enable) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (right) {
                    excludeRight = enable;
                } else {
                    excludeLeft = enable;
                }
                applyExclusion();
                if (!excludeListener && Build.VERSION.SDK_INT >= 29) {
                    excludeListener = true;
                    getWindow().getDecorView().addOnLayoutChangeListener(new View.OnLayoutChangeListener() {
                        @Override
                        public void onLayoutChange(View v, int l, int t, int r, int b,
                                int ol, int ot, int or, int ob) {
                            applyExclusion();
                        }
                    });
                }
            }
        });
    }

    private void applyExclusion() {
        if (Build.VERSION.SDK_INT < 29) {
            return;
        }
        View view = getWindow().getDecorView();
        float density = getResources().getDisplayMetrics().density;
        int width = view.getWidth();
        int height = view.getHeight();
        int zoneWidth = (int) (40 * density);
        int zoneHeight = Math.min(height, (int) (200 * density));
        int top = (height - zoneHeight) / 2;
        ArrayList<Rect> rects = new ArrayList<Rect>();
        if (excludeLeft) {
            rects.add(new Rect(0, top, zoneWidth, top + zoneHeight));
        }
        if (excludeRight) {
            rects.add(new Rect(width - zoneWidth, top, width, top + zoneHeight));
        }
        view.setSystemGestureExclusionRects(rects);
    }

    /** Asks the person to choose one or several documents. */
    public void deltauiOpen(final int request, final boolean multiple, final String[] extensions) {
        final Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple);
        final String[] types = mimeTypes(extensions);
        if (types.length == 1) {
            intent.setType(types[0]);
        } else {
            intent.setType("*/*");
            if (types.length > 1) {
                intent.putExtra(Intent.EXTRA_MIME_TYPES, types);
            }
        }
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                startActivityForResult(intent, request);
            }
        });
    }

    /** Asks where to create a document named {@code name}. */
    public void deltauiCreate(final int request, String name, String[] extensions) {
        final Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        final String[] types = mimeTypes(extensions);
        intent.setType(types.length == 1 ? types[0] : "application/octet-stream");
        if (name != null && !name.isEmpty()) {
            intent.putExtra(Intent.EXTRA_TITLE, name);
        }
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                startActivityForResult(intent, request);
            }
        });
    }

    @Override
    protected void onActivityResult(int request, int resultCode, Intent data) {
        super.onActivityResult(request, resultCode, data);
        ArrayList<String> answer = new ArrayList<String>();
        answer.add(Integer.toString(request));
        boolean chosen = resultCode == RESULT_OK && data != null;
        answer.add(chosen ? "1" : "0");
        if (chosen) {
            ClipData clip = data.getClipData();
            if (clip != null) {
                for (int i = 0; i < clip.getItemCount(); i++) {
                    answer.add(clip.getItemAt(i).getUri().toString());
                }
            } else if (data.getData() != null) {
                answer.add(data.getData().toString());
            }
        }
        synchronized (DeltauiActivity.class) {
            result = answer.toArray(new String[0]);
        }
    }

    /** The picker's answer, once; null while there is none. */
    public static synchronized String[] deltauiTakeResult() {
        String[] taken = result;
        result = null;
        return taken;
    }

    /** The display name of a document. */
    public String deltauiName(String uri) {
        Cursor cursor = null;
        try {
            cursor = getContentResolver().query(Uri.parse(uri), null, null, null, null);
            if (cursor != null && cursor.moveToFirst()) {
                int column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (column >= 0) {
                    return cursor.getString(column);
                }
            }
        } catch (RuntimeException e) {
            // Falls through to the last path segment.
        } finally {
            if (cursor != null) {
                cursor.close();
            }
        }
        String last = Uri.parse(uri).getLastPathSegment();
        return last == null ? "file" : last;
    }

    /** All bytes of a document. */
    public byte[] deltauiRead(String uri) throws IOException {
        InputStream in = getContentResolver().openInputStream(Uri.parse(uri));
        if (in == null) {
            throw new IOException("cannot open " + uri);
        }
        try {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[64 * 1024];
            int n;
            while ((n = in.read(buffer)) > 0) {
                out.write(buffer, 0, n);
            }
            return out.toByteArray();
        } finally {
            in.close();
        }
    }

    /** Replaces the content of a document with {@code data}. */
    public boolean deltauiWrite(String uri, byte[] data) {
        try {
            OutputStream out = getContentResolver().openOutputStream(Uri.parse(uri), "wt");
            if (out == null) {
                return false;
            }
            try {
                out.write(data);
            } finally {
                out.close();
            }
            return true;
        } catch (IOException e) {
            return false;
        } catch (RuntimeException e) {
            return false;
        }
    }

    /** MIME types for file extensions; empty if any is unknown (then everything is offered). */
    private static String[] mimeTypes(String[] extensions) {
        ArrayList<String> types = new ArrayList<String>();
        if (extensions == null) {
            return new String[0];
        }
        for (String extension : extensions) {
            String type = MimeTypeMap.getSingleton()
                    .getMimeTypeFromExtension(extension.toLowerCase(java.util.Locale.ROOT));
            if (type == null) {
                return new String[0];
            }
            if (!types.contains(type)) {
                types.add(type);
            }
        }
        return types.toArray(new String[0]);
    }
}
