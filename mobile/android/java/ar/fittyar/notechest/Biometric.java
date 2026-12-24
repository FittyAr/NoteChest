package ar.fittyar.notechest;

import android.app.Activity;
import android.content.DialogInterface;
import android.hardware.biometrics.BiometricManager;
import android.hardware.biometrics.BiometricManager.Authenticators;
import android.hardware.biometrics.BiometricPrompt;
import android.os.Build;
import android.os.CancellationSignal;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyPermanentlyInvalidatedException;
import android.security.keystore.KeyProperties;
import android.util.Base64;

import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executor;

import javax.crypto.AEADBadTagException;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Text sealed with a key of the Android Keystore that only works right after the fingerprint or
 * face of the user, once each time. A new fingerprint or face in the phone ends the key.
 *
 * What the methods return: "=" and the result, "changed" if the key is gone, "nomatch" after too
 * many tries, null if the user went for the password, or what failed.
 */
public final class Biometric {
    private static final String STORE = "AndroidKeyStore";
    private static final String CIPHER = "AES/GCM/NoPadding";
    private static final int IV = 12;

    private Biometric() { }

    /**
     * "=" if the phone has a sensor good enough to open keys, and the user has set it up. Also
     * while it cannot be used for a moment, such as after too many tries.
     */
    public static String available(Activity activity, String unused) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return null;
        BiometricManager manager = activity.getSystemService(BiometricManager.class);
        if (manager == null) return null;
        switch (manager.canAuthenticate(Authenticators.BIOMETRIC_STRONG)) {
            case BiometricManager.BIOMETRIC_ERROR_NO_HARDWARE:
            case BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED:
            case BiometricManager.BIOMETRIC_ERROR_SECURITY_UPDATE_REQUIRED:
                return null;
            default:
                return "=";
        }
    }

    /** Waits for the user, so never call it on the UI thread. */
    public static String seal(Activity activity, String key, String text, String title, String cancel) {
        try {
            KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE);
            generator.init(new KeyGenParameterSpec.Builder(
                    key, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setUserAuthenticationRequired(true)
                .setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
                .setInvalidatedByBiometricEnrollment(true)
                .build());
            Cipher cipher = Cipher.getInstance(CIPHER);
            cipher.init(Cipher.ENCRYPT_MODE, generator.generateKey());
            Answer answer = ask(activity, cipher, title, cancel);
            if (answer.cipher == null) return answer.problem;
            byte[] sealed = answer.cipher.doFinal(text.getBytes(StandardCharsets.UTF_8));
            byte[] iv = answer.cipher.getIV();
            byte[] all = new byte[iv.length + sealed.length];
            System.arraycopy(iv, 0, all, 0, iv.length);
            System.arraycopy(sealed, 0, all, iv.length, sealed.length);
            return "=" + Base64.encodeToString(all, Base64.NO_WRAP);
        } catch (GeneralSecurityException | RuntimeException | InterruptedException error) {
            return error.toString();
        }
    }

    /** Waits for the user, so never call it on the UI thread. */
    public static String open(Activity activity, String key, String sealed, String title, String cancel) {
        try {
            KeyStore store = KeyStore.getInstance(STORE);
            store.load(null);
            SecretKey secret = (SecretKey) store.getKey(key, null);
            byte[] all = Base64.decode(sealed, Base64.NO_WRAP);
            if (secret == null || all.length <= IV) return "changed";
            Cipher cipher = Cipher.getInstance(CIPHER);
            cipher.init(Cipher.DECRYPT_MODE, secret, new GCMParameterSpec(128, all, 0, IV));
            Answer answer = ask(activity, cipher, title, cancel);
            if (answer.cipher == null) return answer.problem;
            byte[] text = answer.cipher.doFinal(all, IV, all.length - IV);
            return "=" + new String(text, StandardCharsets.UTF_8);
        } catch (KeyPermanentlyInvalidatedException | AEADBadTagException error) {
            return "changed";
        } catch (java.io.IOException | GeneralSecurityException | RuntimeException
                | InterruptedException error) {
            return error.toString();
        }
    }

    /** Throws the key away. */
    public static String forget(Activity activity, String key) {
        try {
            KeyStore store = KeyStore.getInstance(STORE);
            store.load(null);
            store.deleteEntry(key);
            return null;
        } catch (java.io.IOException | GeneralSecurityException error) {
            return error.toString();
        }
    }

    private static final class Answer {
        /** Ready to be used once, or null. */
        volatile Cipher cipher;
        volatile String problem;
    }

    /** Takes back the question before this one, in case its dialog went away without an answer. */
    private static Runnable takeBack = () -> { };

    private static synchronized void replace(Runnable next) {
        takeBack.run();
        takeBack = next;
    }

    private static Answer ask(Activity activity, Cipher cipher, String title, String cancel)
            throws InterruptedException {
        final Answer answer = new Answer();
        final CountDownLatch done = new CountDownLatch(1);
        final Executor here = Runnable::run;
        final CancellationSignal stop = new CancellationSignal();
        replace(() -> {
            stop.cancel();
            done.countDown();
        });
        activity.runOnUiThread(() -> {
            try {
                DialogInterface.OnClickListener password = (dialog, which) -> done.countDown();
                new BiometricPrompt.Builder(activity)
                    .setTitle(title)
                    .setAllowedAuthenticators(Authenticators.BIOMETRIC_STRONG)
                    .setNegativeButton(cancel, here, password)
                    .build()
                    .authenticate(new BiometricPrompt.CryptoObject(cipher), stop,
                        here, new BiometricPrompt.AuthenticationCallback() {
                            @Override public void onAuthenticationSucceeded(
                                    BiometricPrompt.AuthenticationResult result) {
                                answer.cipher = result.getCryptoObject().getCipher();
                                done.countDown();
                            }

                            @Override public void onAuthenticationError(int code, CharSequence text) {
                                answer.problem = problem(code, text);
                                done.countDown();
                            }
                        });
            } catch (RuntimeException error) {
                answer.problem = error.toString();
                done.countDown();
            }
        });
        done.await();
        return answer;
    }

    private static String problem(int code, CharSequence text) {
        switch (code) {
            case BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED:
            case BiometricPrompt.BIOMETRIC_ERROR_CANCELED:
            case BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT:
                return null;
            case BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT:
            case BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT_PERMANENT:
                return "nomatch";
            default:
                return "error " + code + ": " + text;
        }
    }
}
