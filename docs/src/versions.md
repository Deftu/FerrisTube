# Versions

FerrisTube is at version 0.1.1, and we don't guarantee anything about extensions yet. Until 1.0, an update can break yours. This page describes the plan and what FerrisTube checks today.

## The interface

The interface has its own version number, currently 1.0.0. It's in the first line of `extension.wit` and appears as `"api": 1` in the manifest.

The plan for version 1:

- We can add functions and interfaces at any time. Code that doesn't use them keeps working.
- Records and variants don't change, because even a small change would break every extension that uses them. That kind of change needs a version 2, which would exist alongside version 1.

We may still have to break this plan before FerrisTube 1.0. If we do, the release notes will say so.

## What FerrisTube checks

| Check | When | If it fails |
| --- | --- | --- |
| `app` in the manifest is this version of FerrisTube or an older one | Installing and starting | It needs FerrisTube 0.9.0 or newer, and this is 0.1.1. |
| `api` is `1` | Installing and starting | It needs a newer FerrisTube. |
| The code only uses interfaces that this FerrisTube has | Installing and starting | It needs a newer FerrisTube, for `name@version`. |
| The functions and types fit | Installing and starting | Its code uses the interface in a way that doesn't fit. |
| The file is the one that was installed | Starting | Its files were changed after it was installed. |

If an extension no longer fits after an update of FerrisTube, it doesn't start, and its settings page gives the reason. Its saved data stays.

Your manifest can set the oldest FerrisTube that works, but there's no field for the newest one.

## Using newer functions

If you use a function that was added later, set `app` to the FerrisTube version that introduced it. People with an older version then see which one they need.

Your copy of `extension.wit` doesn't update itself. To use something new, get the current file from [the repository](https://github.com/Deftu/FerrisTube/blob/main/crates/ferristube-wasm/wit/extension.wit).
