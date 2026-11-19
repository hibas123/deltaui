package dev.hibas.deltaui;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.util.List;
import java.util.Locale;

/**
 * Hands files of the app to other apps, for {@code deltaui::open_with_default} and
 * {@code deltaui::share_file}: a read-only content provider over the folder
 * {@code <cache>/deltaui-open}, plus the intents. No AndroidX needed. The app declares the
 * provider in its manifest (see the book's Platforms chapter):
 *
 * <pre>
 * &lt;provider android:name="dev.hibas.deltaui.DeltauiFiles"
 *     android:authorities="${applicationId}.deltaui.fileprovider"
 *     android:exported="false" android:grantUriPermissions="true" /&gt;
 * </pre>
 */
public final class DeltauiFiles extends ContentProvider {
    static final String FOLDER = "deltaui-open";

    private static File root(Context context) {
        return new File(context.getCacheDir(), FOLDER);
    }

    private static String authority(Context context) {
        return context.getPackageName() + ".deltaui.fileprovider";
    }

    /** The folder Rust writes the files to (created if missing). */
    public static String directory(Activity activity) {
        File dir = root(activity);
        dir.mkdirs();
        return dir.getAbsolutePath();
    }

    /** The MIME type for a file name's extension; {@code application/octet-stream} if unknown. */
    public static String mimeFor(String name) {
        int dot = name.lastIndexOf('.');
        if (dot >= 0 && dot < name.length() - 1) {
            String ext = name.substring(dot + 1).toLowerCase(Locale.ROOT);
            String mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext);
            if (mime != null) {
                return mime;
            }
        }
        return "application/octet-stream";
    }

    /**
     * Opens ({@code share == false}) or shares the file {@code path} (inside {@link #directory})
     * with another app. {@code mime} may be empty (then it comes from the extension). Returns
     * {@code "ok"}, {@code "none"} (no app can handle it), {@code "denied"} (the file is not
     * inside the folder) or {@code "error: ..."}.
     */
    public static String open(Activity activity, String path, String mime, boolean share) {
        try {
            File file = new File(path).getCanonicalFile();
            File base = root(activity).getCanonicalFile();
            if (!file.getPath().startsWith(base.getPath() + File.separator) || !file.isFile()) {
                return "denied";
            }
            String relative = file.getPath().substring(base.getPath().length() + 1);
            Uri.Builder builder = new Uri.Builder()
                .scheme("content")
                .authority(authority(activity));
            for (String part : relative.split(File.separator)) {
                builder.appendPath(part);
            }
            Uri uri = builder.build();
            String type = (mime == null || mime.isEmpty()) ? mimeFor(file.getName()) : mime;

            Intent intent;
            if (share) {
                Intent send = new Intent(Intent.ACTION_SEND);
                send.setType(type);
                send.putExtra(Intent.EXTRA_STREAM, uri);
                send.setClipData(ClipData.newRawUri(file.getName(), uri));
                send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                intent = Intent.createChooser(send, null);
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            } else {
                intent = new Intent(Intent.ACTION_VIEW);
                intent.setDataAndType(uri, type);
                intent.setClipData(ClipData.newRawUri(file.getName(), uri));
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            }
            activity.startActivity(intent);
            return "ok";
        } catch (ActivityNotFoundException e) {
            return "none";
        } catch (IOException | RuntimeException e) {
            return "error: " + e;
        }
    }

    // --- The provider: read-only, only below <cache>/deltaui-open.

    private File resolve(Uri uri) throws FileNotFoundException {
        Context context = getContext();
        List<String> segments = uri.getPathSegments();
        if (context == null || segments.isEmpty()) {
            throw new FileNotFoundException(String.valueOf(uri));
        }
        try {
            File base = root(context).getCanonicalFile();
            File file = base;
            for (String s : segments) {
                file = new File(file, s);
            }
            file = file.getCanonicalFile();
            if (!file.getPath().startsWith(base.getPath() + File.separator) || !file.isFile()) {
                throw new FileNotFoundException(String.valueOf(uri));
            }
            return file;
        } catch (IOException e) {
            throw new FileNotFoundException(String.valueOf(uri));
        }
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!"r".equals(mode)) {
            throw new FileNotFoundException("read-only");
        }
        return ParcelFileDescriptor.open(resolve(uri), ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] selectionArgs,
                        String sortOrder) {
        File file;
        try {
            file = resolve(uri);
        } catch (FileNotFoundException e) {
            return null;
        }
        String[] columns = projection != null
            ? projection
            : new String[] { OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE };
        Object[] row = new Object[columns.length];
        for (int i = 0; i < columns.length; i++) {
            if (OpenableColumns.DISPLAY_NAME.equals(columns[i])) {
                row[i] = file.getName();
            } else if (OpenableColumns.SIZE.equals(columns[i])) {
                row[i] = file.length();
            }
        }
        MatrixCursor cursor = new MatrixCursor(columns, 1);
        cursor.addRow(row);
        return cursor;
    }

    @Override
    public String getType(Uri uri) {
        List<String> segments = uri.getPathSegments();
        return segments.isEmpty()
            ? "application/octet-stream"
            : mimeFor(segments.get(segments.size() - 1));
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException("read-only");
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("read-only");
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("read-only");
    }
}
