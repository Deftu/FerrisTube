# Extensions for FerrisTube

Start with [Your first extension](../../docs/src/first-extension.md). It says how to build one of these and install it.

| Folder | What it is |
| --- | --- |
| `template` | Copy this to start your own. It works on its own, without the rest of this repository. |
| `bookmarks` | Saves moments of a video. Rows, buttons, marks, the store and a choice in the settings. |
| `caption-finder` | Finds your words in the captions. Captions, marks with an end, and a list in the settings. |
| `break-reminder` | Tells you when it's time for a break. A card with two looks, time without timers, and a number in the settings. |
| `playback-rules` | Passes over very short videos in a playlist, starts videos without sound, and pauses after each chapter. Has a say in what comes next, and controls what plays. |
| `slide-finder` | Lists the slides of a talk while it plays. Sees parts of the video, compares them, and says so when it can't see anything. |
| `recipes` | The [recipes](../../docs/src/recipes.md) of the documentation in one extension |
| `pack` | `ferristube-pack`, which builds an extension and packs it into one file |
| `docs` | Writes the parts of the documentation that come from the code |

To build one, run `ferristube-pack` in its folder.

After a change to `extension.wit` or to code that the documentation shows, run this here:

```sh
cargo run -p ferristube-docs
```
