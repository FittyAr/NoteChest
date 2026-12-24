package ar.fittyar.notechest;

import android.app.Activity;
import android.os.LocaleList;

/** The languages the user prefers. */
public final class Languages {
    private Languages() { }

    /** All of them, best first, as BCP 47 tags with commas between them. */
    public static String all(Activity activity, String unused) {
        return LocaleList.getDefault().toLanguageTags();
    }
}
