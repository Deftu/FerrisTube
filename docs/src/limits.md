# Limits, faults and the log

## The log

`log::write` is for you. People find the lines in the settings, under "Your extensions", the arrow next to your extension, and "Log". You can select and copy them.

- It keeps the last 200 lines, with 500 characters each.
- It starts empty when FerrisTube starts and when the extension is turned on. After a crash, it goes on.
- Once an extension is off, its log is gone, also when FerrisTube turned it off.
- `println!` and `eprintln!` go nowhere.

Never write secrets or what somebody watches into it. People paste logs into bug reports.

## When FerrisTube refuses something

Calls such as `cards::show` return a `refusal`. Always write it to the log, or you'll wonder why nothing shows:

```rust
if let Err(refusal) = cards::show(&card) {
    log::write(&format!("The card wasn't shown: {refusal:?}"));
}
```

| Refusal | What it means |
| --- | --- |
| `invalid` | Something is wrong, and the text says what |
| `too-big` | Something is too long or too many, and the text says the limit |
| `too-often` | Wait a moment. The call is lost. |
| `unknown-site` | The site isn't in the manifest |

## When FerrisTube stops an extension

| What the person reads | Why |
| --- | --- |
| It crashed. | The code panicked, or did something else that WebAssembly doesn't allow |
| It took too long to answer. | One event took more than 1 second, or `start` more than 5 |
| It needed more than 64 MB of memory. | |
| It asked FerrisTube for too much in a short time. | More than 2000 calls a second, after the first 5000 |
| It sent FerrisTube too much at once. | More than 4 MB in one call |
| It doesn't work with this version of FerrisTube. | The code passed the checks when it was installed, and doesn't any more |

After the first two failures, FerrisTube starts the extension again, after 1 second and then after 2. The third within 10 minutes turns it off. The person sees a message with the reason, and it's also in the settings:

![An extension that was turned off, with the reason](images/turned-off.webp)

It stays off until they turn it on again or install another version. What's in the store stays.

## Finding out why it crashed

FerrisTube writes two lines to the log when an extension fails:

```text
Stopped: wasm trap: wasm `unreachable` instruction executed
error while executing at wasm backtrace: ...
```

That doesn't say where. Rust knows, but its message has nowhere to go. The recipe [Find out why it crashed](recipes.md#find-out-why-it-crashed) sends it to the log, and keeps it in the store too, because the log is gone once the extension is off.

What crashes easily:

- `unwrap`, `expect`, and an index that's out of range
- `std::time::Instant::now()` and `SystemTime::now()`. Use `clock::now()`.

What fails but doesn't crash: files, environment variables and threads. The standard library returns an error for them.

## When it can't be installed

FerrisTube says why, in the same window. These come up most:

| Message | What to do |
| --- | --- |
| Its manifest isn't valid JSON: ... | The end of the message has the line |
| Its manifest is wrong: ... | A field is missing, has a typo or the wrong type. The message names it. |
| Its code uses "web", but its manifest doesn't ask for it. | Add the [permission](permissions.md#which-part-needs-what), or stop using that interface |
| It holds a file that doesn't belong there: "README.md". | Take it out of the package |
| It has no licence in licenses/. | Add a text file there |
| It needs something that extensions can't have: wasi:... | See [No WASI](languages.md#no-wasi) |
| Its code is damaged, or isn't a WebAssembly component. | You packed a file that isn't a component, or one that uses a WebAssembly feature that FerrisTube has turned off, such as several memories |
| To see the video, its manifest has to ask for "playing" too. | Add `"playing": true` beside `"picture": true` |
| It needs a newer FerrisTube. | `api` isn't 1, or the manifest asks for `pages` |

## Trying things faster

- Installing the same file again replaces the extension and keeps its options and its store. You don't have to change the version.
- If you used FerrisTube's installer on Windows, a double click on the file opens the install window. On a phone, a tap on it in your files does.
- While you work on it, write each event to the log. [Hearing about the video](events.md) says what to expect.
- Test with a short video, one without chapters, one without captions, and a live stream.

There's no way yet to load an extension from a folder, or to have FerrisTube pick up a new build by itself.

## All limits

FerrisTube's own numbers are in [`limits.rs`](https://github.com/Deftu/FerrisTube/blob/main/crates/ferristube-wasm/src/limits.rs).

| What | Limit |
| --- | --- |
| Memory | 64 MB |
| Time for one event | 1 second |
| Time for `start` | 5 seconds |
| Rest after each call | Four times as long as it took. After an event that took 100 milliseconds, the next one waits 400. |
| Calls to FerrisTube | 2000 a second, or 5000 at once after a pause |
| Data in one call | 4 MB |
| Changes of cards, spots and marks | 10 a second together, or 20 at once after a pause |
| Cards, spots, marks | 3, 50 and 200. See [Showing things](showing.md). |
| Areas of the video | 16. Together they can be as large as the picture. See [Permissions](permissions.md#can-see-parts-of-the-video). |
| A cut-out | 256 pixels on a side |
| Cut-outs of one area | One every 0.2 seconds of the video, or fewer if you ask for a longer pause |
| Calls of `picture::watch` | 5 a second, or 10 at once after a pause |
| Calls of `control` | 2 a second together, or 5 at once after a pause |
| Time for an answer of `before-play` | 0.1 seconds. After that, it plays. |
| Requests | See [The web](web.md#limits) |
| Store | 1 MB and 1000 keys |
| Log | 200 lines with 500 characters |
| Package | See [The package](package.md) |

The times are for a computer. A phone gives you more:

| Time for | Computer | Android | iPhone |
| --- | --- | --- | --- |
| `start` | 5 seconds | 10 seconds | 20 seconds |
| One event | 1 second | 2 seconds | 4 seconds |
| An answer of `before-play` | 0.1 seconds | 0.2 seconds | 0.3 seconds |

An iPhone needs that. In our test, the interpreter took about 12 times as long as machine code.

If you have a lot to do, spread it over several events. The recipe [Do long work in small steps](recipes.md#do-long-work-in-small-steps) shows how.
