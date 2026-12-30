# Desert Tooling

**Version 0.21.0** for Crimson Desert Enhanced, Steam build **27471360**.
See the [changelog](CHANGELOG.md) for changes and upgrade instructions.

Use **Harvest** to choose what to pick up and how much you get.
Use **Dispatch** to change mission time, costs, workers and rewards.
The defaults keep automatic gathering off and all multipliers at 1×.

## Install or upgrade

Close the game. **If you're upgrading, replace only the ASI** to keep
your settings. For a new install, choose one method.

- **Manual install.** Put [Ultimate ASI Loader](https://github.com/ThirteenAG/Ultimate-ASI-Loader)
  in the game's `bin64` folder as `winmm.dll`. Copy `DesertTooling.asi` and
  `DesertTooling.ini` there, next to `CrimsonDesert.exe`.
- **Definitive Mod Manager (DMM).** Import the release zip and enable
  Desert Tooling in the ASI tab. DMM may flag the plugin for reading and
  changing game memory. It uses those functions to check pickups and change
  values while you play.

**Disable DMM's gathering multiplier and unmount the old Desert Gatherer
pack.** Their multipliers stack with this plugin. A 5× pack and `Mining=2`
give 10×.

The plugin creates a default INI if yours is missing. It merges old
`[Looter]` and `[Gatherer]` sections into `[Harvest]` and moves
`Pouches` and `Breakables` there from `[Dispatch]`.
If `[Harvest]` already exists, its settings take priority.

If you used the separate plugins, remove `DesertLooter.asi`,
`DesertGatherer.asi` and `DesertOverlay.asi` from `bin64`. Desert Tooling
refuses to start alongside them. Re-enter settings from their separate INIs.

## Menu and hotkeys

Press **Insert** to open Desert UI. Use the sidebar or **Tab** to switch
pages. Drag the title bar to move the menu. Click a number to type a
value, press **Enter** to apply it or **Escape** to cancel. With no
editor open, **Escape** closes the menu.

| Key | Action | INI setting |
| --- | --- | --- |
| Insert | Open or close the menu | `KeyMenu` |
| F9 | Pick up the nearest eligible target once | `KeyGather` |
| F10 | Toggle automatic gathering for this session | `KeyToggle` |
| F11 | List nearby targets in the log | `KeyScan` |
| F7 | Start or stop recording game events for debugging | `KeyRecord` |

Rebind keys on **Settings**. The menu saves settings to `DesertTooling.ini`
in `bin64`. You can edit it by hand too. Harvest and Dispatch check for
changes every second. **Theme** changes the accent colour immediately.
Restart the game for other Overlay changes, including the menu key.
`Scale=0` follows Windows display scaling. `FontSize=20` gives the default
panel size. Desert UI uses embedded fonts and ignores old `Font=` lines.

## Nearby NPCs (experimental)

Press **Insert** and open **Nearby NPCs**. The list includes people,
pets and special mounts with Trust enabled. It shows four per page,
nearest first. The search starts at 8 metres. Adjust **Radius** from
1 to 25 metres for this session. The search includes positions up to
3 metres above or below you and can reach through walls. Use distance
and the ID beside a name to tell two guards or two dogs apart.

The **Trust** label shows the current value. A new relationship starts
at zero. Move a slider to propose a change. **Reset** discards the draft
and **Apply** requests one change from the game. Check the resulting score
before making another change. The usual range is −100 to 100. Some NPCs
have a floor of zero. The game can limit changes, and a quest may check
a separate condition.

Use a separate save for testing. **Trust changes can persist after you
remove the mod.** Lowering Trust may leave previous rewards in place.
Taking in a dog after raising Trust worked in game. Special mounts use
the same Trust editor but still lack in-game verification. Use the game's
usual interaction to take in a pet or claim a mount.
Harvest **DryRun** makes this page read only. Auto gather can stay off.
Trust scores are never written to the INI.

## Item Limits (experimental)

Open **Insert → Item Limits**, search by item name or ID, choose **Set limit**
and enter a whole number. Select **Apply**. **Saved limits only** shows all
your rules, including items you have none of. Enable **Auto gather** and the
corresponding categories under **Harvest**.

For example, with 99 Marigolds in your bag and a limit of 100, the next
automatic gather adds one even if your Foraging multiplier would give more.
It leaves later Marigolds alone until you use or move some. You can also set
a separate target of 50 Camel Crickets. Counts include every stack in the
configured bag. Lowering a limit never removes items.

- Set **0** to skip an item. Use **Remove limit** for unlimited gathering.
- Limits cover automatic gathering, live catches and **Ground items**.
  F9, picking up by hand, skinning and body searches can exceed a limit.
- A rock can yield several grades of stone. If any possible grade has
  reached its limit, auto gather leaves the rock alone.
- Normal bag space and ownership checks still apply. A dash in the bag
  column means the count is unavailable. Limited pickups wait for a valid
  reading. With limits saved, auto-loot leaves unidentified loose items
  on the ground. You can still pick them up by hand.

The plugin saves the rules in `bin64/DesertTooling.limits` when you apply
an edit. They apply across saves. To reset just these rules, close the game
and move that file out of `bin64`.

### Why did auto-loot skip a stack when I'm below my limit?

The game picks up a loose stack in one piece. Auto-loot leaves it on
the ground if **the whole stack would put you over your limit**. If you
have 23 Peonies and your limit is 25, a stack of two fits. A stack of
three stays intact so you don't lose the extra flower.

You can pick up the stack by hand or raise the limit to fit it. Gathering
from a plant can still give you exactly the two Peonies you need. On fresh
loose items, auto-loot can reduce the **Ground item yield** bonus to fit.
Items you drop from your bag never get that bonus.

## Harvest

**To gather automatically**, turn on **Auto gather** and select categories.
The default range is 6 metres. The presets change Foraging, Logging, Mining
and Ore, and turn on loose item pickup. They leave the other categories
and amounts alone. Even **Plants only** can pick up loose items.

**To change yields only**, leave Harvest enabled and Auto gather off.
Choose a multiplier from 1× to 100×.
For example, `Foraging=3` triples supported plant yields even when you
pick them by hand. Set a multiplier back to 1 for the original amount.
After the settings reload, the new rate applies to the next gather.

| Source | Setting |
| --- | --- |
| Plants, crops, Freshwater Clams, Tumbleweed and water from wells | `Foraging`. Use wells by hand. |
| Firewood, rocks and ore deposits | `Logging`, `Mining` and `Ore` respectively |
| Fresh loose food, herbs and materials | `GroundItems`, capped at one normal stack. Excludes gear, currency, quest items and items with an inventory ID. |
| Hand catches | `Bugs`, `Fish` and `Critters` |
| Skinning and searching bodies | `Hunting`, including manual looting |
| Placed coins and silver bars | `Money` |
| Opening items or smashing objects | `Pouches` or `Breakables`. Both Harvest and Dispatch must be enabled. |

With a full bag, F9 and automatic gathering skip targets unless every
possible yield from a gathering node fits an existing stack. Loose items,
creatures and bodies need a free slot. After three unanswered attempts,
the plugin skips that target for 30 seconds and keeps looking for others.

To reduce on-screen pickup messages, raise `LootLogMinTier`. At 6, only
enabled exceptions for money and quest items remain. Hidden items still
reach your bag.

## Dispatch

| Setting | Effect |
| --- | --- |
| `Speed` | Divide the duration by 1–100. A 16-hour mission takes 4 hours at 4×. The minimum is six in-game minutes. |
| `MaterialReduction` | Take 0–99% off food, timber, stone and weapons. Remaining costs round up. Camp Funds stay the same. |
| `NoSkillRequirement` | Remove the required skill. Skilled workers keep their bonus. |
| `AnyOperatorCount` | Allow a single worker to start a mission. |
| `Rewards` | Multiply item amounts by 1–100 when the game pays out. |

Speed can affect missions already running. Repeating missions check workers
and skills again when they restart. If you restore those requirements,
assign a qualifying crew before the next run.

The plugin changes mission tables in memory. Removing it restores normal
rules on the next launch. Items already received stay in your inventory.
After a game update, check the `[banking]` log line before relying on
`AnyOperatorCount`. It reports whether the game can save a pending bonus
for sending extra workers.

## Troubleshooting

- **No menu.** Check for a new `Desert Tooling … loaded` line in
  `bin64\DesertTooling.log`. Check the loader, then `Enabled=1` and
  `KeyMenu` under `[Overlay]`. To isolate a graphics issue, set
  `Enabled=0` under `[Overlay]` and restart.
- **No pickups.** Check Harvest is enabled, press F11 near a target,
  and check the log for a full bag or a skipped target. Try F9.
- **Amounts unchanged.** Check the item source or mission setting and turn off
  `DryRun` on **Debug**. Harvest preview covers yields, including pouches
  and breakables. Automatic pickups still run. Dispatch preview covers
  missions and rewards. Preview can leave earlier edits in memory.
  To restore normal amounts, turn preview off and reset the multipliers.
- **After a game update.** Check for a compatible release. If a feature
  stops working, include the Steam build, the latest session from
  `DesertTooling.log` and what you tried in your report. For a pickup
  problem, enable `LogReceived` and compare the log with the change in your bag.

To reset all settings, close the game and move the INI and
`DesertTooling.limits` out of `bin64`.
To uninstall, disable the mod in DMM or remove `DesertTooling.asi`.

## Credits

Desert Tooling uses the MIT license. Desert UI renders through our DX12
fork of [hudhook](https://github.com/veeenu/hudhook) and uses
[MinHook](https://github.com/TsudaKageyu/minhook). The menu embeds
Karla and Cormorant Garamond. The release ZIP includes both font licences
and the graphics library notices.
