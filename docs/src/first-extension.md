# Your first extension

You'll build an extension that shows the title of the video in a card, and then change it. It takes about 15 minutes, and most of that is waiting for Rust.

The commands work in PowerShell on Windows and in a terminal on macOS and Linux.

## 1. Get the tools

You need:

- FerrisTube. There's no release yet, so [build it yourself](https://github.com/Deftu/FerrisTube#building), or sign in to GitHub and take the package for your system from the newest run of ["Packages"](https://github.com/Deftu/FerrisTube/actions/workflows/packages.yml?query=branch%3Amain+is%3Asuccess). It's at the bottom of the page, under "Artifacts".
- [Git](https://git-scm.com)
- Rust, from [rustup.rs](https://rustup.rs). On Windows, it also asks you to install Visual Studio's C++ build tools. Accept that.

Then add the part of Rust that builds WebAssembly:

```sh
rustup target add wasm32-unknown-unknown
```

## 2. Get the template and the packer

```sh
git clone --depth 1 https://github.com/Deftu/FerrisTube
cargo install --locked --path FerrisTube/examples/extensions/pack
```

The second command builds `ferristube-pack`, a small program that builds extensions and packs them into one file. It ends with a line like this:

```text
   Installed package `ferristube-pack v0.1.0 (...)` (executable `ferristube-pack`)
```

Copy the template to a folder of your own:

```sh
cp -r FerrisTube/examples/extensions/template my-extension
cd my-extension
```

## 3. Build it

```sh
ferristube-pack
```

The first time takes up to a minute, because Cargo downloads and builds what the extension needs. The last line says:

```text
my-extension.ferristube is ready: 22 KB, with 36 KB of code
```

## 4. Install it

1. Open FerrisTube, click the gear at the top, and choose "Your extensions" on the left.
2. Drag `my-extension.ferristube` from your folder onto the page, or click "Install from file" and pick it.
3. FerrisTube shows what the extension may do. Click "Install".

![The window that asks before an extension is installed](images/install.webp)

Now open any public video. There's a new card in the right column:

![A card that says "You're watching A balloon over the lake"](images/first-card.webp)

## 5. Change it

Open `src/lib.rs`. This is all of it:

<!-- from examples/extensions/template/src/lib.rs -->
```rust
use exports::ferristube::extension::events::Guest;
use ferristube::extension::types::{Card, Event, Look, Part, Text, TextStyle};
use ferristube::extension::{cards, log, playing};

wit_bindgen::generate!({ path: "wit", world: "extension" });

struct MyExtension;

export!(MyExtension);

impl Guest for MyExtension {
    // Runs once, before anything else.
    fn start() {
        log::write("Hello from my extension");
    }

    // Runs for every event.
    fn handle(event: Event) {
        if let Event::PlayingChanged = event {
            draw();
        }
    }
}

fn draw() {
    let Some(now) = playing::now() else { return cards::hide("hello") };
    let text = format!("You're watching {}", now.video.title);
    let card = Card {
        id: "hello".to_owned(),
        title: "My extension".to_owned(),
        looks: vec![Look::Beside(vec![Part::Text(Text { text, style: TextStyle::Normal })])],
    };
    if let Err(refusal) = cards::show(&card) {
        log::write(&format!("The card wasn't shown: {refusal:?}"));
    }
}
```

FerrisTube calls `start` once, and then `handle` for everything that happens. This one waits for `PlayingChanged`, asks what plays now, and shows a card.

Let it also say how many chapters the video has. Replace the `looks` line with these:

```rust
        looks: vec![Look::Beside(vec![
            Part::Text(Text { text, style: TextStyle::Normal }),
            Part::Text(Text {
                text: format!("{} chapters", playing::chapters().len()),
                style: TextStyle::Quiet,
            }),
        ])],
```

Run `ferristube-pack` again and install the file again, the same way as before. The window now says "Install My extension again?". After you agree, the card has a second line.

You don't have to change the version for that. FerrisTube takes the new file whenever you install it.

## 6. Look at the log

Open "Your extensions", click the arrow next to your extension, and then "Log". The template wrote a line there when it started:

```text
Hello from my extension
```

`log::write` puts a line there from anywhere in your code. `println!` doesn't, because extensions have no terminal. [Limits, faults and the log](limits.md) says what else ends up there, and what to do when an extension crashes.

## 7. Make it yours

Before you give it to anyone, change these in `package/manifest.json`:

- `id`, which never changes after that. FerrisTube uses it to tell your extension from others.
- `name`, `author` and `description`, which people see before they install it.
- `license`, if you don't want MIT. Put the text of yours into `package/licenses` too, and leave the two files there. [Publishing](publishing.md#licences) says why.

Put your own square picture in `package/icon.png`. [The package](package.md) has all the rules.

## What's in the folder

| File | What it is |
| --- | --- |
| `src/lib.rs` | The code |
| `Cargo.toml` | What Rust needs to build it |
| `wit/extension.wit` | The interface: everything FerrisTube and an extension can say to each other |
| `package/manifest.json` | The name, the version, the permissions and the options |
| `package/icon.png` | The icon |
| `package/licenses/` | The licences of your code and of what's in it |

## Where to go from here

The folder [`examples/extensions`](https://github.com/Deftu/FerrisTube/tree/main/examples/extensions) has three complete extensions. To try one, run `ferristube-pack` in its folder.

- `bookmarks` saves moments of a video, with rows, marks and saved data.
- `caption-finder` finds your words in the captions, with a list in the settings.
- `break-reminder` counts how long you've watched, with a card on the video.

The [recipes](recipes.md) are shorter, and each does one thing.
