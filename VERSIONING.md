# Versioning and releases

Only `desert-tooling` gets release tags. The plugin version describes what
changes for players. The Steam build identifies the game it was tested on.

| Crate | Version | Release tag |
| --- | --- | --- |
| `desert-tooling` | 0.21.0 | `desert-tooling-v0.21.0` |
| `desert-harvest` | 0.13.0 | Internal |
| `desert-overlay` | 0.5.0 | Internal |
| `desert-dispatch` | 0.7.1 | Internal |
| `desert-core` | 0.17.0 | Internal |

These versions come from the crate manifests. The startup log prints the
plugin, Harvest, Overlay and Dispatch versions. A tag in this table can
refer to a release still in preparation. Check
[GitHub Releases](https://github.com/KiefBC/desert-modding/releases)
for published builds.

## Choosing a version

Follow [Semantic Versioning](https://semver.org/). The player interface
includes filenames, INI keys and defaults, hotkeys, behavior and the
structured fields and prefixes in the log.

- **Patch** for fixes, refactoring and game updates that keep the same interface.
- **Minor** for new features, optional settings or installation requirements.
- **Major** for incompatible changes such as removing a key or changing
  what a multiplier means. Before 1.0, a minor release can also break
  compatibility. Document the upgrade steps.

Version internal libraries by their Rust APIs. Reserve 1.0 for a settled
player interface, complete documentation and no known issues.

## Cutting a release

Record player-facing changes under `## [Unreleased]` as you make them.
When you bump the plugin version, move those notes into the dated entry
for that version. Both `just check-versions` and the release workflow reject
a numbered entry with a missing date, an invalid date or no notes.

1. Bump `version` in `crates/desert-tooling/Cargo.toml` and refresh
   `Cargo.lock` with `just build`.
2. If the game changed, finish the compatibility checks. Keep
   `CALIBRATED_BUILD` in `crates/tools/src/paths.rs`, the Steam build in
   the player guide and the `build` in `baise.toml` together. Update the
   card's date, status and note to match the evidence.
3. Use `## [x.y.z] - YYYY-MM-DD` in `crates/desert-tooling/CHANGELOG.md`
   in the same commit as the bump.
   Include the Steam build and any upgrade instructions. Only this entry
   becomes release notes, so summarize any untagged versions since the
   previous release. Run `just sync-versions` and review the changes.
4. Run `just ci`, `just verify` and `just dist`. The last command verifies
   `dist/DesertTooling-<version>.zip` and `dist/SHA256SUMS`. It compares the
   packaged ASI, INI, player guide, changelog, project license, library
   notices and both font licenses with the built DLL and source files.
   Use `just verify-dist` to repeat the check on the same zip.
5. Test the packaged plugin in game. Check startup, the changed features
   and the session log. Record what was verified.
6. Merge into `main`. From the merged commit, create and push the tag
   matching the manifest.

   ```sh
   git tag desert-tooling-v0.21.0
   git push origin desert-tooling-v0.21.0
   ```

Release tags run the same Windows library tests, isolated pickup and Trust
replay, and DX12 WARP rendering test as pull requests. Once those pass, the
release job checks that the tag matches the version and points to a commit
on `main`. It runs the Linux checks, checks DLL imports, verifies the package
and checksums, then publishes the assets on GitHub.

The Nexus job verifies the same download and uploads it using
`NEXUS_API_KEY` and the file GroupID in `crates/tools/nexus-targets.json`.
An empty `file_id` skips Nexus publication.
