# Security

## Report a problem

Please don't describe a security problem in a public issue. Use [Report a vulnerability](https://github.com/Mohaymen009/rook/security/advisories/new) instead. Say which version you have, what happens, and how to see it happen. Only the newest version gets fixes.

Problems in the engine itself belong with [Chromium](https://www.chromium.org/Home/chromium-security/reporting-security-bugs/).

## How your sign-ins are protected

- Passwords, cards and cookies are encrypted with AES-256-GCM. The key is encrypted by Windows (DPAPI) for your account.
- The key is only in the browser's own file for a moment while it starts. Otherwise Rook keeps it in a different form and place, where viruses made for other browsers don't look.
- Rook doesn't let other programs of your account read its memory or the browser's.
- With a password set, the key is also encrypted with that password. Without it, nobody can open your sign-ins while Rook is closed, and nobody can recover them if you forget it.
- The engine's sandbox is always on. Links from other programs can't change how the engine starts.

## What it can't stop

- A virus with administrator rights, or one made for Rook.
- A virus that records what you type.
- Without a password of your own: a program running in your Windows account that knows exactly where Rook keeps its key.
- New dangerous sites that no list knows yet, and code in a bookmark that is hidden well enough to fool the check.

## Importing

Rook reads other browsers' files only after you choose a browser. It opens what Windows lets your own account open. Chrome, Edge and Brave lock new cookies and passwords to themselves, and Rook leaves those alone. It never closes another browser, never runs what it imports and never copies extensions.

An exported password file is readable by anyone who opens it. Rook offers to delete it as soon as the passwords are in.

## Downloads and updates

Downloads of Rook aren't signed with a certificate. Each release lists the SHA-256 checksums of its files. When Rook updates itself, it gets the setup program from this repository over an encrypted connection and checks its checksum. When it updates only the engine, it also checks the signature of the engine's makers before it makes its changes.

Rook looks for updates once a day and tells you when one is ready. If you turned that off, press **Check for updates** every week or two. An update is trusted because it comes from this repository, so whoever controls the repository controls the updates.
