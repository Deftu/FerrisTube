# Options and saved data

## Options

List your options under `settings` in the manifest. FerrisTube draws them on the settings page of your extension and saves what people choose.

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

- You can have 50 options. The `id` of each has up to 40 small letters, digits and hyphens, starting with a letter. So do the IDs of choices.
- A name can have 200 characters, and a description 2000.
- A number is always between `min` and `max`.
- If an update drops a choice or changes a kind, people get your default again.

Reading an option:

```rust
let minutes = match settings::get("minutes") {
    Some(Setting::Number(minutes)) => minutes,
    _ => 45.0,
};
```

After a change, `settings-changed` comes. It doesn't say which option it was, so read the ones you use again.

## Secrets

Use the kind `secret` for keys and passwords. FerrisTube keeps them where it keeps the sign-in, such as Windows Credential Manager, and not in the settings file. They're not in backups either. People can't enter them on a phone yet, so there the option stays empty.

Your code gets the secret in plain text, and can send it to the sites in your manifest. Don't write it to the log or the store.

## The store

The store keeps text under a key:

```rust
if let Err(refusal) = store::set("last-video", &now.video.id) {
    log::write(&format!("It wasn't saved: {refusal:?}"));
}
let last = store::get("last-video");
```

- It holds 1000 keys and 1 MB, counting keys and values. A key can have 200 bytes.
- FerrisTube writes changes to disk within about 5 seconds, and when the extension stops. If the computer or the phone loses power, the last seconds can be gone.
- An update keeps the store, and so does turning the extension off. Removing the extension deletes it.
- It's a plain file on the device, so don't put secrets in it.
- It isn't in backups, and it isn't shared with other devices.

For anything larger than a number or a word, `serde_json` is an easy way to turn it into text. [One of the recipes](recipes.md#ask-a-website) uses it.
