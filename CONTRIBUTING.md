# Contributing

You can help by reporting bugs or by changing the code.

To add something of your own to the video page, you can write an extension without building FerrisTube. [Your first extension](https://deftu.github.io/FerrisTube/first-extension.html) takes about 15 minutes.

## Report a bug

[Open an issue](https://github.com/Deftu/FerrisTube/issues) and say:

- What you did, step by step, what happened, and what you expected.
- Which FerrisTube you have (Settings, About), and which system.
- For anything about the picture: your graphics card, and whether the display is in HDR mode. "Stats for nerds" in the menu of the player shows the codec.
- Whether it also happens on youtube.com, and with your extensions turned off.
- A link to a public video where it happens, if it depends on the video.

Report each bug in its own issue. A screenshot helps, but check that it doesn't show your name or account.

Attach a report: open Settings, About and choose "Save a report". If FerrisTube doesn't open, take the newest file from the [log folder](docs/privacy.md#logs). Read it before you share it.

If you find a security problem, don't open a public issue. [Report it privately](https://github.com/Deftu/FerrisTube/security/advisories/new), where only the maintainers can read it. [SECURITY.md](SECURITY.md) says what to write.

## Before you write code

For a small fix, just open a pull request. If users will notice the change, or it touches many files, open an issue first so we can agree on it before you put work into it.

## Build FerrisTube

FerrisTube builds on Windows, Linux and macOS, but we only use it every day on Windows. On Windows you need:

- The stable Rust toolchain, recent enough for edition 2024
- Visual Studio's C++ build tools and the Windows SDK, which includes the `fxc.exe` shader compiler
- A shared development build of FFmpeg, with headers, import libraries and DLLs
- libclang, which bindgen uses to read FFmpeg's headers
- [CMake](https://cmake.org), which builds the speech recognizer

Use FFmpeg 6.1.1 if you can, because we haven't tested any other version. The Rust bindings support 3.4 to 9.1. Without `libdav1d` in it, AV1 videos need a graphics card that can decode them.

Set these variables before you build:

| Variable | Value |
| --- | --- |
| `FFMPEG_DIR` | The FFmpeg folder that contains `bin`, `include` and `lib` |
| `LIBCLANG_PATH` | The folder that contains `libclang.dll` |

Then build and start it:

```sh
cargo run -p ferristube
```

The first build takes a while. Add `--release` for a build that's as fast as the published one. On Linux, also run `cargo build -p ferristube-sign-in-sys`, or signing in only works through your browser.

For Linux and macOS, [`.github/actions/prepare`](.github/actions/prepare/action.yml) has the exact steps for a clean computer.

## Build a package

`ferristube-packager` writes finished packages to `target/dist`. All of them need [cargo-about](https://github.com/EmbarkStudios/cargo-about), which collects the licences of the crates. Install it with `cargo install cargo-about`.

### Windows

```sh
cargo run -p ferristube-packager
```

This creates the installer and the portable zip. You need [Inno Setup](https://jrsoftware.org/isinfo.php) 6.7 or newer, which you can get with `winget install JRSoftware.InnoSetup`. If it's in an unusual folder, set `INNO_SETUP_DIR`. The FFmpeg folder has to include FFmpeg's `LICENSE` and `README.txt`.

Be careful with the finished installer: it replaces the FerrisTube that is installed on your computer.

### Android

```sh
cargo run -p ferristube-packager -- android
```

You need Rust's `aarch64-linux-android` target and these variables:

| Variable | Value |
| --- | --- |
| `ANDROID_HOME` | Android's SDK, with a platform, the build tools and the NDK |
| `ANDROID_NDK_HOME` | The NDK, if it isn't in the SDK's `ndk` folder |
| `JAVA_HOME` | A JDK, version 17 or later |
| `FFMPEG_DIR` | The output of `crates/ferristube-build-sys/android/ffmpeg.sh`. The script explains how to run it. |
| `FERRISTUBE_KEYSTORE`, `FERRISTUBE_KEYSTORE_PASSWORD` | The key to sign with. If you leave them out, the packager uses a test key. |

Android only installs an update that has the same key as the app it replaces. The app only looks for updates if it has the certificate in `crates/ferristube-phone-sys/src/android.rs`, so test packages and your own builds never do.

### iPhone

```sh
cargo run -p ferristube-packager -- ios
```

This creates an unsigned `.ipa`. You need a Mac with Xcode, Rust's `aarch64-apple-ios` target, and `FFMPEG_DIR` set to the output of `crates/ferristube-build-sys/ios/ffmpeg.sh`.

### On GitHub

The "Packages" workflow builds packages for every system. You can start it by hand and find the files under "Artifacts" for two weeks. Its APK has a test key and says so in its name. Never publish that one, because people couldn't update from it.

## Publish a release

This is for maintainers. Each of them can do all of it without the others.

1. Look at the last run of ["Libraries"](#known-holes-in-libraries), then set the version in `Cargo.toml`.
2. Make a signed tag with the same number, and push it:

```sh
git tag -s v0.2.0 -m "FerrisTube 0.2.0"
git push origin v0.2.0
```

3. GitHub checks the tag, builds all packages and puts them into a draft release. If a job fails, choose "Re-run failed jobs". Do the same if the iPhone job was cancelled after 15 minutes with "The job was not acquired by Runner": GitHub has too few of these Macs, so it can take several tries. Finished packages stay, and there is no draft until all packages are there. Then the run waits for a maintainer's approval.
4. Try the packages. On Android, install the new one over the last release, because Android can't go back. Write the release notes in the draft.
5. Review the release on your own computer, as described below. The review gives the approval, and GitHub then signs the list of packages.
6. Publish the draft once it has a file called `update.json.minisig`.
7. Save the symbols of this version in a folder outside the repository. Without them, nobody can tell from a log where it crashed. The run's summary ends with this command, with the number of the run in it, and says when GitHub deletes them (after 90 days):

```sh
gh run download RUN --repo Deftu/FerrisTube --name symbols-windows --name symbols-android --dir ~/ferristube-symbols/0.2.0
```

Don't publish before `update.json.minisig` is there. Installed apps ignore a version without it, and nothing can be added to a published release, so you'd need a higher version.

From 0.2.0 on, nobody can change the files of a published release, because "immutable releases" is on in the repository's settings. If one is bad, publish a higher version. Apps never go back to a lower one.

### Review a release

The signature makes installed apps take an update, so this is the step that counts. **Never approve a run on GitHub's website.** Whoever can push a tag can also change the workflow in it. Such a run can look like any other, and it gets the key once you approve it. So approve only with this command:

```sh
python -I sign-release.py review 0.2.0 --repository path/to/FerrisTube
```

`sign-release.py` is your own copy of [`.github/sign-release.py`](.github/sign-release.py). Keep it in a folder outside the repository, together with a copy of [`.github/maintainers`](.github/maintainers), and open the terminal there. Never run the one in the repository.

The review checks that:

- a maintainer signed the tag and every commit since the last version you reviewed. It lists all others. Pull requests merged on GitHub's website are among those.
- nothing in `.github` has changed. It lists what has, so you can read it first.
- the app has both public keys for updates
- GitHub built the files from that commit, and nobody changed the draft

It asks you about everything it lists, and stops if something is wrong. If other runs wait for an approval, it names them too. At the end, it asks for the version and approves the one run that it has checked.

It remembers what you've approved in `checked-versions.txt`, next to your copy. If your copy differs from the one in the release, it shows you the difference. You need Python 3.12 or later, git, GPG and [GitHub's command-line tool](https://cli.github.com).

### The keys

| Key | Where it is | What it's for |
| --- | --- | --- |
| `a` for updates | The environment `update-signing`, as `UPDATE_KEY` and `UPDATE_KEY_PASSWORD` | Signs `update.json` of every release, once a maintainer approves |
| `b` for updates | In the owner's password manager | The spare |
| Android | The environment `android-signing`, as `ANDROID_KEYSTORE` (the key file as Base64) and `ANDROID_KEYSTORE_PASSWORD` | Signs the APK |

The public keys for updates are in `crates/ferristube-update/keys`, and the app accepts either.

If the key for Android ever changes, put the SHA-256 of its certificate into `CERTIFICATE` in `crates/ferristube-phone-sys/src/android.rs` before the next release. `apksigner verify --print-certs` shows it. The release workflow compares them, and stops if they differ.

`update.json` lists the packages with their sizes and checksums. The packager writes a small `.json` file for each package it makes, and the release workflow puts them together. To rename a package, change its name in `ferristube-packager`, and then in the README and `docs/install.md`. `altstore.json` is the source for AltStore and SideStore, and comes from the `Info.plist` in the `.ipa`.

### Add a maintainer

Only the owner of the repository can do this.

1. The new maintainer adds their GPG key to their GitHub account.
2. Before the first invitation, turn on "Required reviewers" for `android-signing` under Settings, Environments, and add yourself. Until then, everybody who can push a tag could take Android's key.
3. Invite them under Settings, Collaborators. Everybody you invite there can change all the code, push tags and publish releases. For anyone who shouldn't, pull requests from a fork are enough.
4. Add the new maintainer to the reviewers of `update-signing` and `android-signing`. There's room for six.
5. Add their name on GitHub and the fingerprint of their key to `.github/maintainers`, in a commit that you sign.
6. All maintainers update their own copy of that file.

With reviewers for both environments, a release waits for an approval more than once. Run the review each time.

A maintainer can then release without the owner. They can't change environments, rules or who has access. To remove somebody, take back steps 3 to 6.

### If a key for updates is lost

1. Make a new pair, and keep the secret half where `b` was:

```sh
minisign -G -E -p c.pub -s c.key
```

2. Put `b` into `update-signing`, in place of `a`.
3. In `crates/ferristube-update/keys`, `a.pub` gets the public key of `b`, and `b.pub` gets the new one.
4. Publish a higher version as usual. Installed apps know `b`, so they take it.

If `b` is lost instead, make a new pair and replace only `b.pub`.

### If a key for updates is stolen

Be quick, and keep this order:

1. Secure the GitHub account: change the password, sign out all other devices, and check the collaborators, reviewers, tokens and SSH keys. To reach people, a thief needs the key and the repository.
2. Delete `UPDATE_KEY` from `update-signing`. Don't put `b` there yet.
3. Make a new pair and change both public keys, as above. Raise the version and push a signed tag.
4. When the run waits for its approval, reject it on GitHub. Sign by hand instead, on a computer that you trust:

```sh
python -I sign-release.py sign 0.2.1 --repository path/to/FerrisTube --key b.key
```

5. Publish it and tell people to update. Installed apps trust the stolen key until they do.
6. Put `b` into `update-signing` once you're sure that the account is yours alone.

If the thief has published a version of their own, say so publicly. Everybody who has it needs to install FerrisTube again by hand.

If both keys are gone, no installed app can update any more. Publish a version with two new keys and ask everybody to install it by hand.

## How the code is organized

`apps/desktop` and `apps/mobile` draw the interface with GPUI and contain little else. `ferristube-look`, `ferristube-ui` and `ferristube-backend` hold what both apps share. Every other crate has one job and doesn't know about the interface. Code that depends on a system or a graphics API goes into a crate that ends in `-sys`.

`vendor` has copies of GPUI's crates and of `wgpu-hal` with our changes. Each has a `PATCHES.md` that lists them, so add yours there if you change something.

| Folder | Contents |
| --- | --- |
| `apps/desktop` | The app: window, pages and player controls |
| `apps/mobile` | The app for phones |
| `apps/setup` | A window for an installer of our own on Windows. No package uses it yet. |
| `crates/ferristube-log`, `-log-sys` | The log files, crashes and the report that people can save |
| `crates/ferristube-look` | Colours, icons, fonts, buttons and motion, for every window of ours |
| `crates/ferristube-ui` | What both apps share of the interface beyond that |
| `crates/ferristube-text` | The apps' own texts, in `l10n/en.json`, with notes for translators in `l10n/notes/en.json` |
| `crates/ferristube-text-build` | Checks these texts while `ferristube-text` is built, and packs them |
| `crates/ferristube-backend` | Runs work beside the window and loads the videos that both apps play |
| `crates/ferristube-lottie` | Draws the small animations that YouTube has for likes, and refuses what would take too long |
| `crates/ferristube-player` | Downloading, decoding, audio and timing |
| `crates/ferristube-innertube` | YouTube's internal API: pages, streams, ads and reports |
| `crates/ferristube-challenge` | Solves the JavaScript challenges in stream links |
| `crates/ferristube-account` | Sign-in sessions and request signing |
| `crates/ferristube-downloads` | Saves videos and exports them as files |
| `crates/ferristube-link` | Pairing with your other devices, and handing videos over |
| `crates/ferristube-cast` | Finding TVs and playing videos on them |
| `crates/ferristube-extension` | The interface that every built-in extension uses |
| `crates/ferristube-sign-in-page`, `-sign-in-sys` | The sign-in window. On Linux it's a program of its own, `ferristube-sign-in`. |
| `crates/ferristube-enhancer` | Screenshots, picture filters and the speeds of channels |
| `crates/ferristube-context`, `-return-dislike`, `-sponsorblock`, `-dearrow`, `-tidy`, `-ambient`, `-discord`, `-streamer`, `-overlay` | The built-in extensions |
| `crates/ferristube-wasm` | Runs extensions by other people in a sandbox |
| `crates/ferristube-package` | Unpacks files that people install, without trusting them |
| `crates/ferristube-theme` | Reads [themes](docs/themes.md) and works out every value of a look |
| `crates/ferristube-data-sys` | Knows everything the app saves on a computer, and deletes it. If you save a new file, add its name to `names.rs`. |
| `crates/ferristube-update` | Looks for new versions, checks their signature and downloads them |
| `crates/ferristube-update-sys` | Puts a new version in the place of the running one. On Linux, the old one comes back if it crashes. |
| `crates/ferristube-packager` | Builds the packages for all systems |
| `crates/ferristube-*-sys` | Code that depends on the operating system or graphics API |
| `vendor` | Patched copies of eight GPUI crates and of `wgpu-hal` |
| `licenses` | Licence texts for third-party code |

## Rules for code

- `cargo fmt --all` changes nothing, and `cargo clippy --workspace` has no warnings.
- Network, disk and decoding never run on the thread that draws.
- Code that runs for each frame, each audio buffer or each row of a list doesn't allocate memory. Compute results once, when something changes.
- Every cache has a limit.
- Data from the network, a file or a decoder never crashes the app. Return an error with a sentence that says what was being done. `expect` is for things that can't happen, and its message says why.
- Code for one system goes into a `-sys` crate, and looks the same from outside on every system.
- Every `unsafe` block has a `SAFETY:` comment.
- Texts that people read go into `l10n/en.json`, with a note that says where they are. Write whole sentences, and give each plural form its own line. Messages in the log stay in the code, in English.
- Each file covers one topic. Import names instead of writing whole paths.
- Only comment what the code can't show, such as the reason for a workaround.
- Use a maintained crate for parsing, cryptography and codecs. Its licence has to fit GPL-3.0.
- Words in the app are short and plain.

We don't keep unit tests in the repository, so please don't add any. In the pull request, say how you tried your change and on which system. If it changes how something looks, add screenshots from before and after.

### Writing to the log

People attach these logs to public bug reports, so write each line with that in mind.

- Say what was tried and what happened: `log::warn!("the quality didn't change: {error:#}")`.
- `error`: something a person asked for failed. `warn`: FerrisTube goes on in another way. `info`: a step that matters for finding a fault, a few for each video at most. `debug`: everything else. Having no connection is `info`, see `unless_offline`.
- Never write cookies, keys, codes, addresses with more than the host, names, searches, titles or comments, at any level. That includes the text of errors.
- Write IDs as `ferristube_log::Video(id)` or `Channel(id)`. They only show the ID with "Detailed logging".
- Nothing for each frame or packet, and nothing at all in the audio callback. Logging itself never waits for the disk.

`ferristube-log` also cleans each line before it writes it, but that's only there for what we've missed.

### Reading a crash in a log

A log has crashes and freezes as places in a file, such as `ferristube.exe+0x2345670`. The first line of the log has the version. Its run of the "Release" workflow has an artifact with the symbols, `symbols-windows` or `symbols-android`. GitHub deletes them after 90 days. Maintainers save those of each release ([step 7](#publish-a-release)), so ask one of them for an older version.

On Windows, put `ferristube.pdb` next to the `ferristube.exe` of the same package. LLVM's `llvm-symbolizer` then shows the function and the line:

```sh
llvm-symbolizer --obj=ferristube.exe --relative-address 0x2345670
```

For Android, use the library from the artifact instead. It only has the names of functions. On Linux, the program in the package has them as well.

## Commits and pull requests

- One change for each commit, and one topic for each pull request.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), such as `fix(player): keep the sound going when the speed stays the same`. The types are `feat`, `fix`, `refactor`, `perf`, `docs`, `style`, `build`, `ci`, `chore` and `revert`.
- Write the first line in the imperative and in small letters, without a period, and keep it to about 72 characters. If the reason isn't obvious, explain it below.
- Leave out lines that name an AI tool, such as `Co-Authored-By` or "Generated with".

These checks have to pass on GitHub:

| Check | What it does |
| --- | --- |
| Format | `cargo fmt --all --check` |
| Lint | `cargo clippy --workspace --locked -- --deny warnings` on Windows, Linux and macOS, and the same for the phone app and all it uses on Android |
| Extensions | Builds the example extensions, and checks that the documentation is up to date with the code |

## Known holes in libraries

Once a day and after every push to `main`, the "Libraries" workflow compares every `Cargo.lock` with [RustSec's list](https://rustsec.org/advisories/) of known security holes. Our changed copies in `vendor` count too. To run the same check yourself:

```sh
cargo install --locked cargo-deny@0.22.3
python .github/check-libraries.py
```

If it only says that it couldn't load the list, run it again. If it finds a hole:

1. Read the advisory that it names. `cargo tree --target all --invert NAME` shows what uses the library.
2. Update the library with `cargo update --package NAME`. Then look at what else changed in `Cargo.lock`, because Cargo can also move other packages to older versions of their libraries.
3. If it's one of the copies in `vendor`, bring the fix into the copy. The check only compares version numbers, so raise the version of the copy too, or add an entry as in step 4.
4. If there is no fixed version and the hole doesn't reach FerrisTube, add it to `ignore` in `deny.toml` and say why it doesn't.
5. If it does reach FerrisTube, stop using that part of the library until there's a fix.

A release doesn't wait for this check, because the version that people already have can have the same hole. If a hole reaches them, publish a new version with the fix.

The list only has Rust libraries. For FFmpeg and the other libraries in C, read the news of each project.

## Change the documentation

The pages are in [`docs/src`](docs/src/README.md). GitHub turns them into [the website](https://deftu.github.io/FerrisTube/) after each change on `main`. Some of their parts come from the code:

- [The reference](docs/src/reference.md) comes from the comments in `crates/ferristube-wasm/wit/extension.wit`.
- A block of code below a line like `<!-- from ... -->` comes from that file.

Change the source of those, and then write the pages again:

```sh
cd examples/extensions
cargo run -p ferristube-docs
```

If you change a limit in `crates/ferristube-wasm/src/limits.rs`, look for the old number in `docs/src` too.

To read the pages as a website, install [mdBook](https://rust-lang.github.io/mdBook/) and run `mdbook serve docs`.

## Licence

FerrisTube is licensed under [GPL-3.0-only](LICENSE), and so is what you contribute. The template for extensions and `extension.wit` are the exception: they're under the MIT licence. If you bring code or artwork from somewhere else, say where it's from and add it to [THIRD-PARTY.md](THIRD-PARTY.md).
