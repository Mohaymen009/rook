# Notices

Rook is free software under the GNU General Public License, version 3. You may use, study, share and change it. It comes without any warranty. The full text is in `LICENSE` (`LICENSE.txt` in an installed copy), and the source code is at https://github.com/Mohaymen009/rook.

Rook's downloads contain the work below. Rook is not made or endorsed by any of these projects.

## The engine

**Helium 0.23.4.1 for Windows**, Copyright The Helium Authors, GNU GPL 3.0. It is a build of Chromium 159 with changes from ungoogled-chromium and others.

- Source code of this exact version: https://github.com/imputnet/helium-windows/tree/0.23.4.1 and https://github.com/imputnet/helium
- **Rook changed it in January 2027.** Names, logos, texts, the new tab page, some settings pages and the addresses of block lists are replaced, and the question to save a password is switched on again. Rook does this with its own code, in `src/engine.rs`, `src/brand.rs` and `src/pak.rs`. Because of these changes the signatures of the original makers no longer apply to the files.

**Chromium**, Copyright The Chromium Authors, BSD 3-Clause, with many parts under their own licences: https://source.chromium.org. All of them are listed inside Rook at `chrome://credits`.

**ungoogled-chromium**, Copyright The ungoogled-chromium Authors, BSD 3-Clause: https://github.com/ungoogled-software/ungoogled-chromium

**uBlock Origin**, Copyright Raymond Hill, GNU GPL 3.0: https://github.com/gorhill/uBlock. Its block lists, and the malware lists that Rook also uses, belong to their own makers, who are named in the ad blocker's settings.

## In Rook itself

**Instrument Sans**, Copyright The Instrument Sans Project Authors, SIL Open Font License 1.1: https://github.com/Instrument/instrument-sans. The setup program has two smaller versions of it. Licence: `licenses/instrument-sans.txt`.

**Tabler Icons**, Copyright Paweł Kuna, MIT: https://github.com/tabler/tabler-icons. Licence: `licenses/tabler-icons.txt`.

**Rust packages**, used under the MIT licence (most are also available under Apache 2.0): adler2, adler32furious, block-buffer, cfg-if, cpufeatures, crc32fast, crypto-common, digest, equivalent, flate2, generic-array, hashbrown, indexmap, itoa, memchr, miniz_oxide, serde, serde_core, serde_json, sha2, simd-adler32, sirocco, typenum, windows-sys, windows-targets and zmij. zlib-rs is under the Zlib licence, and foldhash, where used, too. Exact versions and checksums are in `Cargo.lock`, and each package's licence is at https://crates.io.

## Downloaded while you use it

The streaming window uses a second copy of Helium, downloaded from its makers. Its two main files are unchanged, and only texts and pictures around them are Rook's. Widevine, Copyright Google, is not part of Rook. The browser downloads it after you agree to Google's terms.

The list of search shortcuts comes from https://github.com/imputnet/helium-services. Names of browsers, websites and search engines belong to their owners and are only used to say what Rook works with.
