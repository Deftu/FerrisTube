// Adapted from rustls-platform-verifier (MIT, 1Password). See THIRD-PARTY.md.
package org.rustls.platformverifier;

import android.content.Context;
import android.net.http.X509TrustManagerExtensions;
import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.security.MessageDigest;
import java.security.cert.CertPathValidator;
import java.security.cert.CertPathValidatorException;
import java.security.cert.Certificate;
import java.security.cert.CertificateException;
import java.security.cert.CertificateExpiredException;
import java.security.cert.CertificateFactory;
import java.security.cert.CertificateNotYetValidException;
import java.security.cert.CertificateRevokedException;
import java.security.cert.PKIXBuilderParameters;
import java.security.cert.PKIXRevocationChecker;
import java.security.cert.X509Certificate;
import java.util.Arrays;
import java.util.Collections;
import java.util.Date;
import java.util.EnumSet;
import java.util.List;
import javax.net.ssl.TrustManager;
import javax.net.ssl.TrustManagerFactory;
import javax.net.ssl.X509TrustManager;
import javax.security.auth.x500.X500Principal;

/**
 * Asks Android whether to trust a server. The Rust crate {@code rustls-platform-verifier} 0.7 calls this class by its
 * name, and its own version of it is in Kotlin, which would bring Kotlin's library along. Android follows the app's
 * network security configuration here, and the certificates that the person or their company has added.
 */
final class CertificateVerifier {
    private static X509TrustManagerExtensions trust;
    private static KeyStore authorities;

    private CertificateVerifier() {}

    private static synchronized X509TrustManagerExtensions trust() throws GeneralSecurityException {
        if (trust == null) {
            TrustManagerFactory factory = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
            factory.init((KeyStore) null);
            for (TrustManager manager : factory.getTrustManagers()) {
                if (manager instanceof X509TrustManager) {
                    trust = new X509TrustManagerExtensions((X509TrustManager) manager);
                    return trust;
                }
            }
            throw new GeneralSecurityException("there is no trust manager");
        }
        return trust;
    }

    private static synchronized KeyStore authorities() throws GeneralSecurityException, IOException {
        if (authorities == null) {
            KeyStore store = KeyStore.getInstance("AndroidCAStore");
            store.load(null);
            authorities = store;
        }
        return authorities;
    }

    /** Whether Android itself brought this authority, and not the person or their company. */
    private static boolean isPublic(X509Certificate root) throws GeneralSecurityException, IOException {
        X500Principal name = root.getSubjectX500Principal();
        byte[] digest = MessageDigest.getInstance("MD5").digest(name.getEncoded());
        String hash = String.format("%02x%02x%02x%02x", digest[3], digest[2], digest[1], digest[0]);
        File folder = new File(System.getenv("ANDROID_ROOT"), "etc/security/cacerts");
        for (int i = 0; new File(folder, hash + "." + i).exists(); i++) {
            // It's null for an authority that the person has turned off.
            Certificate anchor = authorities().getCertificate("system:" + hash + "." + i);
            if (anchor instanceof X509Certificate && anchor.getPublicKey().equals(root.getPublicKey())
                && ((X509Certificate) anchor).getSubjectX500Principal().equals(name)) {
                return true;
            }
        }
        return false;
    }

    /**
     * Fails if the server's certificate was revoked. Only that one is checked, because authorities in use leave out
     * where to ask about their own. Without an answer from the server, Android asks the authority, and no answer at all
     * counts as good. Private authorities rarely answer, so they are only checked if the server sent something.
     */
    private static void checkRevocation(List<X509Certificate> chain, byte[] ocspResponse)
        throws GeneralSecurityException, IOException {
        if (ocspResponse == null && !isPublic(chain.get(chain.size() - 1))) {
            return;
        }
        CertPathValidator validator = CertPathValidator.getInstance("PKIX");
        PKIXRevocationChecker checker = (PKIXRevocationChecker) validator.getRevocationChecker();
        checker.setOptions(EnumSet.of(PKIXRevocationChecker.Option.SOFT_FAIL,
            PKIXRevocationChecker.Option.ONLY_END_ENTITY));
        if (ocspResponse != null) {
            checker.setOcspResponses(Collections.singletonMap(chain.get(0), ocspResponse));
        }
        PKIXBuilderParameters parameters = new PKIXBuilderParameters(authorities(), null);
        parameters.setCertPathCheckers(Collections.singletonList(checker));
        // This is about Android's own checker, which would ask about the whole chain. Ours runs either way.
        parameters.setRevocationEnabled(false);
        validator.validate(CertificateFactory.getInstance("X.509").generateCertPath(chain), parameters);
    }

    private static boolean isRevoked(Throwable error) {
        for (Throwable cause = error; cause != null; cause = cause.getCause()) {
            if (cause instanceof CertificateRevokedException || cause instanceof CertPathValidatorException
                && ((CertPathValidatorException) cause).getReason() == CertPathValidatorException.BasicReason.REVOKED) {
                return true;
            }
        }
        return false;
    }

    /** The first certificate is the server's own. */
    @SuppressWarnings("unused")
    private static VerificationResult verifyCertificateChain(Context context, String serverName, String authType,
        String[] allowedUsages, byte[] ocspResponse, long time, byte[][] chain) {
        X509Certificate[] certificates = new X509Certificate[chain.length];
        try {
            CertificateFactory factory = CertificateFactory.getInstance("X.509");
            for (int i = 0; i < chain.length; i++) {
                Certificate certificate = factory.generateCertificate(new ByteArrayInputStream(chain[i]));
                certificates[i] = (X509Certificate) certificate;
            }
        } catch (CertificateException e) {
            return new VerificationResult(VerificationResult.INVALID_ENCODING, e.toString());
        }
        try {
            certificates[0].checkValidity(new Date(time));
        } catch (CertificateExpiredException | CertificateNotYetValidException e) {
            return new VerificationResult(VerificationResult.EXPIRED, e.toString());
        }
        try {
            List<String> usages = certificates[0].getExtendedKeyUsage();
            if (usages != null && usages.stream().noneMatch(Arrays.asList(allowedUsages)::contains)) {
                return new VerificationResult(VerificationResult.INVALID_EXTENSION, "it isn't for servers");
            }
        } catch (CertificateException | NullPointerException e) {
            return new VerificationResult(VerificationResult.INVALID_EXTENSION, e.toString());
        }

        X509TrustManagerExtensions trust;
        try {
            trust = trust();
        } catch (GeneralSecurityException e) {
            return new VerificationResult(VerificationResult.UNAVAILABLE, e.toString());
        }
        List<X509Certificate> trusted;
        try {
            trusted = trust.checkServerTrusted(certificates, authType, serverName);
        } catch (CertificateException e) {
            if (isRevoked(e)) {
                return new VerificationResult(VerificationResult.REVOKED, e.toString());
            }
            for (Throwable cause = e; cause != null; cause = cause.getCause()) {
                if (cause instanceof CertificateExpiredException) {
                    return new VerificationResult(VerificationResult.EXPIRED, e.toString());
                }
            }
            return new VerificationResult(VerificationResult.UNKNOWN_CERTIFICATE, e.toString());
        } catch (RuntimeException e) {
            return new VerificationResult(VerificationResult.UNAVAILABLE, e.toString());
        }

        try {
            checkRevocation(trusted, ocspResponse);
            return new VerificationResult(VerificationResult.OK, null);
        } catch (CertPathValidatorException e) {
            // Many authorities no longer name a place to ask, and Android calls that an error even with SOFT_FAIL. The
            // chain itself was accepted above, so only a real revocation counts.
            return isRevoked(e) ? new VerificationResult(VerificationResult.REVOKED, e.toString())
                : new VerificationResult(VerificationResult.OK, null);
        } catch (GeneralSecurityException | IOException | RuntimeException e) {
            return new VerificationResult(VerificationResult.UNAVAILABLE, e.toString());
        }
    }
}
