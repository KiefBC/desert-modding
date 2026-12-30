# Current state

## Game build

**Steam build 27471360** was tested in game on 2026-12-18 with the
Dispatch fix in Desert Tooling 0.19.3. The session log confirmed the changes.

- Harvest patched all 300 supported gathering records.
- Dispatch read 1,120 faction nodes and changed 939 missions and 221 reward rows.
- Turning Dispatch off restored the original values. Turning it on reapplied the changes.

These counts show which records the plugin changed. Checking an actual
payout requires comparing inventory before and after the action.

Starting with 0.21.0, [Desert UI](overlay.md) is the only menu. In earlier
sessions, a startup resize returned `0x80070057`, then the game replaced
the swap chain and the menu accepted input. The same error also occurred
with the overlay disabled. Check whether the game recovers and the menu
opens before attributing a startup failure to the overlay.

## Nearby NPCs

On 2026-12-26, the Desert UI build on Steam build 27471360 raised Delkin's
Trust from 48 to 100. He still had 100 after saving and reloading. A
Hernandian Guard went from 7 to 100 and back down to 13. A Boarhound and
a Jindo each went from 5 to 100. The player could take in a dog.
Special mounts have only been tested in simulation.

## Item Limits

The catalogue on Steam build 27471360 covers 263 distinct items. On
2026-12-29, White Lavender went from 23 to 30, Pond Loach from 0 to 25
and Peony from 0 to 25. The previous build then picked up a loose stack
of 358 Peonies, bringing the total to 383. The Windows replay now checks
that both the 358 and 383 stacks stay on the ground.

On 2026-12-30, with Ground items and Foraging enabled, auto-loot left
358 Peonies on the ground at limits of 25 and 50. It also skipped a
stack of 169 False Hellebore at a limit of 25. Each time the bag held
zero of that item. In the field, the player set Peony to 15. The mod
reduced a yield of 61 to 15 and the game reported receiving 15.

## Where to check

- [Player guide](../repo/desert-tooling/index.md) names the targeted Steam build.
- [Changelog](../repo/desert-tooling/CHANGELOG.md) records earlier tests and fixes.
- [Versioning](../repo/VERSIONING.md) lists manifest versions. The first
  `[tooling]` line of each session identifies the installed plugin.
- [Open questions](open-questions.md) lists checks that still need evidence.
