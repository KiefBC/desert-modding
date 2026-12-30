# Reading the log

Open `bin64/DesertTooling.log` and search backwards for
`Desert Tooling` followed by a version and `loaded`. The plugin appends
each session to the same file. Developers can follow it with `just log`.

The first two fields show seconds since startup and the Windows thread ID.
The next tag identifies the part of the plugin that wrote the line.

| Look for | What to check |
| --- | --- |
| `[tooling]` | Plugin and subsystem versions. `REFUSING TO START` names an older ASI to remove. |
| `[ini]` | Loaded settings, migrations, invalid values and reloads. Check the subsystem tag for the affected section. |
| `[overlay]` | DX12 startup, menu key, font and display settings. |
| `[harvest] [world]` | Whether the plugin found the player and can send pickups. Coordinates can work even when pickups fail. |
| `[harvest] [trust]` | Requested and confirmed Trust changes. With Harvest debug logging on, compare nearby names, entity IDs, distances and scores. |
| `[gather]` | Pickup attempts, bag checks and skipped targets. Press F11 for a nearby survey. |
| `[recv]` | Item notifications with `LogReceived=1`. Compare the quantity with your bag before and after the pickup. |
| `[harvest] [stat]` | Recognised and patched gathering records. At 1×, zero writes are expected. Unread streams or key mismatches need investigation. |
| `[dispatch] [hook]` | Mission and drop records read and edited. Check for failed walks or refused writes. |
| `[live]` | Changes to records already in memory. Check the summary after moving a slider. |
| `[dispatch] [banking]` | Whether finished missions can defer rewards or count surplus workers. |
| `[buffs]` | Optional read-only report enabled by `DumpBuffs`. |

## After a game update

Search the latest session for `NOT FOUND`, `AMBIGUOUS`, `NOT hooking` and
`WARN`. A failed check may disable just one feature. An installed hook
alone doesn't prove the game loaded or changed any records.

For a report, include the Steam build, the session log and one example
with the settings, expected result and actual result. Turn off verbose
logging after reproducing the problem.
