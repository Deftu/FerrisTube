# Security

## Report a security problem

[Report it privately on GitHub](https://github.com/Deftu/FerrisTube/security/advisories/new), where only you and the maintainers can read it. You need a GitHub account. Please don't open a public issue or pull request for it, as everybody could read about the problem before there's a fix.

Some examples of what belongs there:

- An extension gets at something that it has no permission for.
- A video, a page or a file makes FerrisTube run somebody else's code.
- Another person in your network gets at your account or your downloads.
- FerrisTube accepts an update that we didn't sign.

In your report, tell us:

- What somebody could do with it, and what they need first, such as a place in the same network.
- How to make it happen, step by step. Attach the file or extension if it takes one.
- Which FerrisTube you have (Settings, About), and which system.

Never send cookies, even in a private report. Check logs and screenshots for your name, your account and the videos you watched.

If a library that we use has a known problem, tell us how it reaches FerrisTube. We already [check our libraries](CONTRIBUTING.md#known-holes-in-libraries) against a public list.

## What happens next

A maintainer reads your report and answers you there. If we can confirm the problem, we fix it in a new version. We can't tell you in advance how long that takes.

## Versions that get fixes

Only the [newest version](https://github.com/Deftu/FerrisTube/releases/latest) gets fixes. Please check that the problem is still in it before you report it.
