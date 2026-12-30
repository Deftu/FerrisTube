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

mod page {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "with-page-hooks",
        with: { "ferristube:extension/types": super::types },
    });
}

pub use base::ferristube::extension::{
    cards, clock, control, log, markers, pages, playing, settings, spots, store, types, web,
};
pub use base::{Extension, ExtensionPre};
pub use page::{WithPageHooks, WithPageHooksPre};
pub use playback::{WithPlaybackHooks, WithPlaybackHooksPre};
