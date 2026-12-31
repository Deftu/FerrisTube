mod base {
    wasmtime::component::bindgen!({ path: "wit", world: "extension", additional_derives: [PartialEq] });
}

mod playback {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "with-playback-hooks",
        with: { "ferristube:extension/types": super::types },
    });
}

mod picture_hooks {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "with-picture-hooks",
        with: {
            "ferristube:extension/types": super::types,
            "ferristube:extension/picture": super::picture,
        },
    });
}

mod page {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "with-page-hooks",
        with: { "ferristube:extension/types": super::types },
    });
}

pub use base::ferristube::extension::{
    cards, clock, control, log, markers, pages, picture, playing, settings, spots, store, types, web,
};
pub use base::{Extension, ExtensionPre};
pub use page::{WithPageHooks, WithPageHooksPre};
pub use picture_hooks::{WithPictureHooks, WithPictureHooksPre};
pub use playback::{WithPlaybackHooks, WithPlaybackHooksPre};
