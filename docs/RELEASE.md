# Release checklist (maintainers)

For publishing a versioned release (LL-025). Website hosting is deferred
post-v0.1.0; GitHub Releases is the download channel meanwhile.

## 1. Freeze and verify

- All board milestones for the release are DONE; `main` is green:
  `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `npm test`, `npm run typecheck`,
  `npm run format:check`, `npm run build`.
- Update `CHANGELOG.md`: rename `[Unreleased]` to `[X.Y.Z] - YYYY-MM-DD`,
  add a fresh `[Unreleased]` section above it, commit as
  `docs(LL-025): prepare X.Y.Z changelog` on a `release/X.Y.Z` branch
  merged to `main` before tagging.

## 2. Build artifacts

```powershell
npm run tauri build
```

Produces `target\release\bundle\nsis\lootloop_X.Y.Z_x64-setup.exe`
(the v0.1 installer target) and `target\release\lootloop.exe`.

Compute checksums for both assets and write `SHA256SUMS.txt`
next to them (filenames only, lowercase hex as produced):

```powershell
$files = @(
  "target\release\bundle\nsis\lootloop_X.Y.Z_x64-setup.exe",
  "target\release\lootloop.exe"
)
$files | ForEach-Object {
  $h = Get-FileHash $_ -Algorithm SHA256
  "$($h.Hash.ToLower())  $(Split-Path $_ -Leaf)"
} | Set-Content SHA256SUMS.txt
```

## 3. Tag and publish

- Tag the exact `main` commit: `git tag vX.Y.Z`, push branch and tag.
- Create a GitHub Release for the tag:
  - Title: `LootLoop vX.Y.Z`
  - Notes: the `[X.Y.Z]` changelog section verbatim, plus known
    limitations and the SHA-256 checksums from step 2.
  - Assets: the NSIS installer, the portable `lootloop.exe`, and a
    `SHA256SUMS.txt` containing the hashes.
- Smoke-check the uploaded installer on a clean machine state:
  install, launch, create/save a project, uninstall, confirm the
  `%APPDATA%\com.lootloop.app\lootloop.db` data still exists.

## 4. After publishing

- Confirm the download links work and checksums match the uploaded files.
- Note the release tag + asset hashes in the project board.
