package dev.deftu.ferristube;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.graphics.Insets;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.webkit.CookieManager;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebStorage;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;

/**
 * A page to sign in on. What it keeps goes to whoever asked for it, and is deleted from the phone's web view then,
 * and also before: nobody else in this app uses one.
 */
public final class SignInActivity extends Activity {
    private static final String TITLE = "title";
    private static final String START = "start";
    private static final String LANDING = "landing";
    private static final String PROOF = "proof";

    /** Gets the cookies, or null when the person leaves. */
    private static CompletableFuture<String> answer;

    private WebView page;
    private String landing;
    private String proof;

    /** Waits for the person, so it must not be called on the main thread. */
    static String signIn(Context context, String title, String start, String landing, String proof)
        throws InterruptedException, ExecutionException {
        CompletableFuture<String> mine = new CompletableFuture<>();
        synchronized (SignInActivity.class) {
            if (answer != null) {
                answer.complete(null);
            }
            answer = mine;
        }
        Intent intent = new Intent(context, SignInActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            .putExtra(TITLE, title).putExtra(START, start).putExtra(LANDING, landing).putExtra(PROOF, proof);
        Activity main = MainActivity.current();
        if (main != null) {
            intent.setFlags(0);
            main.startActivity(intent);
        } else {
            context.startActivity(intent);
        }
        return mine.get();
    }

    private static void finishWith(String cookies) {
        synchronized (SignInActivity.class) {
            if (answer != null) {
                answer.complete(cookies);
                answer = null;
            }
        }
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        String start = getIntent().getStringExtra(START);
        landing = getIntent().getStringExtra(LANDING);
        proof = getIntent().getStringExtra(PROOF);
        // Android can bring the page back after it ended the app. Nobody waits for it then.
        if (start == null || landing == null || proof == null || answer == null) {
            finish();
            return;
        }
        setTitle(getIntent().getStringExtra(TITLE));
        page = new WebView(this);
        page.setLayoutParams(new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.MATCH_PARENT));
        page.setOnApplyWindowInsetsListener(SignInActivity::keepClearOfBars);
        setContentView(page);
        WebSettings settings = page.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        page.setWebViewClient(new Client());
        forgetEverything(() -> page.loadUrl(start));
    }

    @SuppressWarnings("deprecation")
    private static WindowInsets keepClearOfBars(View view, WindowInsets insets) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Insets covered = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout()
                | WindowInsets.Type.ime());
            view.setPadding(covered.left, covered.top, covered.right, covered.bottom);
            return WindowInsets.CONSUMED;
        }
        return view.onApplyWindowInsets(insets);
    }

    private void forgetEverything(Runnable then) {
        CookieManager cookies = CookieManager.getInstance();
        cookies.removeAllCookies(removed -> {
            cookies.flush();
            then.run();
        });
        WebStorage.getInstance().deleteAllData();
        page.clearCache(true);
        page.clearFormData();
        page.clearHistory();
    }

    private final class Client extends WebViewClient {
        // Links of other kinds would open other apps.
        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            return !"https".equals(request.getUrl().getScheme());
        }

        @Override
        public void onPageFinished(WebView view, String url) {
            if (page == null || !url.startsWith(landing)) {
                return;
            }
            String cookies = CookieManager.getInstance().getCookie(landing);
            if (cookies == null || !hasCookie(cookies, proof)) {
                return;
            }
            page.setVisibility(View.INVISIBLE);
            forgetEverything(() -> {
                finishWith(cookies);
                finish();
            });
        }
    }

    private static boolean hasCookie(String cookies, String name) {
        for (String cookie : cookies.split(";")) {
            if (cookie.trim().startsWith(name + "=")) {
                return true;
            }
        }
        return false;
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (page != null && page.canGoBack()) {
            page.goBack();
        } else {
            super.onBackPressed();
        }
    }

    @Override
    protected void onDestroy() {
        if (page != null) {
            if (isFinishing()) {
                forgetEverything(() -> {});
            }
            page.destroy();
            page = null;
        }
        if (isFinishing()) {
            finishWith(null);
        }
        super.onDestroy();
    }
}
