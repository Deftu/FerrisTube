# The package

A `.ferristube` file is a zip file with these files in it:

| File | What | Limit |
| --- | --- | --- |
| `manifest.json` | See below | 64 KB |
| `code.wasm` | The code, as a WebAssembly component | 4 MB |
| `icon.png` | A square PNG, 64 to 512 pixels on a side | 256 KB |
| `licenses/` | At least one text file | 256 KB each |

The whole file can have up to 16 MB and 40 entries. FerrisTube refuses a package that contains anything else, even a stray `README.md` or `.DS_Store`. File names in `licenses` can use letters, digits, dots, hyphens and underscores.

`ferristube-pack` creates the file for you. It compiles the Rust code in the current folder, adds everything from the `package` folder and writes `<id>.ferristube`. If you built the code some other way, `--code FILE` packs an existing `.wasm` file instead. The packer doesn't check the rules on this page. FerrisTube checks them when you install the file and tells you what's wrong.

## The manifest

This example uses every field:

```json
{
  "api": 1,
  "app": "0.1.0",
  "id": "lake-notes",
  "name": "Lake notes",
  "author": "Example author",
  "version": "1.2.0",
  "description": "Shows notes about the lake beside the video.",
  "license": "MIT",
  "website": "https://example.org/lake-notes",
  "permissions": {
    "playing": true,
    "sites": ["api.example.org"],
    "slots": ["beside", "bar"]
  },
  "settings": [
    { "id": "short", "name": "Only short notes", "kind": { "switch": { "default": false } } }
  ]
}
```

| Field | Type | Rules |
| --- | --- | --- |
| `api` | Number | The version of the interface. Always `1`. |
| `app` | Version | The oldest FerrisTube it works with, such as `"0.1.0"`. Older versions refuse to install it. |
| `id` | Text | 3 to 40 small letters, digits and hyphens, starting with a letter. Never change it, or FerrisTube treats your update as a different extension. |
| `name` | Text | Up to 200 characters. Cards show it in small letters, so keep it short. |
| `author` | Text | Up to 200 characters |
| `version` | Version | Three numbers, such as `"1.2.0"`. `"1.2"` doesn't work. |
| `description` | Text | Up to 2000 characters. People read it before they install. |
| `license` | Text | Up to 200 characters. The [SPDX name](https://spdx.org/licenses/) of your code's licence. |
| `website` | Text | Optional. Starts with `https://`. |
| `permissions` | Object | Optional. See below. |
| `settings` | List | Optional, up to 50. See [Options and saved data](data.md#options). |

FerrisTube treats any other field as an error, so it catches typos.

### Permissions

| Field | Type | Default | What it's for |
| --- | --- | --- | --- |
| `playing` | `true` or `false` | `false` | Knowing what plays |
| `picture` | `true` or `false` | `false` | Seeing parts of the video. Needs `playing` too. |
| `slots` | List of `"beside"`, `"video"` and `"bar"` | `["beside"]` | Where it can show things |
| `sites` | List of up to 10 names | `[]` | The sites it can contact |
| `control` | `true` or `false` | `false` | [Controlling what plays](events.md#controlling-what-plays) |
| `request` | Object, up to 8 values | `{}` | [Adding to the request for a video](#adding-to-the-request-for-a-video). Needs `"app": "0.2.0"`. |
| `pages` | `true` or `false` | `false` | Nothing yet. FerrisTube refuses an extension with `true`. |

If `slots` has both `beside` and `video`, cards go to whichever comes first until the user moves them. Setting `slots` replaces the default, so include `beside` if you still want it.

[Permissions](permissions.md) shows how each one is worded for the user.

### Adding to the request for a video

Before a video plays, FerrisTube asks YouTube for it. With `request`, your extension adds values to that request:

```json
"app": "0.2.0",
"permissions": {
  "request": { "playbackContext.contentPlaybackContext.someName": true }
}
```

The name says where the value goes, with a dot for each step. The rules:

- It goes below `playbackContext`, up to 4 names deep. Names are up to 64 letters, digits and `_`. FerrisTube refuses to install an extension that adds anything else, such as `params`.
- The value is `true`, `false`, a number, or text. Text has up to 100 letters, digits and the signs `-_.~=%+/`, but no `//`.
- What FerrisTube already sends stays as it is, so you can't replace `signatureTimestamp`, for example.
- If two extensions add the same name, the first one in the list counts. The list is sorted by name.

None of your code runs for this, so it takes no time. It goes with videos, Shorts, live streams and the previews that play in lists. Downloads are asked for without it, and so are the ads themselves.

FerrisTube doesn't know what your values do, and YouTube can stop accepting them at any time:

| What happens | What FerrisTube does |
| --- | --- |
| YouTube refuses the video, or its stream doesn't start | Asks once more without your values, and leaves them out for this video |
| YouTube doesn't understand the request | The same, and leaves them out for all videos until somebody installs an update or restarts FerrisTube |
| YouTube wants to know whether the user is a bot | Doesn't ask again, and leaves them out until the app closes |

If the user signs in, signs out or switches accounts, FerrisTube forgets the refused videos and the bot check, and uses your values again. If YouTube didn't understand them, they stay out.

To change a value, publish an update. FerrisTube marks the permission as new when a value is different.

## Licences

Put the text of your own licence into `licenses`, along with the licences of everything that's compiled into your code. In Rust that's at least the standard library and `wit-bindgen`, and the template already has a file for those two. If you add crates, [cargo-about](https://github.com/EmbarkStudios/cargo-about) can collect their licences.

Users can read all of them in the settings, under "Licenses".
