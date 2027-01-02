# Third-party code and artwork

FerrisTube is licensed under GPL-3.0-only. This file lists what was copied or adapted from other projects, and the licences that apply to it.

## Aeri

- Source: <https://github.com/grapedjuice/aeri>, commit `a5bff248e6b099e1e8a62af447431a650c0f5d40`
- Licence: GPL-3.0-only, the same text as [`LICENSE`](LICENSE)
- Copyright: the Aeri authors. The project has no copyright line of its own.

Adapted for FerrisTube and changed in December 2026:

| File | What comes from Aeri |
| --- | --- |
| `crates/ferristube-account/src/session.rs` | Signing requests, and taking over replaced cookies |
| `crates/ferristube-account/src/account.rs` | Renewing the session |
| `crates/ferristube-account/src/sign_in.rs` | Running the sign-in window as a second process |
| `crates/ferristube-account-sys/src/vault.rs` | Storing secrets in parts |
| `crates/ferristube-sign-in-sys/src/window.rs`, `crates/ferristube-sign-in-page/src/window.rs` | The sign-in window |
| `crates/ferristube-challenge/src/script.rs`, `solver.rs` | Running the challenge solver and keeping its results |
| `crates/ferristube-innertube/src/api.rs` | The player request, made as a TV |
| `crates/ferristube-innertube/src/ads.rs` | Finding the ads before a video |
| `crates/ferristube-gpui-sys/src/windows/shortcuts.rs` | Changing the icon of FerrisTube's shortcuts |

## GPUI

- Source: <https://github.com/zed-industries/gpui>, version 0.3.0
- Licence: Apache-2.0
- Copyright 2022 - 2025 Zed Industries, Inc.

| Where | What | Changes |
| --- | --- | --- |
| `vendor/gpui` | The `gpui` crate | [`PATCHES.md`](vendor/gpui/PATCHES.md) |
| `vendor/gpui_platform_android` | The crate of the draft [#581](https://github.com/zed-industries/gpui/pull/581), not of version 0.3.0 | [`PATCHES.md`](vendor/gpui_platform_android/PATCHES.md) |
| `vendor/gpui_platform_apple` | The `gpui_platform_apple` crate | [`PATCHES.md`](vendor/gpui_platform_apple/PATCHES.md) |
| `vendor/gpui_platform_ios` | The `gpui_platform_ios` crate | [`PATCHES.md`](vendor/gpui_platform_ios/PATCHES.md) |
| `vendor/gpui_platform_linux` | The `gpui_platform_linux` crate | [`PATCHES.md`](vendor/gpui_platform_linux/PATCHES.md) |
| `vendor/gpui_platform_windows` | The `gpui_platform_windows` crate | [`PATCHES.md`](vendor/gpui_platform_windows/PATCHES.md) |
| `vendor/gpui_renderer_d3d11` | The `gpui_renderer_d3d11` crate | [`PATCHES.md`](vendor/gpui_renderer_d3d11/PATCHES.md) |
| `vendor/gpui_renderer_wgpu` | The `gpui_renderer_wgpu` crate | [`PATCHES.md`](vendor/gpui_renderer_wgpu/PATCHES.md) |
| `crates/ferristube-notifications-sys/src/macos/delegate.rs` | The delegate for notifications in `gpui_platform_macos` | Only hears about clicks |
| `crates/ferristube-ui/src/text_input.rs` | The text input example, `examples/input.rs` | Turned into the link box |

The licence text is in [`licenses/Apache-2.0.txt`](licenses/Apache-2.0.txt), and beside each vendored crate.

The vendored crates contain code that GPUI adapted from other projects:

| Source | Where | Licence |
| --- | --- | --- |
| [Windows Terminal](https://github.com/microsoft/terminal), commit `1283c0f5b99a2961673249fa77c6b986efb5086c`. Copyright (c) Microsoft Corporation. | `vendor/gpui/src/platform.rs`, `vendor/gpui_renderer_d3d11/src/shaders.hlsl`, `vendor/gpui_renderer_wgpu/src/shaders.wgsl` | [MIT](licenses/MIT-windows-terminal.txt) |
| [Slug](https://github.com/EricLengyel/Slug), commit `be3c13eb7d63f9e8aa5c583e42d92c374cb91d98`. Copyright (c) 2017 Eric Lengyel. | `vendor/gpui_renderer_d3d11/src/shaders.hlsl`, `vendor/gpui_renderer_wgpu/src/shaders.wgsl`, `vendor/gpui_platform_apple/src/shaders.metal` | [MIT](licenses/MIT-slug.txt), chosen from MIT or Apache-2.0 |
| [arboard](https://github.com/1Password/arboard). Copyright 2022 The Arboard contributors. | `vendor/gpui_platform_linux/src/linux/x11/clipboard.rs` | [Apache-2.0](licenses/Apache-2.0.txt), chosen from MIT or Apache-2.0 |
| [winit](https://github.com/rust-windowing/winit), version 0.29.11 | `mode_refresh_rate` in `vendor/gpui_platform_linux/src/linux/x11/client.rs` | [Apache-2.0](licenses/Apache-2.0.txt) |
| [Windows classic samples](https://github.com/microsoft/Windows-classic-samples). Copyright (c) Microsoft Corporation. | `vendor/gpui_platform_windows/src/destination_list.rs` | MIT, with the same words as for [Windows Terminal](licenses/MIT-windows-terminal.txt) |
| Android's `SplineOverScroller`. Copyright The Android Open Source Project. | `vendor/gpui/src/gestures.rs` | [Apache-2.0](licenses/Apache-2.0.txt) |

## wgpu

- Source: <https://github.com/gfx-rs/wgpu>, the crate `wgpu-hal`, version 31.0.1
- Licence: MIT or Apache-2.0
- Copyright (c) 2026 The gfx-rs developers
- Where: `vendor/wgpu-hal`. [`PATCHES.md`](vendor/wgpu-hal/PATCHES.md) has the change.

Both licence texts are beside it.

## Ambient light for YouTube

- Source: <https://github.com/WesselKroos/youtube-ambilight>, commit `1f77c15730d4b38212e70bb7ac42e2417082eb67`
- Licence: [MIT](licenses/MIT-youtube-ambilight.txt)
- Copyright (c) 2017 Wessel Kroos
- Where: how the glow spreads and fades, in `vendor/gpui_renderer_wgpu/src/shaders_glow.wgsl`, `crates/ferristube-gpui-sys/src/linux/glow.rs`, `vendor/gpui_renderer_d3d11/src/shaders.hlsl`, `vendor/gpui_platform_apple/src/shaders.metal` and the `glow.rs` files in `crates/ferristube-gpui-sys/src`

## yt-dlp/ejs

- Source: <https://github.com/yt-dlp/ejs>, version 0.9.0
- Licence: Unlicense
- Where: `crates/ferristube-challenge/assets/yt.solver.core.js` and `yt.solver.lib.min.js`, unchanged except for line endings

`yt.solver.lib.min.js` bundles two libraries. Their full licence texts are in the comment at the top of that file, which has to stay there.

| Library | Version | Licence | Copyright |
| --- | --- | --- | --- |
| [meriyah](https://github.com/meriyah/meriyah) | 7.4.2 | [ISC](licenses/ISC-meriyah.txt) | Copyright (c) 2019 and later, KFlash and others. |
| [astring](https://github.com/davidbonnet/astring) | 1.9.0 | [MIT](licenses/MIT-astring.txt) | Copyright (c) 2015, David Bonnet <david@bonnet.cc> |

## rustls-platform-verifier

- Source: <https://github.com/rustls/rustls-platform-verifier>, commit `252e25161a91af476cbea620e29d277592d27ec7`
- Licence: [MIT](licenses/MIT-rustls-platform-verifier.txt), chosen from MIT or Apache-2.0
- Copyright (c) 2022 1Password
- Where: `crates/ferristube-android-sys/java/org/rustls/platformverifier`, a shorter version in Java of its two Kotlin classes, with the names that the Rust crate looks for

## Material Symbols

- Source: <https://github.com/google/material-design-icons>, taken from `master` in December 2026
- Licence: [Apache-2.0](licenses/Apache-2.0.txt)
- Copyright: Google
- Where: `crates/ferristube-look/assets/icons`, except `spinner.svg`, `logo.svg`, `ambient-light.svg`, `autoscroll.svg` and `summary.svg`, which were drawn for FerrisTube, and the two YouTube icons below

They are the rounded ones, 24 pixels, with a weight of 400, or 300 for `notifications-light.svg` and `search-light.svg`. Most were only renamed. These were changed:

- `link-time.svg` is `link` with a small clock at its corner, which was drawn for FerrisTube.
- `play-outline.svg` is `play_arrow` with less space around it.
- `remix.svg` is `cached` with a plus in the middle.
- `settings-outline.svg` is `settings` with a hole in the middle.
- `share.svg` is `reply` from the older Material Icons, mirrored and drawn as an outline.
- `shorts.svg` and `shorts-filled.svg` are from the older Material Icons too. The first has a thicker line.
- `volume-low.svg` is `volume_up` without its outer wave.

## Roboto

- Source: <https://github.com/google/fonts>, `ofl/roboto` and `ofl/robotocondensed`
- Licence: [OFL-1.1](licenses/OFL-1.1-Roboto.txt)
- Copyright 2011 The Roboto Project Authors (<https://github.com/googlefonts/roboto-3-classic>)
- Where: `crates/ferristube-look/assets/fonts`

The files are single weights cut out of the variable fonts: Roboto 400, 500 and 700, and Roboto Condensed 600. `FerrisTubePictures.ttf` is our own: it only has one empty letter, as high as Roboto.

## YouTube app icons

You can switch FerrisTube's icon to one of these. YouTube's name and logo are trademarks of Google.

| Icon | Files in `apps/desktop/assets`, `crates/ferristube-look/assets` and `apps/mobile/android/res` | Where it comes from |
| --- | --- | --- |
| YouTube | `icons/youtube.svg`, `icons/youtube-play.svg`, `youtube.ico`, `drawable/youtube.xml` | The YouTube icon from [Simple Icons](https://github.com/simple-icons/simple-icons), CC0-1.0, cut into two parts |
| Classic TV | `classic-tv.svg`, `classic-tv.ico` | Redrawn for FerrisTube to look like the YouTube icon on the first iPhones, which Apple designed |

## Videos in the pictures of the documentation

`docs/screenshot.webp` and the pictures in `docs/src/images` show FerrisTube with these videos from Wikimedia Commons. The first one is playing, and the others are the suggestions beside it. They are single frames, made smaller and cut, with FerrisTube around or over them. Their authors have nothing to do with FerrisTube.

| Video | Author | Licence |
| --- | --- | --- |
| [Stegeborgsleden](https://commons.wikimedia.org/wiki/File:Stegeborgsleden.webm) | Jan Ainali | [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/) |
| [Pramo inter Angern ĉe Moravo kaj Záhorská Ves](https://commons.wikimedia.org/wiki/File:Pramo_inter_Angern_%C4%89e_Moravo_kaj_Z%C3%A1horsk%C3%A1_Ves_-_video.webm) | Tokfo | [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) |
| [Nohsngithiang Falls](https://commons.wikimedia.org/wiki/File:Nohsngithiang_Falls.webm) | Wann Majaw | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| [Balloon Fiesta Albuquerque mass ascension](https://commons.wikimedia.org/wiki/File:Balloon_Fiesta_Albuquerque_mass_ascension_2023-10-14_07-53-12_1.crf23.3840x2160.webm) | G. Edward Johnson | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| [Athirapally falls](https://commons.wikimedia.org/wiki/File:Athirapally_falls.webm) | Shyamal | [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) |
| [East Lake Tohopekaliga May 2023](https://commons.wikimedia.org/wiki/File:East_Lake_Tohopekaliga_May_2023.webm) | Benoît Prieur | [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/) |

## Extension services

Four of the built-in extensions ask a public service about a video or its channel. SponsorBlock and DeArrow are off until you turn them on. Context asks only when you open it, unless you change that. None of the services' code or data is in this repository.

| Extension | Service | Licence of the data |
| --- | --- | --- |
| SponsorBlock | [sponsor.ajay.app](https://sponsor.ajay.app) | [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/) |
| DeArrow | [dearrow.ajay.app](https://dearrow.ajay.app) | [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/) |
| Return YouTube Dislike | [returnyoutubedislike.com](https://returnyoutubedislike.com) | Free to use with a link to the service |
| Context | [Wikipedia](https://en.wikipedia.org) | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). FerrisTube links to the article and the licence. |
| Context | [Wikidata](https://www.wikidata.org) | [CC0-1.0](https://creativecommons.org/publicdomain/zero/1.0/). It's only used to find the right article. |
| Context | [Google Fact Check Tools](https://toolbox.google.com/factcheck/explorer) | Each review belongs to its publisher, and FerrisTube links to it. You need your own Google key. |

SponsorBlock and DeArrow data can't be used commercially.

## Voice search

- [whisper.cpp](https://github.com/ggml-org/whisper.cpp), version 1.8.3. Licence: [MIT](licenses/MIT-whisper.cpp.txt). Copyright (c) 2023-2024 The ggml authors. The `whisper-rs-sys` crate builds it into the program. It isn't in this repository.
- The "base" [Whisper](https://github.com/openai/whisper) model. Licence: [MIT](licenses/MIT-whisper-openai.txt). Copyright (c) 2022 OpenAI. FerrisTube doesn't include it. It downloads the smaller copy that whisper.cpp's authors [publish on Hugging Face](https://huggingface.co/ggerganov/whisper.cpp) when you ask for it.

## FFmpeg and dav1d in the phone apps

For [Android](crates/ferristube-build-sys/android/ffmpeg.sh) and for [iPhones](crates/ferristube-build-sys/ios/ffmpeg.sh), a script builds both from their unchanged sources, with only the parts that the app uses. They become a part of the app itself. They aren't in this repository.

| Library | Version | Licence | Copyright |
| --- | --- | --- | --- |
| [FFmpeg](https://ffmpeg.org) | [8.1.4](https://ffmpeg.org/releases/ffmpeg-8.1.4.tar.xz) | LGPL-2.1-or-later | The FFmpeg developers |
| [dav1d](https://code.videolan.org/videolan/dav1d) | [1.5.5](https://downloads.videolan.org/pub/videolan/dav1d/1.5.5/dav1d-1.5.5.tar.xz) | BSD-2-Clause | VideoLAN and the dav1d authors |

The APK and the IPA have both licence texts, as `ffmpeg.txt` and `dav1d.txt`. To use another version of either, change the script and build the app again.

## Linked libraries

The Rust crates that FerrisTube links to are not copied into this repository. `Cargo.lock` lists them, and their licences allow use in a GPL-3.0-only program. One of them is [Wasmtime](https://github.com/bytecodealliance/wasmtime), which runs the extensions that people install, on computers and phones. Its compiler Cranelift makes machine code out of them. On iPhones, its interpreter Pulley runs them instead. All three are under the Apache License 2.0 with the LLVM exception. FFmpeg is linked as separate DLLs and isn't in this repository either. The phone app is the exception, as said above.

The packages include the licences of all of these. `licenses/rust-crates.html` has those of the crates. On Linux, `rust-crates-sign-in.html` beside it has those of the sign-in window. `licenses/ffmpeg` has FFmpeg's licence and says which source code it was built from. FFmpeg is under the LGPL or the GPL, depending on how it was built. Nobody may share one built with `--enable-nonfree`, so the packager refuses it.

In the APK, all licences are in `assets/licenses`, and in the IPA in `licenses`. The phone app shows them in its settings, under "Licences".
