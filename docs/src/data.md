# Options and saved data

## Options

List your options under `settings` in the manifest. FerrisTube draws them on your extension's settings page and saves what the user chooses.

![Options of an extension](images/options.webp)

```json
"settings": [
  { "id": "looks", "name": "Looks", "kind": "heading" },
  {
    "id": "lengths",
    "name": "Show lengths",
    "description": "How long each chapter is, instead of where it starts.",
    "kind": { "switch": { "default": false } }
  },
  {
    "id": "color",
    "name": "Color of the marks",
    "kind": {
      "choice": {
        "choices": [{ "id": "blue", "name": "Blue" }, { "id": "green", "name": "Green" }],
        "default": "blue"
      }
    }
  },
  {
    "id": "minutes",
    "name": "Remind me after",
    "kind": { "number": { "min": 5, "max": 180, "step": 5, "unit": "minutes", "default": 45 } }
  },
  { "id": "nickname", "name": "Nickname", "kind": { "text": { "hint": "Shown in the card" } } },
  { "id": "words", "name": "Words to find", "kind": { "list": { "hint": "A word or a few" } } },
  {
    "id": "key",
    "name": "Key",
    "kind": { "secret": { "label": "Get a key", "address": "https://example.org/keys" } }
  }
]
```

| Kind | Fields | What `settings::get` returns |
| --- | --- | --- |
| `heading` | None. Write `"kind": "heading"`. | Nothing |
| `switch` | `default` | `switch`, with `true` or `false` |
| `choice` | `choices` (1 to 50, each with `id` and `name`), and `default`, the `id` of one | `text`, with the `id` of the choice |
| `number` | `min`, `max`, `step`, `default`, and `unit` if you want one | `number` |
| `text` | `hint` if you want one | `text`, up to 100 characters. Empty at first. |
| `list` | `hint` if you want one | `words`, up to 200 entries with 100 characters each. Empty at first. |
| `secret` | `label` and `address` of a link to where people get one | `text`, or nothing until there is one |

- You can have up to 50 options. An `id` can have up to 40 small letters, digits and hyphens and has to start with a letter. The same goes for the IDs of choices.
- A name can have 200 characters and a description 2000.
- Numbers always stay between `min` and `max`.
- If an update removes a choice or changes an option's kind, users who had set it get your default again.

To read an option:

```rust
let minutes = match settings::get("minutes") {
    Some(Setting::Number(minutes)) => minutes,
    _ => 45.0,
};
```

When the user changes something, you get `settings-changed`. The event doesn't say which option it was, so read the ones you use again.

## Secrets

Use the kind `secret` for keys and passwords. FerrisTube stores them where it keeps the sign-in, for example in Windows Credential Manager. They never go into the settings file or a backup. Phones have no way to enter them yet, so there the option stays empty.

Your code gets the secret as plain text and can send it to the sites in your manifest. Keep it out of the log and the store.

## The store

The store saves text under a key:

```rust
if let Err(refusal) = store::set("last-video", &now.video.id) {
    log::write(&format!("It wasn't saved: {refusal:?}"));
}
let last = store::get("last-video");
```

- It holds up to 1000 keys and 1 MB, with keys and values both counted. A key can have 200 bytes.
- FerrisTube writes changes to disk within about 5 seconds, and when the extension stops. If the device loses power, the last few seconds can be lost.
- The store survives updates and turning the extension off. Removing the extension deletes it.
- It's an ordinary file on the device, so don't put secrets in it.
- FerrisTube doesn't back it up or copy it to other devices.

To save more than a number or a word, turn it into text with `serde_json`. [Ask a website](recipes.md#ask-a-website) has an example of that crate.
