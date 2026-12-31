# Other languages

FerrisTube runs any WebAssembly component that matches [the interface](reference.md) and imports nothing else. We built the same small extension in several languages and ran it in FerrisTube:

| Language | Result | Size of the file |
| --- | --- | --- |
| Rust | Works. All examples use it. | 33 KB |
| C, with Zig as the compiler | Works | 8 KB |
| JavaScript, with componentize-qjs 0.7.0 | Doesn't work. See [below](#javascript). | |
| JavaScript, with componentize-js 0.25.1 | Doesn't work. The code has 11 MB, and FerrisTube takes 4. | |
| Go, with TinyGo 0.45 and wit-bindgen-go 0.7.0 | Doesn't work. The Go code that it makes from the interface doesn't compile. | |

We haven't tried any others. If you get one to work, please open an issue and tell us.

Whichever language you use, you need the `package` folder and `ferristube-pack` from [Your first extension](first-extension.md), and the file `extension.wit`. Pack your code with:

```sh
ferristube-pack --code hello.wasm
```

It accepts a component, or a plain module that contains the interface's description, like the ones `wit-bindgen` produces.

## No WASI

WASI lets a WebAssembly program read files, the time or random numbers. Extensions don't have access to it. Many compilers use it without telling you, and FerrisTube then refuses the file with "It needs something that extensions can't have: wasi:...". Look for a compiler option that leaves it out, as in the C example below.

## C

You need [Zig](https://ziglang.org/download/), which includes a C compiler for WebAssembly, and `wit-bindgen`:

```sh
cargo install --locked wit-bindgen-cli@0.64.1
wit-bindgen c wit --world extension
```

The second command reads the folder `wit` and writes `extension.c`, `extension.h` and `extension_component_type.o`. This is `hello.c`:

```c
#include "extension.h"

void exports_ferristube_extension_events_start(void) {
    extension_string_t line;
    extension_string_set(&line, "Hello from C");
    ferristube_extension_log_write(&line);
}

void exports_ferristube_extension_events_handle(exports_ferristube_extension_events_event_t *event) {
    if (event->tag == FERRISTUBE_EXTENSION_TYPES_EVENT_PLAYING_CHANGED) {
        extension_string_t id;
        extension_string_set(&id, "hello");
        ferristube_extension_playing_now_playing_t now;
        if (ferristube_extension_playing_now(&now)) {
            ferristube_extension_types_part_t part = {.tag = FERRISTUBE_EXTENSION_TYPES_PART_TEXT};
            part.val.text.text = now.video.title;
            ferristube_extension_types_look_t look = {.tag = FERRISTUBE_EXTENSION_TYPES_LOOK_BESIDE};
            look.val.beside.ptr = &part;
            look.val.beside.len = 1;
            ferristube_extension_cards_card_t card = {.id = id, .looks = {.ptr = &look, .len = 1}};
            extension_string_set(&card.title, "Hello from C");
            ferristube_extension_cards_refusal_t refusal;
            if (!ferristube_extension_cards_show(&card, &refusal)) {
                ferristube_extension_cards_refusal_free(&refusal);
            }
            ferristube_extension_types_now_playing_free(&now);
        } else {
            ferristube_extension_cards_hide(&id);
        }
    }
    exports_ferristube_extension_events_event_free(event);
}
```

Build and pack it:

```sh
zig cc -target wasm32-wasi -mexec-model=reactor -Os -s -o hello.wasm hello.c extension.c extension_component_type.o
ferristube-pack --code hello.wasm
```

The target is called WASI, but none of it ends up in your code as long as you avoid files, `printf` and similar functions. We used Zig 0.17.1.

## JavaScript

JavaScript doesn't work yet. We tried two tools, and each has its own problem:

- componentize-js includes a large JavaScript engine, which puts the component over FerrisTube's size limit.
- componentize-qjs has a small engine, but its component uses several memories. FerrisTube doesn't enable that WebAssembly feature and says "Its code is damaged, or isn't a WebAssembly component."
