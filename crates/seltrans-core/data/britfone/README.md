# British DJ transcriptions

`en_GB.txt` is generated from the [Britfone 3.0.1 main dictionary](https://github.com/JoseLlarena/Britfone/blob/1062be14adc96c358f2087ac5449d72130c7a6f4/britfone.main.3.0.1.csv)
by Jose Llarena. The MIT notice is included in
[THIRD_PARTY_NOTICES.md](../../../../THIRD_PARTY_NOTICES.md) and ships with both packages.

To regenerate from the repository root, download the linked CSV and run
`python3 scripts/import-britfone.py /path/to/britfone.main.3.0.1.csv`.
The importer verifies the source SHA-256. Builds and lookups use only the
checked-in TSV.

The importer maps Britfone's /ɹ ɛ ɐ g/ to /r e ʌ ɡ/, keeps /ɜː/ and weak /i/,
and omits stress on monosyllables. Britfone marks stress on vowel tokens.
The importer estimates syllable boundaries using the longest valid onset
before each stressed vowel. This can differ from editorial syllabification,
especially in compounds. It skips multisyllabic entries with missing or
ambiguous primary stress, multi-word entries and leading-apostrophe fragments.
Distinct pronunciations retain their original order.
