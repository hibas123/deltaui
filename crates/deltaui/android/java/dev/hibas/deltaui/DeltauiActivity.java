package dev.hibas.deltaui;

import android.content.ClipData;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Build;
import android.view.View;
import android.provider.OpenableColumns;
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
                    .getMimeTypeFromExtension(extension.toLowerCase());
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
