# Open questions

These checks need observations from a loaded save. Record the Steam build,
settings and actual inventory change alongside the relevant log lines.

## Pickup coverage

- **Loose items.** Set Peony to 25 with Ground items and Foraging on.
  Drop a stack larger than 25 beside a plant. Check that the plant can
  refill the bag to 25 while the dropped stack stays in the world. Verify
  a fitting discard, a fresh pickup with a bonus and an unrelated drop.
  Compare `[limits]`, `[ground]` and `[recv]` with the bag. The original
  inventory ID determines whether the [multiplier](looter.md#ground-item-yield) applies.
- **Gathering records.** Confirm Tumbleweed uses Foraging in a live scene.
  Check `gimmick_wood_firewood_0001` at Logging 3×. It is in the generated
  table. `log_bamboo_1001` is still outside it. Verify the pickup source
  before expanding coverage to bamboo, trade goods or digging.
- **Fish and money.** Compare copper from cleaning fish at Hunting 1×
  and 10× with Money unchanged. Test a money buff separately on placed coins.
- **Item messages.** Raise `LootLogMinTier` and compare the HUD with the bag
  for ordinary items, money and quest items.

## Loading and performance

- Check for a record reloading after startup. Move a slider during reload
  and compare `[stat]` and `[live]` to verify that expired records are
  skipped and the next load picks up the setting.
- If startup slows down, time the drop-table callback on rows that no
  setting uses. Compare hook installation with the first record load.

## Deferred work

Chest opening needs a separate interaction path. Container labels in
surveys do not imply automatic pickup support. The `items` tool still
infers names from source records. A display-name table would need item
IDs matched to names shown in game.
