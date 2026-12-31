# Contributing

Thanks for wanting to help. This page is for people who want to report a bug in FerrisTube or change it.

If you want to add something of your own to the video page, write an extension instead. You don't need to build FerrisTube for that. [Your first extension](https://deftu.github.io/FerrisTube/first-extension.html) takes about 15 minutes.

## Report a bug

[Open an issue](https://github.com/Deftu/FerrisTube/issues) and say:

- What you did, step by step, what happened, and what you expected.
- Which FerrisTube you have (Settings, About), and which system.
- For anything about the picture: your graphics card, and whether the display is in HDR mode. "Stats for nerds" in the menu of the player shows the codec.
- Whether it also happens on youtube.com, and with your extensions turned off.
- A link to a public video where it happens, if it depends on the video.

One bug for each issue. A screenshot helps, but check that it doesn't show your name or your account.

FerrisTube can also write down what goes wrong. On Windows, quit it first, also from the icons beside the clock. Then start it from PowerShell, and close it when the bug has happened:

```powershell
$env:RUST_LOG = "info"
Start-Process -Wait -RedirectStandardError log.txt "$env:LOCALAPPDATA\Programs\FerrisTube\ferristube.exe"
```

Read `log.txt` before you share it. It can have the names or addresses of videos in it. Never share cookies.

If you've found a way to get at somebody's account or computer, don't write it into a public issue. [Report it privately](https://github.com/Deftu/FerrisTube/security/advisories/new) instead. Only the people who maintain FerrisTube can read that.

## Before you write code

For a small fix, just open a pull request. For anything that people will see, or that touches many files, open an issue first, so you don't build something that doesn't fit.

## Build it

The README has [what you need and the commands](README.md#building). It builds on Windows, Linux and macOS, but Windows is the only system where it's used every day. [`.github/actions/prepare`](.github/actions/prepare/action.yml) has the exact steps for a clean computer with each system.

The first build takes a while. After that, this is the quickest way to see a change:

```sh
cargo run -p ferristube
```

## How the code hangs together

The README lists [every folder](README.md#folder-layout). From the outside in:

- `apps/desktop` and `apps/mobile` draw the interface with GPUI. Pages and controls are here, and as little else as possible.
- `crates/ferristube-ui` and `crates/ferristube-backend` are what both apps share.
- The other crates each do one job and know nothing about the interface. `ferristube-innertube` reads YouTube's pages, and `ferristube-player` plays videos.
- Crates that end in `-sys` hold everything that depends on a system or a graphics API.
- `vendor` has copies of GPUI's crates with changes of ours. Each has a `PATCHES.md` that lists them. If you change something there, add it to that list.

## Rules for code

- `cargo fmt --all` changes nothing, and `cargo clippy --workspace` has no warnings.
- Nothing slow runs on the thread that draws: no network, no disk, no decoding.
- Code that runs for each frame, each audio buffer or each row of a list doesn't allocate memory. Work things out once, when something changes.
- Every cache has a limit.
- Data from the network, a file or a decoder never crashes the app. Return an error with a sentence that says what was being done. `expect` is for things that can't happen, and its message says why.
- Code for one system goes into a `-sys` crate, and looks the same from outside on every system.
- Every `unsafe` block has a `SAFETY:` comment.
- One file is about one thing. Import names instead of writing whole paths.
- Comment only what the code can't say itself, such as why something odd is needed.
- Use a maintained crate for parsing, cryptography and codecs. Its licence has to fit GPL-3.0.
- Words in the app are short and plain.

There are no unit tests in the repository, and pull requests can't add any. Say in the pull request how you tried your change, and on which system. For anything that people see, add a picture from before and after.

## Commits and pull requests

- One change for each commit, and one topic for each pull request.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), such as `fix(player): keep the sound going when the speed stays the same`. The types are `feat`, `fix`, `refactor`, `perf`, `docs`, `style`, `build`, `ci`, `chore` and `revert`.
- The first line is an order in small letters, without a period, and has about 72 characters at most. If the reason isn't clear from it, explain it below.
- Leave out lines that name an AI tool, such as `Co-Authored-By` or "Generated with".

GitHub then checks these, and all have to pass:

| Check | What it does |
| --- | --- |
| Format | `cargo fmt --all --check` |
| Lint | `cargo clippy --workspace --locked -- --deny warnings` on Windows, Linux and macOS, and the same for the phone app and all it uses on Android |
| Extensions | Builds the example extensions, and checks that the documentation is up to date with the code |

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
