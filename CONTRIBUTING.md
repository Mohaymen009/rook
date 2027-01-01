# Contributing

Bug reports, fixes and ideas are welcome.

**Reporting a bug.** Use the issue form. The version is under Settings > About Rook. Leave out passwords, addresses of private sites and anything from your `data` folder.

**Changing the code**

1. For anything bigger than a small fix, open an issue first, so nobody does work that doesn't fit.
2. Build Rook as the [README](README.md#build-it-yourself) describes, in a folder of its own. A `data` folder next to `rook.exe` keeps your tests away from your real browser.
3. `cargo test` must pass without warnings. Add a test when you fix a bug that a test can catch.
4. Open a pull request that says what changes for the person using Rook.

**What fits Rook**

- It stays small. A new dependency needs a good reason.
- It asks before it does something that matters, in plain words, and only once.
- It connects to nothing without a reason that is listed in [PRIVACY.md](PRIVACY.md).
- It never gets around the protection of another program or of Windows.

By contributing you agree that your work is released under the GNU GPL 3.0, like the rest of Rook.

Be kind to each other. Comments that attack a person are removed.
