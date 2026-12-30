# Versions

FerrisTube is at version 0.1.0, and nothing about extensions is promised yet. Until 1.0, an update of FerrisTube can break your extension. This page says what's planned and what the code checks today.

## The interface

The interface has its own version, which is 1.0.0. You see it in the first line of `extension.wit` and as `"api": 1` in the manifest.

The plan for version 1:

- New functions and new interfaces can come at any time. Code that doesn't use them keeps working.
- Records and variants stay as they are, because the smallest change to one breaks every extension that uses it. A change like that needs a version 2 beside version 1.

Before FerrisTube 1.0, we may still have to break this plan. If we do, the release notes will say so.

## What FerrisTube checks

| Check | When | If it fails |
| --- | --- | --- |
| `app` in the manifest is this version of FerrisTube or an older one | Installing and starting | It needs FerrisTube 0.9.0 or newer, and this is 0.1.0. |
| `api` is `1` | Installing and starting | It needs a newer FerrisTube. |
| The code only uses interfaces that this FerrisTube has | Installing and starting | It needs a newer FerrisTube, for `name@version`. |
| The functions and types fit | Installing and starting | Its code uses the interface in a way that doesn't fit. |
| The file is the one that was installed | Starting | Its files were changed after it was installed. |

So after an update of FerrisTube, an extension that no longer fits isn't started, and its page in the settings says why. Everything it has saved stays.

FerrisTube only compares versions one way: your extension can say which FerrisTube is too old for it, but not which one is too new.

## Newer functions

If you use a function that came later, set `app` to the FerrisTube that has it. People with an older one then read which version they need.

Your copy of `extension.wit` doesn't update itself. Take the current one from [the repository](https://github.com/Deftu/FerrisTube/blob/main/crates/ferristube-wasm/wit/extension.wit) when you want something new.
