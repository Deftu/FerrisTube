# Publishing

There's no store or public list of extensions yet. You share the `.ferristube` file yourself, for example as a release on GitHub, and people install it by hand.

## Before you share it

- Test the finished file without any saved data from earlier versions. Removing your extension first is enough.
- Read the install window as if you'd never heard of the extension. Does the description explain why it needs each permission?
- Raise `version` in the manifest.
- Check that `licenses` covers everything in your code.
- Set `app` to the oldest FerrisTube you've tested with.

## Updates

FerrisTube doesn't check for updates to extensions. People have to get the new file from you, so tell them where you announce new versions. The `website` in your manifest becomes a button on the settings page.

Opening the new file updates the extension and keeps its options, secrets and store. FerrisTube [asks the user first](permissions.md#updates) and points out new permissions. People can also install an older version over a newer one, which FerrisTube calls "Go back".

Your code may find data in the store from any earlier version, so make sure it can handle an old format without crashing.

## Extensions aren't signed

FerrisTube can't verify that a file really comes from you, and it tells users that it hasn't checked the extension. If another file uses your `id`, FerrisTube treats it as an update to yours. It only warns the user if the author's name is different.

Offer the download in one place, over HTTPS. You can put the file's SHA-256 next to it so that people can compare.

## Licences

This is our understanding and not legal advice.

- The template and `extension.wit` use the MIT licence. You can build anything with them under any licence, and you don't have to share your code. You only have to include their licence text, which is `template.txt` in the template's `package/licenses`.
- FerrisTube, the other examples and the recipes use GPL-3.0-only. If you copy more than a line or two from them and share the result, you have to offer your source code under GPL-3.0 as well.
- FerrisTube doesn't check which licence you chose. The manifest needs its name, and the package needs its text.
