package ar.fittyar.notechest;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.provider.DocumentsContract;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.CountDownLatch;

/** Lets the user choose where to keep a copy of a file, in the system's own file dialog. */
public final class SaveFile extends Activity {
    private static final int CREATE = 9020;
    private static Request pending;
    private Request request;

    private static final class Request {
        final CountDownLatch done = new CountDownLatch(1);
        final File source;
        final String name;
        boolean saved;
        String error;

        Request(File source, String name) { this.source = source; this.name = name; }

        void complete(boolean saved, String error) {
            this.saved = saved;
            this.error = error;
            done.countDown();
        }
    }

    /**
     * Waits for the user, so never call it on the UI thread.
     *
     * @return "" when saved, null when the user changed their mind, or what failed.
     */
    public static String save(Activity activity, String source, String name) {
        final Request current = new Request(new File(source), name);
        synchronized (SaveFile.class) {
            if (pending != null) return "busy";
            pending = current;
        }
        try {
            activity.runOnUiThread(() -> {
                try {
                    activity.startActivity(new Intent(activity, SaveFile.class));
                } catch (RuntimeException error) {
                    current.complete(false, error.toString());
                }
            });
            current.done.await();
        } catch (InterruptedException error) {
            return error.toString();
        } finally {
            synchronized (SaveFile.class) { pending = null; }
        }
        return current.error != null ? current.error : current.saved ? "" : null;
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        synchronized (SaveFile.class) { request = pending; }
        // The process was ended in between: nobody waits for the answer any more.
        if (request == null) { finish(); return; }
        if (state != null) return;
        Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.setType(OpenedFiles.typeOf(request.name));
        intent.putExtra(Intent.EXTRA_TITLE, request.name);
        try {
            startActivityForResult(intent, CREATE);
        } catch (RuntimeException error) {
            request.complete(false, error.toString());
            finish();
        }
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code, result, data);
        if (code != CREATE || request == null) return;
        final Uri target = data == null ? null : data.getData();
        if (result != RESULT_OK || target == null) {
            request.complete(false, null);
            finish();
            return;
        }
        new Thread(() -> {
            try {
                copy(target);
                request.complete(true, null);
            } catch (IOException | RuntimeException error) {
                // Half a file looks like a good one.
                try {
                    DocumentsContract.deleteDocument(getContentResolver(), target);
                } catch (IOException | RuntimeException ignored) { }
                request.complete(false, error.toString());
            } finally {
                runOnUiThread(this::finish);
            }
        }, "save-file").start();
    }

    private void copy(Uri target) throws IOException {
        try (InputStream input = new FileInputStream(request.source);
             OutputStream output = getContentResolver().openOutputStream(target, "w")) {
            if (output == null) throw new IOException("cannot write there");
            byte[] buffer = new byte[64 * 1024];
            int count;
            while ((count = input.read(buffer)) != -1) output.write(buffer, 0, count);
        }
    }

    @Override protected void onDestroy() {
        // Closed by the system without an answer.
        if (request != null && isFinishing() && request.done.getCount() > 0) {
            request.complete(false, null);
        }
        super.onDestroy();
    }
}
