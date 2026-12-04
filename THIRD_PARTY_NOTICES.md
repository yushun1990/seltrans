# Third-Party Notices

Seltrans source code is licensed under the [MIT License](LICENSE).

Distributed Seltrans binaries and packages embed lexical pronunciation data and
statically link permissive third-party libraries summarized below.

## 1. Offline US IPA Wordlist (`ipa-dict` / CMUdict)

`crates/seltrans-core/data/ipa-dict/en_US.txt` is embedded into `seltrans` from
[open-dict-data/ipa-dict](https://github.com/open-dict-data/ipa-dict) (commit
`972cd67dd5f96bc5660e28070cde26e3928abcd7`), derived from the Carnegie Mellon
Pronouncing Dictionary (`CMUdict`).

- **ipa-dict**: MIT License — Copyright (c) 2016 dohliam.
  Full text: [`crates/seltrans-core/data/ipa-dict/LICENSE`](crates/seltrans-core/data/ipa-dict/LICENSE)
  (installed as `ipa-dict-LICENSE` in binary distributions).
- **CMU Pronouncing Dictionary**: BSD-2-Clause License — Copyright (C) 1993-2015
  Carnegie Mellon University.
  Full text: [`crates/seltrans-core/data/ipa-dict/LICENSE-CMUdict`](crates/seltrans-core/data/ipa-dict/LICENSE-CMUdict)
  (installed as `ipa-dict-LICENSE-CMUdict` in binary distributions).

## 2. Bundled SQLite Library

Seltrans builds SQLite via `rusqlite` / `libsqlite3-sys` (`bundled` feature).

- **SQLite C engine**: Dedicated to the public domain by its authors
  (<https://www.sqlite.org/copyright.html>).
- **`rusqlite` / `libsqlite3-sys`**: MIT License.

## 3. Rust Crate Dependencies

Release binaries statically link Rust crates licensed under permissive open-source
licenses (`MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`,
`Unicode-3.0`, `Zlib`, and `CDLA-Permissive-2.0`), including:

- `gtk4-rs` / `libadwaita-rs` (`MIT`)
- `serde`, `serde_json`, `toml`, `fs4`, `async-channel` (`MIT OR Apache-2.0`)
- `ureq` (`MIT OR Apache-2.0`)
- `rustls` (`Apache-2.0 OR ISC OR MIT`) and `rustls-webpki` (`ISC`)
- `ring` (`Apache-2.0 AND ISC`, containing BoringSSL and OpenSSL-derived code)
- `webpki-roots` (`CDLA-Permissive-2.0`, Mozilla CA root bundle data)

System libraries (`libgtk-4`, `libadwaita-1`, `glib2`, `glibc`) and external helper
commands (`wl-clipboard`, `pipewire-utils`, `espeak-ng`, `python3`) are dynamically
linked or invoked from the host operating system rather than bundled.
