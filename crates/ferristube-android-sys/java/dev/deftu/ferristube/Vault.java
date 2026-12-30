package dev.deftu.ferristube;

import android.content.Context;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyPermanentlyInvalidatedException;
import android.security.keystore.KeyProperties;
import android.util.AtomicFile;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.util.Arrays;
import java.util.Base64;
import javax.crypto.AEADBadTagException;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * Keeps secrets in files of the app, encrypted with a key that never leaves Android's Keystore. The files aren't in
 * backups, where they would be useless without the key.
 */
final class Vault {
    private static final String KEYSTORE = "AndroidKeyStore";
    private static final String KEY = "secrets";
    private static final String CIPHER = "AES/GCM/NoPadding";
    private static final int NONCE_BYTES = 12;
    private static final int TAG_BITS = 128;

    private Vault() {}

    private static File folder(Context context) {
        return new File(context.getNoBackupFilesDir(), "secrets");
    }

    private static AtomicFile file(Context context, String name) {
        String safe = Base64.getUrlEncoder().withoutPadding().encodeToString(name.getBytes(StandardCharsets.UTF_8));
        return new AtomicFile(new File(folder(context), safe));
    }

    private static SecretKey key(boolean isNeeded) throws GeneralSecurityException, IOException {
        KeyStore store = KeyStore.getInstance(KEYSTORE);
        store.load(null);
        SecretKey known = (SecretKey) store.getKey(KEY, null);
        if (known != null || !isNeeded) {
            return known;
        }
        KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE);
        int purposes = KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT;
        generator.init(new KeyGenParameterSpec.Builder(KEY, purposes)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build());
        return generator.generateKey();
    }

    /** Null if there is none, or if its key is gone, as after moving to another phone. */
    static synchronized byte[] load(Context context, String name) throws GeneralSecurityException, IOException {
        byte[] stored;
        try {
            stored = file(context, name).readFully();
        } catch (FileNotFoundException e) {
            return null;
        }
        SecretKey key = key(false);
        if (key == null || stored.length <= NONCE_BYTES) {
            return null;
        }
        Cipher cipher = Cipher.getInstance(CIPHER);
        try {
            cipher.init(Cipher.DECRYPT_MODE, key, new GCMParameterSpec(TAG_BITS, stored, 0, NONCE_BYTES));
            // A file that was given another's name doesn't pass for it.
            cipher.updateAAD(name.getBytes(StandardCharsets.UTF_8));
            return cipher.doFinal(stored, NONCE_BYTES, stored.length - NONCE_BYTES);
        } catch (KeyPermanentlyInvalidatedException | AEADBadTagException e) {
            return null;
        }
    }

    static synchronized void save(Context context, String name, byte[] secret)
        throws GeneralSecurityException, IOException {
        Cipher cipher = Cipher.getInstance(CIPHER);
        cipher.init(Cipher.ENCRYPT_MODE, key(true));
        cipher.updateAAD(name.getBytes(StandardCharsets.UTF_8));
        byte[] encrypted = cipher.doFinal(secret);
        byte[] nonce = cipher.getIV();
        byte[] stored = Arrays.copyOf(nonce, nonce.length + encrypted.length);
        System.arraycopy(encrypted, 0, stored, nonce.length, encrypted.length);

        AtomicFile file = file(context, name);
        File folder = file.getBaseFile().getParentFile();
        if (!folder.isDirectory() && !folder.mkdirs()) {
            throw new IOException("there is no place for secrets");
        }
        FileOutputStream output = file.startWrite();
        try {
            output.write(stored);
            file.finishWrite(output);
        } catch (IOException e) {
            file.failWrite(output);
            throw e;
        }
    }

    static synchronized void delete(Context context, String name) {
        file(context, name).delete();
    }

    static synchronized void deleteAll(Context context, String prefix) {
        String[] files = folder(context).list();
        if (files == null) {
            return;
        }
        for (String safe : files) {
            try {
                String name = new String(Base64.getUrlDecoder().decode(safe), StandardCharsets.UTF_8);
                if (name.startsWith(prefix)) {
                    delete(context, name);
                }
            } catch (IllegalArgumentException e) {
                // What Android leaves of a file that it was still writing has another ending.
                continue;
            }
        }
    }
}
