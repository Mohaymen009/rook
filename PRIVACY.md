# Privacy

Rook has no servers, no accounts and no statistics. Its makers receive nothing from you: not what you visit, not that you use it, not when it crashes.

## What stays on your PC

Bookmarks, history, cookies, passwords, addresses, cards and settings are in one folder: `%LOCALAPPDATA%\Rook\data`, or the `data` folder next to `rook.exe` in the portable version. Passwords, cards and cookies are encrypted. [SECURITY.md](SECURITY.md) explains how.

An import reads the other browser's files through a copy. That copy is deleted afterwards, and the other browser isn't changed.

## What Rook connects to

Apart from the websites you open:

| What | Where | When | Turn it off |
|---|---|---|---|
| Site addresses | Quad9 or Cloudflare, encrypted | For every new site. In Speed mode it's Cloudflare | Settings > Connection: use your internet provider |
| Block lists of the ad blocker | The makers of those lists, on GitHub, Cloudflare, jsDelivr and GitLab | Every few days | The ad blocker's own settings |
| Extensions | Google's Chrome Web Store | When you add one, and to keep it up to date | Settings > Connection |
| Spelling dictionaries | Google | When you add a language | Settings > Connection |
| Search shortcuts such as `!w` | GitHub | Now and then | Settings > Search |
| Updates | GitHub | Once a day while Rook is open. Nothing about you or your PC is sent along | Settings > About Rook: only look when I ask |
| The streaming window | GitHub | When you choose to download it. After an engine update it is downloaded again when you close it | Settings > Site permissions > Remove |
| Searches | The search engine you chose | When you search. Suggestions while you type are off at first | Settings > Search |

Each of these sees your internet address, like any website does. Google's own addresses for statistics and reports are on Rook's block list.

## Accounts

The Accounts page looks for the cookie that each listed site sets when you are signed in. That happens on your PC and is sent nowhere. You always type your password on the site's own page, and Rook can't see it there.

## The streaming window

Protected video needs Widevine, a closed component from Google. It is only installed in the streaming window, and only after you press Allow. That window then asks Helium's servers for updates of it, and streaming services can use it to recognise your device. Rook's block list doesn't apply there, but the ad blocker does. Its sign-ins are kept apart from Rook's, and their key is protected in the same way.

## Private windows

A private window has its own temporary folder, which is deleted when you close it. It hides what you did from other people who use this PC, not from websites or your internet provider.
