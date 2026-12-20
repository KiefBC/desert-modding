# Current state

## Game build

**Steam build 27471360** was tested in game on 2026-12-18 with the
Dispatch fix in Desert Tooling 0.19.3. The session log confirmed the changes.

- Harvest patched all 300 supported gathering records.
- Dispatch read 1,120 faction nodes and changed 939 missions and 221 reward rows.
- Turning Dispatch off restored the original values. Turning it on reapplied the changes.

These counts show which records the plugin changed. Checking an actual
payout requires comparing inventory before and after the action.

## Where to check

- [Player guide](../repo/desert-tooling/index.md) names the targeted Steam build.
- [Changelog](../repo/desert-tooling/CHANGELOG.md) records earlier tests and fixes.
- [Versioning](../repo/VERSIONING.md) lists manifest versions. The first
  `[tooling]` line of each session identifies the installed plugin.
- [Open questions](open-questions.md) lists checks that still need evidence.
