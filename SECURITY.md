# Security and privacy

## Supported versions

Once v0.1.0 is published, only the latest release and `main` receive
security fixes. Before the first tagged release, only `main` is supported.

## Reporting a vulnerability

Please report suspected vulnerabilities privately through GitHub
Security Advisories on this repository (or contact the repository owner
directly if advisories are unavailable). Do not open a public issue for
a security problem. Include affected version, impact, and reproduction
steps; you will get an acknowledgement as soon as practical.

## Privacy posture

LootLoop is offline-first by design:

- No accounts, telemetry, analytics, remote APIs, or other external
  network calls in the app. The engine, UI, and local database run
  entirely on your machine; the only fetch is loading bundled preset
  files from the app's own local assets.
- Project data lives in a local SQLite database under your OS app-data
  folder (`%APPDATA%\com.lootloop.app\lootloop.db` on Windows) and in
  JSON files only where you explicitly export/import them.
- Uninstalling the app does not delete your database or exported files.
- Imported project files are shape- and semantics-validated before use;
  invalid files are rejected with an explanation.

## Handling project files

Treat `.json` project exports like any data file from an untrusted source
until validated: LootLoop validates structure, references, ranges, and
duplicates on import, but you should still review unfamiliar files
before relying on computed balance results.
