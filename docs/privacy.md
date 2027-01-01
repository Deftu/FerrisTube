# Privacy

FerrisTube doesn't collect any data. To work, it contacts these services:

| Service | What it gets | When |
| --- | --- | --- |
| YouTube | What you watch, what you search for and which ads you see, as on the website. If search suggestions are on, also what you type in the search box. If you're signed in, this goes to your account. | Always |
| GitHub | That someone uses FerrisTube. It doesn't learn your version, your account or what you watch. If you install an update, it sees which file you download. | Each time you start FerrisTube, and every 6 hours while it's running. You can turn it off under Settings, About. |
| Return YouTube Dislike | Every video you open, and your likes and dislikes | While the extension is on. It's on from the start. |
| SponsorBlock | The start of a hash that many videos share, so it can't tell which one you're watching | While the extension is on |
| DeArrow | The same kind of hash for titles. Its thumbnail service learns which videos it makes pictures for. | While the extension is on |
| Wikidata and Wikipedia | The channel of the video | When you open Context |
| Google Fact Check | The title of the video, or what you search for | When you open Context, and only if you added a Google key |
| Discord | The video you're watching, or only that you're watching something | While Discord status is on. The Discord app on your computer passes it on. |
| Hugging Face | That you download the file for voice search | Once |
| GitHub | That someone uses FerrisTube. It doesn't learn your version, your account or what you watch. If you install an update, it sees which file you download. | Each time you start FerrisTube, and every 6 hours while it's running. You can turn it off under Settings, About. |
| `ferristube.deftu.dev` | The same as GitHub. FerrisTube's developer runs this address through Cloudflare, so that updates still reach you if they ever have to leave GitHub. | At the same times as GitHub, and turned off with the same setting |
| YouTube, for a TV | Which videos you play on the TV, what you press, and the name "FerrisTube". It doesn't get your account. | While FerrisTube is connected to the TV |
| Sites of an extension you installed | Whatever the extension sends. That can include the video you're watching, and parts of its picture if you allowed that. The install window names the sites. | While that extension is on |

Like any website, all of them see your IP address.

Return YouTube Dislike stores your ratings under a random ID, together with your IP address. It doesn't learn your name or your YouTube account. You can turn off "Share your likes and dislikes" and still see the counts.

Context loads when you open it. You can also set it to load for every video.

## Search history

FerrisTube keeps your past searches in a file next to its settings, separately for each account. "Remove" and "Clear all" only change that file. Signing out deletes the list for that account. FerrisTube adds nothing to it while your YouTube history is paused.

## Your sign-in

FerrisTube signs in with YouTube's cookies and sends them only to `youtube.com` and its subdomains, over HTTPS. Anyone who has these cookies can use your YouTube session, so protect them like a password.

| System | Where FerrisTube keeps them |
| --- | --- |
| Windows | Windows Credential Manager, in entries whose names contain `ferristube` |
| Mac | An encrypted file, with its key in the Keychain |
| Linux | Your desktop's keyring |
| Android | Encrypted files, with the key in Android's Keystore |
| iPhone | The Keychain |

The names, email addresses and channels in your account menu are stored in the same place. So are your Google key for fact-checks and the cookies YouTube sets while you're signed out. None of it goes into the settings file, the backup file or your phone's backups.

FerrisTube renews the cookies every 10 minutes for the account you're using. Google can tie a session to the browser it was made in, and FerrisTube turns that off, because a tied session would stop working after a few hours.

"Sign out" deletes the current account's cookies from your device, and "Sign out of all accounts" deletes all of them. The session itself stays open on Google's side. You can end it in the list of devices in your Google account.

## Logs

FerrisTube writes down what it does, so that we can find out why something went wrong. The files stay on your device. FerrisTube never sends them anywhere.

- **What's in them:** the version, your system, processor, memory, graphics card and language, and what happened, such as "signed in", "the download of a video failed" or "the sound device is gone". Videos only have a short mark, which is a different one each time you start FerrisTube.
- **What isn't in them:** your account, cookies, passwords, codes, searches, titles, comments, and which videos and channels you open.
- **For how long:** the last five times FerrisTube was open, 10 MB at most. "Delete all my data" deletes them as well.

"Detailed logging" under Settings, About also writes down the IDs of the videos and channels you open. Only turn it on if you're looking for a fault. It turns itself off after a day.

| System | Folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Deftu\Ferristube\data\logs` |
| Mac | `~/Library/Application Support/dev.Deftu.Ferristube/logs` |
| Linux | `~/.local/share/ferristube/logs`, or `~/.var/app/dev.deftu.FerrisTube/data/ferristube/logs` for the Flatpak version |
| Portable version | `data\logs`, next to the program |

Phones don't show that folder. "Save a report" works there too: it puts all of this into one text file, which you can read before you give it to anyone. If you share a report, other people can see what's in it.

## Deleting your data

"Delete all my data" under Settings, General removes everything FerrisTube has saved on your computer: your settings, search history and sign-ins, paired devices, extensions with their data, and the cache. You see the sizes first. Downloaded videos only go if you tick them. FerrisTube then closes.

- Screenshots, backups and videos you saved as files stay.
- Your session stays open on Google's side, as after signing out.
- The installed and the portable version on one PC share their sign-in, so deleting it in one signs you out in the other.
- If you changed the folder for downloads before version 0.2.0, videos in the older folder can stay. FerrisTube didn't remember it back then.

You can do the same without opening FerrisTube. Start it with `--forget-data settings`, and add `videos` to delete those too.

On Android, removing the app deletes everything except the videos and pictures you saved to your gallery. "Clear storage" in Android's settings does the same without removing it. On an iPhone, choose "Sign out of all accounts" before you remove the app, because iOS keeps the Keychain.

## Paired devices

Paired devices talk to each other directly over an encrypted connection. They exchange their names, the video and its position, your queue and the buttons you press. They never share the account you're signed in with. The one exception is when you use a computer to [sign in on your phone](guide.md#signing-in-on-a-phone-with-your-computer), which creates a separate session for the phone.

FerrisTube doesn't listen for other devices until you open the pairing window. After you've paired one, your computer announces FerrisTube on the network whenever a paired device isn't connected. Others on that network can see that someone uses FerrisTube, but not your name, what you watch or how many devices you have. A phone doesn't announce itself, but others can see it looking for FerrisTube.
