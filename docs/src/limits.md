# Limits, faults and the log

## The log

`log::write` adds a line to your extension's log. To read it, open "Your extensions" in the settings, click the arrow next to your extension and then "Log". You can select and copy the lines.

- The log keeps the last 200 lines, with up to 500 characters each.
- It starts empty when FerrisTube starts and when the extension is turned on. A crash doesn't clear it.
- Turning the extension off deletes the log, even when FerrisTube turned it off.
- `println!` and `eprintln!` have no effect.

People paste logs into bug reports, so never log secrets or what the user is watching.

## When FerrisTube refuses a call

Functions such as `cards::show` can return a `refusal`. Log it every time, or you won't find out why nothing shows up:

```rust
if let Err(refusal) = cards::show(&card) {
    log::write(&format!("The card wasn't shown: {refusal:?}"));
}
```

| Refusal | What it means |
| --- | --- |
| `invalid` | Something is wrong. The text says what. |
| `too-big` | Something is too long, or there's too much of it. The text gives the limit. |
| `too-often` | You called it too often. This call is lost, so wait a moment before the next one. |
| `unknown-site` | The site isn't in the manifest |

## When FerrisTube stops an extension

| What the user sees | Why |
| --- | --- |
| It crashed. | The code panicked, or did something else that WebAssembly doesn't allow |
| It took too long to answer. | One event took more than 1 second, or `start` more than 5 |
| It needed more than 64 MB of memory. | |
| It asked FerrisTube for too much in a short time. | More than 2000 calls a second, after the first 5000 |
| It sent FerrisTube too much at once. | More than 4 MB in one call |
| It doesn't work with this version of FerrisTube. | The code passed the checks when it was installed but fails them now |

After the first failure, FerrisTube restarts the extension after 1 second, and after the second it waits 2 seconds. A third failure within 10 minutes turns the extension off. The user sees a message with the reason, which also appears in the settings:

![An extension that was turned off, with the reason](images/turned-off.webp)

The extension stays off until the user turns it on again or installs another version. The store isn't affected.

## Finding out why it crashed

FerrisTube writes two lines to the log when an extension fails:

```text
Stopped: wasm trap: wasm `unreachable` instruction executed
error while executing at wasm backtrace: ...
```

They don't tell you where it happened. Rust's panic message does, but by default it isn't shown anywhere. The recipe [Find out why it crashed](recipes.md#find-out-why-it-crashed) writes it to the log. It also saves it in the store, because the log is gone once the extension is off.

Common causes of a crash:

- `unwrap`, `expect` or an index that's out of range
- `std::time::Instant::now()` and `SystemTime::now()`. Use `clock::now()` instead.

Files, environment variables and threads don't work either, but they don't crash. The standard library returns an error for them.

## When it can't be installed

FerrisTube shows the reason in the install window. These are the most common ones:

| Message | What to do |
| --- | --- |
| Its manifest isn't valid JSON: ... | The end of the message names the line |
| Its manifest is wrong: ... | A field is missing, has a typo or the wrong type. The message names it. |
| Its code uses "web", but its manifest doesn't ask for it. | Add the [permission](permissions.md#which-part-needs-what), or stop using that interface |
| It holds a file that doesn't belong there: "README.md". | Take it out of the package |
| It has no licence in licenses/. | Add a text file there |
| It needs something that extensions can't have: wasi:... | See [No WASI](languages.md#no-wasi) |
| Its code is damaged, or isn't a WebAssembly component. | You packed a file that isn't a component, or one that uses a WebAssembly feature that FerrisTube has turned off, such as several memories |
| To see the video, its manifest has to ask for "playing" too. | Add `"playing": true` beside `"picture": true` |
| It needs a newer FerrisTube. | `api` isn't 1, or the manifest asks for `pages` |

## Testing faster

- You can reinstall the same file without changing the version. The extension keeps its options and its store.
- On Windows, double-clicking the file opens the install window if you used FerrisTube's installer. On a phone, tap the file in your files app.
- While you're developing, log every event. [Hearing about the video](events.md) describes what to expect.
- Test with a short video, one without chapters, one without captions and a live stream.

FerrisTube can't load an extension from a folder yet, and it doesn't pick up new builds by itself.

## All limits

The exact values are in [`limits.rs`](https://github.com/Deftu/FerrisTube/blob/main/crates/ferristube-wasm/src/limits.rs).

| What | Limit |
| --- | --- |
| Memory | 64 MB |
| Time for one event | 1 second |
| Time for `start` | 5 seconds |
| Rest after each call | Four times as long as it took. After an event that took 100 milliseconds, the next one waits 400. |
| Calls to FerrisTube | 2000 a second, or 5000 at once after a pause |
| Data in one call | 4 MB |
| Changes of cards, spots and marks | 10 a second in total, or 20 at once after a pause |
| Cards, spots, marks | 3, 50 and 200. See [Showing things](showing.md). |
| Areas of the video | 16. Their total size can be as large as the picture. See [Permissions](permissions.md#can-see-parts-of-the-video). |
| A cut-out | 256 pixels on a side |
| Cut-outs of one area | One every 0.2 seconds of the video, or fewer if you ask for a longer pause |
| Calls of `picture::watch` | 5 a second, or 10 at once after a pause |
| Calls of `control` | 2 a second in total, or 5 at once after a pause |
| Time for an answer of `before-play` | 0.1 seconds. After that, it plays. |
| Requests | See [The web](web.md#limits) |
| Store | 1 MB and 1000 keys |
| Log | 200 lines with 500 characters |
| Package | See [The package](package.md) |

These times are for computers. Phones allow more:

| Time for | Computer | Android | iPhone |
| --- | --- | --- | --- |
| `start` | 5 seconds | 10 seconds | 20 seconds |
| One event | 1 second | 2 seconds | 4 seconds |
| An answer of `before-play` | 0.1 seconds | 0.2 seconds | 0.3 seconds |

iPhones need the longest times. In our test, the interpreter took about 12 times as long as machine code.

If you have a lot to do, spread the work over several events. [Do long work in small steps](recipes.md#do-long-work-in-small-steps) shows how.
