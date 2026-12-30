# Publishing

There's no store and no list of extensions yet. You give people the `.ferristube` file, for example as a release on GitHub, and they install it by hand.

## Before you share it

- Try the finished file in a FerrisTube that never had your extension. Removing yours first does the same.
- Read the install window as a stranger would. Does the description say why you need each permission?
- Raise `version` in the manifest.
- Check that `licenses` has the text for everything in your code.
- Set `app` to the oldest FerrisTube that you have tried it with.

## Updates

FerrisTube doesn't look for updates of extensions. People have to get the new file from you, so give them a way to hear about it. The `website` in your manifest becomes a button in the settings.

Opening the new file updates the extension and keeps its options, its secrets and its store. [Permissions](permissions.md#updates) says what happens if it wants more. An older version can be installed over a newer one too, and FerrisTube calls that "Go back".

Your next version may find data in the store from any version before it. Read it carefully, and don't crash on something odd.

## Nobody signs extensions

There are no signing keys. FerrisTube tells people that it hasn't checked your extension, and it can't tell whether a file really comes from you. If another file has your `id`, FerrisTube takes it for an update of yours, and only points out when the author's name differs.

So give people one place to download from, over HTTPS. If you like, put the SHA-256 of the file next to it.

## Licences

This is what we know. It isn't legal advice.

- The template and `extension.wit` are under the MIT licence. You can make anything out of them, under any licence you like, also without sharing your code. Only their licence text has to come along, and that's `template.txt` in the template's `package/licenses`.
- FerrisTube itself is licensed under GPL-3.0-only. So are the other examples and the recipes. If you copy more than a line or two of those and share what you make, you have to offer your source code under GPL-3.0 too.
- FerrisTube doesn't check which licence you use. The manifest needs a name and the package needs a text.
