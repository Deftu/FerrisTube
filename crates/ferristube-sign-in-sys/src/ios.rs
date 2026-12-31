use std::cell::{Cell, RefCell};
use std::ptr::{NonNull, eq};
use std::sync::mpsc::{Sender, channel};

use anyhow::{Context, Result};
use block2::{DynBlock, RcBlock};
use ferristube_ios_sys::{on_main, present};
use ferristube_sign_in_page::{NO_PASSKEYS, SignIn, SignInPage, has_landed, is_sent_to};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, extern_class, extern_methods, msg_send, sel,
};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSArray, NSHTTPCookie, NSString, NSURL, NSURLRequest};
use objc2_ui_kit::{
    NSLayoutConstraint, UIAdaptivePresentationControllerDelegate, UIBarButtonItem, UIBarButtonSystemItem, UIColor,
    UIContentSizeCategoryAdjusting, UIFont, UIFontTextStyleFootnote, UILabel, UINavigationBarAppearance,
    UINavigationController, UIPresentationController, UIResponder, UIView, UIViewController,
};
use objc2_web_kit::{
    WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKWebViewConfiguration,
    WKWebsiteDataStore,
};
use url::Url;

// WebKit's own `_WKNavigationActionPolicyAllowWithoutTryingAppLink`. With `Allow`, the way back to YouTube can end in
// YouTube's app, and nobody would ever be signed in here.
const ALLOW_HERE: WKNavigationActionPolicy = WKNavigationActionPolicy(WKNavigationActionPolicy::Allow.0 + 2);

// Around the hint, in points.
const SIDE: f64 = 16.0;
const GAP: f64 = 8.0;
// In seconds, for the last cookies of a page that never seems to end.
const PATIENCE: f64 = 3.0;

extern_class!(
    // `objc2-web-kit` only has the one for macOS, which is another kind of view.
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WKWebView"]
    struct WebView;
);

impl WebView {
    extern_methods!(
        #[unsafe(method(initWithFrame:configuration:))]
        #[unsafe(method_family = init)]
        fn new(this: Allocated<Self>, frame: CGRect, configuration: &WKWebViewConfiguration) -> Retained<Self>;

        #[unsafe(method(loadRequest:))]
        #[unsafe(method_family = none)]
        fn load(&self, request: &NSURLRequest) -> Option<Retained<WKNavigation>>;

        // It's only held weakly.
        #[unsafe(method(setNavigationDelegate:))]
        #[unsafe(method_family = none)]
        fn set_delegate(&self, delegate: Option<&ProtocolObject<dyn WKNavigationDelegate>>);

        #[unsafe(method(setAllowsBackForwardNavigationGestures:))]
        #[unsafe(method_family = none)]
        fn set_swipes_back(&self, swipes: bool);

        #[unsafe(method(URL))]
        #[unsafe(method_family = none)]
        fn address(&self) -> Option<Retained<NSURL>>;
    );
}

thread_local! {
    // On the main thread. The answer is `Cancelled` once this is dropped without another one.
    static OPEN: RefCell<Option<Retained<Visit>>> = const { RefCell::new(None) };
}

struct State {
    landing: Url,
    proof: String,
    answer: Sender<SignIn>,
    // Only in memory, and gone with the page.
    store: Retained<WKWebsiteDataStore>,
    page: Retained<WebView>,
    content: Retained<UIViewController>,
    controller: Retained<UIViewController>,
    has_landed: Cell<bool>,
}

define_class!(
    // SAFETY: `NSObject` has no rules for its subclasses, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct Visit;

    impl Visit {
        #[unsafe(method(cancel:))]
        fn cancel(&self, _: Option<&AnyObject>) {
            self.dismiss();
            self.leave();
        }

        #[unsafe(method(settle))]
        fn settle(&self) {
            self.look(Self::finish);
        }
    }

    // SAFETY: it has no conditions.
    unsafe impl NSObjectProtocol for Visit {}

    // SAFETY: the method has the types of the protocol.
    unsafe impl UIAdaptivePresentationControllerDelegate for Visit {
        // The person has pulled the page down.
        #[unsafe(method(presentationControllerDidDismiss:))]
        fn did_dismiss(&self, _: &UIPresentationController) {
            self.leave();
        }
    }

    // SAFETY: the methods have the types of the protocol.
    unsafe impl WKNavigationDelegate for Visit {
        // Links of other kinds would open other apps.
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(
            &self,
            view: &WebView,
            action: &WKNavigationAction,
            answer: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            // SAFETY: neither has any conditions.
            let (request, target) = unsafe { (action.request(), action.targetFrame()) };
            let scheme = request.URL().and_then(|url| url.scheme()).map(|scheme| scheme.to_string());
            let is_page = matches!(scheme.as_deref(), Some("https" | "about"));
            if is_page && target.is_none() {
                // There are no other windows here.
                view.load(&request);
            }
            answer.call((if is_page && target.is_some() { ALLOW_HERE } else { WKNavigationActionPolicy::Cancel },));
        }

        // Nobody has to see YouTube's own page.
        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, _: &WebView, _: Option<&WKNavigation>) {
            if self.is_at_the_end() {
                self.look(|visit, _| visit.hide());
            }
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, _: &WebView, _: Option<&WKNavigation>) {
            if self.is_at_the_end() {
                self.look(Self::finish);
            }
        }
    }
);

impl Visit {
    fn new(state: State, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(state);
        // SAFETY: `init` is the initializer of `NSObject`.
        unsafe { msg_send![super(this), init] }
    }

    fn is_at_the_end(&self) -> bool {
        let address = self.ivars().page.address().and_then(|address| address.absoluteString());
        let is_there = address.is_some_and(|address| has_landed(&address.to_string()));
        if is_there {
            self.ivars().has_landed.set(true);
        }
        is_there
    }

    // Only goes on with somebody who is signed in.
    fn look(&self, then: fn(&Self, String)) {
        let visit = self.retain();
        let found = RcBlock::new(move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
            let State { landing, proof, .. } = visit.ivars();
            // SAFETY: the system passes a list that lives until the call is over.
            if let Some(cookies) = cookies_for(unsafe { cookies.as_ref() }, landing, proof) {
                then(&visit, cookies);
            }
        });
        // SAFETY: the system calls the block on the main thread, where all of this is.
        unsafe { self.ivars().store.httpCookieStore().getAllCookies(&found) };
    }

    fn hide(&self) {
        let State { page, content, .. } = self.ivars();
        if page.isHidden() {
            return;
        }
        content.setTitle(Some(&NSString::from_str("Signing in...")));
        for part in page.superview().iter().flat_map(|all| all.subviews()) {
            part.setHidden(true);
        }
        // SAFETY: this has such a method, without arguments. The system keeps it until then.
        unsafe { msg_send![self, performSelector: sel!(settle), withObject: None::<&AnyObject>, afterDelay: PATIENCE] }
    }

    fn finish(&self, cookies: String) {
        if self.is_open() {
            let _ = self.ivars().answer.send(SignIn::Cookies(cookies));
            self.dismiss();
            self.forget();
        }
    }

    // The person goes. Whoever is signed in by then stays signed in.
    fn leave(&self) {
        if !self.ivars().has_landed.get() {
            return self.forget();
        }
        let visit = self.retain();
        let found = RcBlock::new(move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
            let State { landing, proof, answer, .. } = visit.ivars();
            // SAFETY: the system passes a list that lives until the call is over.
            if let Some(cookies) = cookies_for(unsafe { cookies.as_ref() }, landing, proof) {
                let _ = answer.send(SignIn::Cookies(cookies));
            }
            visit.forget();
        });
        // SAFETY: as in `look`.
        unsafe { self.ivars().store.httpCookieStore().getAllCookies(&found) };
    }

    fn dismiss(&self) {
        self.ivars().controller.dismissViewControllerAnimated_completion(true, None);
    }

    fn is_open(&self) -> bool {
        OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| eq(&**open, self)))
    }

    // A later one may be open already.
    fn forget(&self) {
        if let Some(visit) = OPEN.with_borrow_mut(|open| open.take_if(|open| eq(&**open, self))) {
            // UIKit may be in the middle of a call to it.
            let _ = Retained::autorelease_ptr(visit);
        }
    }
}

// Nothing before somebody is signed in.
fn cookies_for(cookies: &NSArray<NSHTTPCookie>, landing: &Url, proof: &str) -> Option<String> {
    let cookies =
        cookies.iter().filter(|cookie| is_sent_to(landing, &cookie.domain().to_string(), &cookie.path().to_string()));
    let pairs: Vec<_> = cookies.map(|cookie| (cookie.name().to_string(), cookie.value().to_string())).collect();
    pairs.iter().any(|(name, _)| name == proof).then(|| {
        let pairs: Vec<_> = pairs.iter().map(|(name, value)| format!("{name}={value}")).collect();
        pairs.join("; ")
    })
}

// Shows the page above the app and waits for the person, so it must not run on the main thread. The profile isn't used,
// as nothing is ever written to the disk.
pub fn sign_in(page: SignInPage) -> Result<SignIn> {
    let (answer, answered) = channel();
    let landing = Url::parse(&page.landing).context("the page to come back to")?;
    let start = NSURL::URLWithString(&NSString::from_str(&page.start)).context("the page to start with")?;
    on_main(move |main| open(&page, landing, &start, answer, main));
    Ok(answered.recv().unwrap_or(SignIn::Cancelled))
}

// The hint has its place from the start, so the page never moves for it.
fn with_hint(page: &WebView, main: MainThreadMarker) -> Retained<UIView> {
    let all = UIView::initWithFrame(UIView::alloc(main), CGRect::ZERO);
    all.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));
    let hint = UILabel::initWithFrame(UILabel::alloc(main), CGRect::ZERO);
    hint.setText(Some(&NSString::from_str(NO_PASSKEYS)));
    hint.setNumberOfLines(0);
    // SAFETY: the style is a constant of the framework, and neither the font nor the color is ever missing.
    unsafe {
        hint.setFont(Some(&UIFont::preferredFontForTextStyle(UIFontTextStyleFootnote)));
        hint.setTextColor(Some(&UIColor::secondaryLabelColor()));
    }
    hint.setAdjustsFontForContentSizeCategory(true);
    let parts: [&UIView; 2] = [&hint, page];
    for part in parts {
        part.setTranslatesAutoresizingMaskIntoConstraints(false);
        all.addSubview(part);
    }
    let safe = all.safeAreaLayoutGuide();
    let places = [
        hint.topAnchor().constraintEqualToAnchor_constant(&safe.topAnchor(), GAP),
        hint.leadingAnchor().constraintEqualToAnchor_constant(&safe.leadingAnchor(), SIDE),
        hint.trailingAnchor().constraintEqualToAnchor_constant(&safe.trailingAnchor(), -SIDE),
        page.topAnchor().constraintEqualToAnchor_constant(&hint.bottomAnchor(), GAP),
        page.leadingAnchor().constraintEqualToAnchor(&all.leadingAnchor()),
        page.trailingAnchor().constraintEqualToAnchor(&all.trailingAnchor()),
        page.bottomAnchor().constraintEqualToAnchor(&all.bottomAnchor()),
    ];
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&places), main);
    all
}

fn open(page: &SignInPage, landing: Url, start: &NSURL, answer: Sender<SignIn>, main: MainThreadMarker) {
    // SAFETY: none of them has any conditions on the main thread.
    let (store, configuration) = unsafe {
        let store = WKWebsiteDataStore::nonPersistentDataStore(main);
        let configuration = WKWebViewConfiguration::new(main);
        configuration.setWebsiteDataStore(&store);
        (store, configuration)
    };
    let view = WebView::new(WebView::alloc(main), CGRect::ZERO, &configuration);
    view.set_swipes_back(true);
    let content = UIViewController::init(UIViewController::alloc(main));
    content.setView(Some(&with_hint(&view, main)));
    content.setTitle(Some(&NSString::from_str(&page.title)));
    let framed = UINavigationController::initWithRootViewController(UINavigationController::alloc(main), &content);
    // Without this, the bar is see-through and the page shows behind its words.
    let solid = UINavigationBarAppearance::new(main);
    solid.configureWithOpaqueBackground();
    // The hint below belongs to it.
    solid.setShadowColor(None);
    let bar = framed.navigationBar();
    bar.setStandardAppearance(&solid);
    bar.setCompactAppearance(Some(&solid));
    bar.setScrollEdgeAppearance(Some(&solid));
    bar.setCompactScrollEdgeAppearance(Some(&solid));
    let state = State {
        landing,
        proof: page.proof_cookie.clone(),
        answer,
        store,
        page: view.clone(),
        content: content.clone(),
        controller: framed.clone().into_super(),
        has_landed: Cell::new(false),
    };
    let visit = Visit::new(state, main);

    view.set_delegate(Some(ProtocolObject::from_ref(&*visit)));
    let target: &AnyObject = &visit;
    // SAFETY: the target has this method, with the type that UIKit wants. UIKit only holds it weakly.
    let cancel = unsafe {
        UIBarButtonItem::initWithBarButtonSystemItem_target_action(
            UIBarButtonItem::alloc(main),
            UIBarButtonSystemItem::Cancel,
            Some(target),
            Some(sel!(cancel:)),
        )
    };
    content.navigationItem().setLeftBarButtonItem(Some(&cancel));
    if let Some(presentation) = framed.presentationController() {
        // SAFETY: it's only held weakly, and lives until the page is gone.
        unsafe { presentation.setDelegate(Some(ProtocolObject::from_ref(&*visit))) };
    }
    if present(&framed, main) {
        view.load(&NSURLRequest::requestWithURL(start));
        let old = OPEN.replace(Some(visit));
        drop(old);
    }
}
