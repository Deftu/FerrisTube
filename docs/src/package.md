# The package

A `.ferristube` file is a zip file with exactly these files in it:

| File | What | Limit |
| --- | --- | --- |
| `manifest.json` | See below | 64 KB |
| `code.wasm` | The code, as a WebAssembly component | 4 MB |
| `icon.png` | A square PNG, 64 to 512 pixels on a side | 256 KB |
| `licenses/` | At least one text file | 256 KB each |

The file can have 16 MB and 40 entries. FerrisTube refuses it if there's anything else inside, so a stray `README.md` or `.DS_Store` is enough. The names in `licenses` can have letters, digits, dots, hyphens and underscores.

`ferristube-pack` makes this file. It builds the Rust code in the current folder, takes everything else from the folder `package`, and writes `<id>.ferristube`. With `--code FILE` it packs a `.wasm` file that something else has built. It doesn't check the rules on this page. FerrisTube does that when you install the file, and says what's wrong.

## The manifest

This one uses every field:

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
| `app` | Version | The oldest FerrisTube that it works with, such as `"0.1.0"`. An older one refuses to install it. |
| `id` | Text | 3 to 40 small letters, digits and hyphens, starting with a letter. Never change it: an update with another ID is another extension. |
| `name` | Text | Up to 200 characters. Cards show it in small print, so keep it short. |
| `author` | Text | Up to 200 characters |
| `version` | Version | Three numbers, such as `"1.2.0"`. `"1.2"` doesn't work. |
| `description` | Text | Up to 2000 characters. People read it before they install. |
| `license` | Text | Up to 200 characters. The [SPDX name](https://spdx.org/licenses/) of your code's licence. |
| `website` | Text | Optional. Starts with `https://`. |
| `permissions` | Object | Optional. See below. |
| `settings` | List | Optional, up to 50. See [Options and saved data](data.md#options). |

Any other field is an error, so a typo shows up right away.

### Permissions

| Field | Type | Default | What it's for |
| --- | --- | --- | --- |
| `playing` | `true` or `false` | `false` | Hearing what plays |
| `picture` | `true` or `false` | `false` | Seeing parts of the video. Needs `playing` too. |
| `slots` | List of `"beside"`, `"video"` and `"bar"` | `["beside"]` | Where it shows things |
| `sites` | List of up to 10 names | `[]` | The sites that it can ask |
| `control` | `true` or `false` | `false` | [Controlling what plays](events.md#controlling-what-plays) |
| `pages` | `true` or `false` | `false` | Nothing yet. FerrisTube refuses an extension with `true`. |

Of `beside` and `video`, the first one in your list is where cards go until the person moves them. If you write `slots` yourself, the default is gone. Name `beside` too if you want it.

[Permissions](permissions.md) says what the person sees for each.

## Licences

Put the text of your own licence into `licenses`, and the texts of everything that ends up in your code. For Rust that's at least the standard library and `wit-bindgen`. The template has a file for those two. If you add crates, [cargo-about](https://github.com/EmbarkStudios/cargo-about) can list theirs.

People can read all of these in the settings, under "Licenses".
