# Your first extension

In this guide you build an extension that shows the title of the current video in a card, and then you change it. Plan about 15 minutes, most of it waiting for Rust to compile.

The commands work in PowerShell on Windows and in a terminal on macOS and Linux.

## 1. Get the tools

You need:

- FerrisTube on your computer. [Install it](https://github.com/Deftu/FerrisTube#installing) from its [newest release](https://github.com/Deftu/FerrisTube/releases/latest).
- [Git](https://git-scm.com)
- Rust, from [rustup.rs](https://rustup.rs). On Windows, its installer also asks for Visual Studio's C++ build tools. Accept that.

Then add Rust's WebAssembly target:

```sh
rustup target add wasm32-unknown-unknown
```

## 2. Get the template and the packer

```sh
git clone --depth 1 https://github.com/Deftu/FerrisTube
cargo install --locked --path FerrisTube/examples/extensions/pack
```

The second command builds `ferristube-pack`, which compiles an extension and packs it into one file. It ends with a line like this:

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

The first build takes up to a minute, because Cargo has to download and compile the dependencies. The last line says:

```text
my-extension.ferristube is ready: 22 KB, with 36 KB of code
```

## 4. Install it

1. Open FerrisTube, click the gear at the top and choose "Your extensions" on the left.
2. Drag `my-extension.ferristube` from your folder onto the page, or click "Install from file" and pick it.
3. FerrisTube shows what the extension is allowed to do. Click "Install".

![The window that asks before an extension is installed](images/install.webp)

Now open any public video. The right column has a new card:

![A card that says "You're watching Stegeborgsleden"](images/first-card.webp)

## 5. Change it

This is all of `src/lib.rs`:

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

FerrisTube calls `start` once and then calls `handle` for every event. This extension only reacts to `PlayingChanged`. It asks what's playing and shows a card with the title.

Now make it show the number of chapters too. Replace the `looks` line with this:

```rust
        looks: vec![Look::Beside(vec![
            Part::Text(Text { text, style: TextStyle::Normal }),
            Part::Text(Text {
                text: format!("{} chapters", playing::chapters().len()),
                style: TextStyle::Quiet,
            }),
        ])],
```

Run `ferristube-pack` again and install the file the same way as before. FerrisTube now asks "Install My extension again?". Once you agree, the card has a second line.

You can reinstall as often as you like without changing the version.

## 6. Look at the log

Open "Your extensions", click the arrow next to your extension and then "Log". The template wrote a line there when it started:

```text
Hello from my extension
```

`log::write` adds a line from anywhere in your code. `println!` doesn't work, because extensions have no terminal. [Limits, faults and the log](limits.md) describes what else shows up there and how to track down a crash.

## 7. Make it your own

Before you give the extension to anyone, change these fields in `package/manifest.json`:

- `id`: FerrisTube tells extensions apart by this, so pick one and never change it again.
- `name`, `author` and `description`: people see these before they install it.
- `license`: only if you don't want MIT. In that case, add your licence's text to `package/licenses` as well, and leave the two files that are already there. [Publishing](publishing.md#licences) explains why.

Replace `package/icon.png` with a square picture of your own. [The package](package.md) lists the rules for it.

## Files in the template

| File | What it is |
| --- | --- |
| `src/lib.rs` | The code |
| `Cargo.toml` | What Rust needs to build it |
| `wit/extension.wit` | The interface between FerrisTube and extensions |
| `package/manifest.json` | The name, the version, the permissions and the options |
| `package/icon.png` | The icon |
| `package/licenses/` | The licences of your code and its dependencies |

## More examples

[`examples/extensions`](https://github.com/Deftu/FerrisTube/tree/main/examples/extensions) has complete extensions to learn from. To try one, run `ferristube-pack` in its folder.

- `bookmarks` saves moments of a video. It uses rows, marks and saved data.
- `caption-finder` searches the captions for words from a list in its settings.
- `break-reminder` counts how long you've been watching and shows a card on the video.
- `playback-rules` can skip short videos in a playlist, start videos muted and pause after each chapter.
- `slide-finder` watches the picture of a talk and finds its slides.

The [recipes](recipes.md) are shorter and each solve one problem.
