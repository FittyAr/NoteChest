package ar.fittyar.notechest;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ContentProvider;
import android.content.ContentValues;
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
import java.util.Locale;

/**
 * Shows an attachment to the app the user opens it with. Only the files in one folder of the
 * cache, only to read, and only to the app that got the address from {@link #open}.
 */
public final class OpenedFiles extends ContentProvider {
    private static final String FOLDER = "notechest-attachments";

    /** @return null when an app took it, or what failed. */
    public static String open(Activity activity, String path) {
        try {
            String root = new File(activity.getCacheDir(), FOLDER).getCanonicalPath() + "/";
            String file = new File(path).getCanonicalPath();
            if (!file.startsWith(root)) return "not an attachment";
            Uri uri = new Uri.Builder().scheme("content")
                .authority(activity.getPackageName() + ".files")
                .appendEncodedPath(Uri.encode(file.substring(root.length()), "/")).build();
            Intent intent = new Intent(Intent.ACTION_VIEW);
            intent.setDataAndType(uri, typeOf(file));
            intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            activity.startActivity(intent);
            return null;
        } catch (ActivityNotFoundException error) {
            return "no app opens this kind of file";
        } catch (IOException | RuntimeException error) {
            return error.toString();
        }
    }

    static String typeOf(String name) {
        int dot = name.lastIndexOf('.');
        String type = dot < 0 ? null : MimeTypeMap.getSingleton()
            .getMimeTypeFromExtension(name.substring(dot + 1).toLowerCase(Locale.ROOT));
        return type == null ? "application/octet-stream" : type;
    }

    private File file(Uri uri) throws FileNotFoundException {
        try {
            String root = new File(getContext().getCacheDir(), FOLDER).getCanonicalPath() + "/";
            File file = new File(root, String.valueOf(uri.getPath())).getCanonicalFile();
            if (file.getPath().startsWith(root) && file.isFile()) return file;
        } catch (IOException ignored) { }
        throw new FileNotFoundException();
    }

    @Override public boolean onCreate() { return true; }

    @Override public String getType(Uri uri) { return typeOf(String.valueOf(uri.getPath())); }

    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!"r".equals(mode)) throw new FileNotFoundException();
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override public Cursor query(Uri uri, String[] columns, String a, String[] b, String c) {
        File file;
        try {
            file = file(uri);
        } catch (FileNotFoundException error) {
            return null;
        }
        if (columns == null) {
            columns = new String[] { OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE };
        }
        Object[] row = new Object[columns.length];
        for (int i = 0; i < columns.length; i++) {
            if (OpenableColumns.DISPLAY_NAME.equals(columns[i])) row[i] = file.getName();
            else if (OpenableColumns.SIZE.equals(columns[i])) row[i] = file.length();
        }
        MatrixCursor cursor = new MatrixCursor(columns, 1);
        cursor.addRow(row);
        return cursor;
    }

    @Override public Uri insert(Uri uri, ContentValues values) { throw new UnsupportedOperationException(); }
    @Override public int update(Uri uri, ContentValues v, String a, String[] b) { throw new UnsupportedOperationException(); }
    @Override public int delete(Uri uri, String a, String[] b) { throw new UnsupportedOperationException(); }
}
