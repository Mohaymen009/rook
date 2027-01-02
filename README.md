<p align="center"><img src="brand/app-256.png" width="112" alt="Rook's logo: a white chess rook on blue"></p>
<h1 align="center">Rook</h1>
<p align="center">A private, lightweight web browser for Windows.<br>It blocks ads and trackers, brings your things from your old browser, and protects your sign-ins from viruses that steal them.</p>
<p align="center"><a href="https://github.com/Mohaymen009/rook/releases/latest"><b>Download for Windows</b></a> · <a href="PRIVACY.md">Privacy</a> · <a href="SECURITY.md">Security</a> · <a href="CHANGELOG.md">What's new</a></p>

![Rook with a web page open](docs/images/main.png)

## What it does

**Brings your things with you.** Rook finds Chrome, Edge, Brave, Opera, Opera GX, Opera Air, Vivaldi and other Chromium browsers on your PC. Pick one, choose what comes over, and your bookmarks, history and more arrive with their folders and dates.

**Checks before it imports.** Known dangerous sites, bookmarks that are really code, links that download programs, a changed start page and extensions from outside the store are shown to you first. Nothing is run, and you decide what comes along.

**Saves passwords and fills in forms.** Passwords, addresses and payment cards are encrypted with a key that only your Windows account can open. You can search, add, change, import and export them, and make strong new ones.

**Protects your sign-ins.** Many viruses copy the cookies and passwords that browsers keep. Rook keeps the key away from where they look and keeps other programs out of its memory. With a password of your own, your sign-ins are unreadable while Rook is closed.

**Blocks ads, trackers and dangerous sites.** uBlock Origin is built in. When a pop-up is blocked, Rook tells you and lets you open it.

**Warns you in time.** Bookmarks with hidden code, downloaded programs and powerful extensions are explained in plain words before you keep them.

**Plays protected video.** Netflix, Disney+ and others only play in an engine that is exactly as its makers signed it. Rook opens them in a streaming window that has one. It is downloaded the first time you need it, about 200 MB.

**Lets you choose.** The first start asks whether you want speed, security or maximum privacy. Everything can be changed later.

## How light is it?

Measured in January 2027 on one Windows 10 PC. Lower is better, and the best of each row is bold.

| | Rook 1.1 | Helium 0.23 | Brave 159 | Chrome 159 | Opera 142 |
|---|---|---|---|---|---|
| Space on disk | **194 MB** | 445 MB | 1,104 MB | 509 MB | 459 MB |
| Memory with one empty tab | 195 MB | 176 MB | **122 MB** | 125 MB | 266 MB |
| Memory with eight websites | 1,306 MB | **1,237 MB** | 1,249 MB | 1,952 MB | 2,014 MB |
| Until the window appears | 0.34 s | **0.18 s** | 0.19 s | 0.21 s | 0.29 s |

So Rook takes the least space, and with websites open it uses about a third less memory than Chrome and Opera. It is not the lightest in everything:

- With an empty tab, Chrome and Brave use less. uBlock Origin keeps its lists in memory, Chrome has no ad blocker, and Brave's is part of the browser itself.
- The window appears about 0.15 seconds later, because Rook closes its memory to other programs before anything else. That stays.
- The differences between Rook, Helium and Brave with eight websites are smaller than the difference between two measurements of the same browser.

How it was measured: each browser as it comes, with a new profile of its own and nothing added, on a desktop that wasn't shown on the screen, and at most two browsers at a time. Memory is what belongs to the browser alone (private working set). Every browser first ran for 70 seconds, because ad blockers prepare their lists then. The empty tab was measured 75 seconds after the next start, Rook twice and the others once. The eight websites were measured twice, 30 seconds after opening the last one. The window time is the middle one of five starts. Space is for one version. Chrome, Brave and Opera keep the previous one for a while too. The websites were Wikipedia, YouTube, CNN, Reddit, GitHub, The Guardian, BBC and IMDb, and their ads change, so your numbers will differ. Firefox, Edge, Vivaldi, LibreWolf, Mullvad and Zen weren't measured.

## Screenshots

| | |
|---|---|
| ![The new tab page](docs/images/new-tab.png) New tab | ![Settings](docs/images/settings.png) Settings |
| ![Choosing a browser to import from](docs/images/import.png) Import | ![Suspicious items found during an import](docs/images/import-check.png) The safety check |
| ![The password manager](docs/images/passwords.png) Passwords | ![Password and autofill settings](docs/images/autofill.png) Passwords and autofill settings |
| ![The setup program](docs/images/installer.png) Installation | ![Your accounts](docs/images/accounts.png) Accounts |

<p align="center"><img src="docs/images/save-password.png" width="375" alt="Rook asks whether to save a password"></p>

These are pictures of the program itself. The names, passwords and accounts in them are made up. The web page in the first one is from [Wikipedia](https://en.wikipedia.org/wiki/Rook_(chess)), under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

## Install

You need Windows 10 or 11, 64-bit, and about 500 MB of free space while it installs. Afterwards Rook takes about 195 MB. An administrator account isn't needed.

1. Download `RookSetup-1.1.0.exe` from the [latest release](https://github.com/Mohaymen009/rook/releases/latest).
2. Open it. Windows may say it protected your PC, because Rook isn't signed with a paid certificate. To be sure the file is the right one, compare its checksum with the one on the release page: `Get-FileHash RookSetup-1.1.0.exe`. Then choose **More info** and **Run anyway**.
3. Pick a folder and your shortcuts. Rook only joins Windows' list of browsers if you tick that box, and your default browser stays the same until you change it.

To remove Rook, use **Installed apps** in Windows' settings. You choose whether your browsing data goes too.

**Portable version.** Unpack `Rook-1.1.0-portable.zip` anywhere and open `rook.exe`. Your data stays in the folder next to it. It takes about 430 MB, because its files aren't packed. Saved sign-ins only open on the PC they were made on, unless you set a password in Rook.

**Updates.** Rook looks for a new version on GitHub once a day, downloads it in the background and tells you when it is ready. Press **Restart now** and your tabs come back, or ignore it and it is installed the next time you open Rook. In **Settings > About Rook** you can choose to be told before anything is downloaded, or to look only when you ask. On a connection with a data limit, choose one of those: most updates of Rook are under 1 MB, but an engine update is about 200 MB.

## Importing from each browser

| | Bookmarks, history, addresses, form entries | Cookies | Passwords |
|---|---|---|---|
| Opera, Opera GX, Opera Air | Yes | Yes | Yes |
| Chrome, Edge, Brave | Yes | Older ones only | Older ones, or from an exported file |
| Vivaldi and other Chromium browsers | Yes | Depends on the browser | Depends on the browser, or from an exported file |

Chrome, Edge and Brave lock new cookies and passwords so that no other program can open them. Rook doesn't try to get around that. For passwords it shows you how to export them, finds the file, imports it and offers to delete it. For cookies you sign in again.

The Opera and Chrome import was tested with made-up profiles in those browsers' formats. The others use the same formats but weren't tested one by one.

## Known limitations

- **Netflix, Disney+ and others play in a window of their own.** You sign in there separately, and Google's Widevine component is installed there when you allow it. Some services show a lower picture quality in browsers like this one. It was tested with Google's public test video and up to Netflix's sign-in page, not with a paid account.
- **No sync between devices.** Chrome's sync only works with Google's own keys.
- **Not signed.** SmartScreen warns about the download, and some virus scanners may be suspicious of a new program.
- **No browser stops every virus.** One with administrator rights, or one written for Rook, can still get through. See [SECURITY.md](SECURITY.md).
- **Some sites still notice the ad blocker.**
- **Private doesn't mean anonymous.** Websites and your internet provider still see your address. For more, Rook can open a window through Tor Browser if you have it running.
- **Windows only, in English.**

## Build it yourself

You need [Rust](https://rustup.rs) and, for the installer, Python 3.

```powershell
cargo test
cargo build --release
```

Then get the engine, and let Rook check and prepare it:

1. Download `helium_0.23.4.1_x64-windows.zip` from the [engine's releases](https://github.com/imputnet/helium-windows/releases).
2. Put `target\release\rook.exe` in an empty folder, for example `C:\rook-build`.
3. Run `C:\rook-build\rook.exe install <the zip file>`. It checks the engine's signature, then adds Rook's name, pages and changes.
4. Make the downloads: `python setup\pack.py C:\rook-build target\release\RookSetup.exe out`.

Where things are:

| | |
|---|---|
| `src/` | The program: starts the engine with private settings, decides what may connect, guards the key, imports |
| `panel/` | Setup, settings, import and warning pages |
| `newtab/` | The new tab page |
| `setup/` | The setup program |
| `brand/` | The logo, and the script that draws it |

## Help and problems

Found a bug or have an idea? [Open an issue](https://github.com/Mohaymen009/rook/issues). For security problems, follow [SECURITY.md](SECURITY.md). Want to help? See [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence and credits

Rook is free software under the [GNU GPL 3.0](LICENSE).

It stands on the work of others. The engine is [Chromium](https://www.chromium.org), in the build made by the [Helium](https://github.com/imputnet/helium) project and changed by Rook. The ad blocker is [uBlock Origin](https://github.com/gorhill/uBlock). [NOTICES.md](NOTICES.md) lists everything, with its licence and source code. None of these projects makes or endorses Rook.
