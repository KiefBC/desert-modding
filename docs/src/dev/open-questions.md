# Open questions

These checks need observations from a loaded save. Record the Steam build,
settings and actual inventory change alongside the relevant log lines.

## Pickup coverage

- **Loose items.** [Oversized stacks](current-state.md#item-limits) were
  skipped in game. With Ground item yield at 10× and room for three more,
  check that a discarded stack of two adds two and a fresh single item
  adds three. Reset the bag count between tests. Verify that an unrelated
  drop beside a skipped stack still gets picked up. Compare `[limits]`,
  `[ground]` and `[recv]` with the bag. The original inventory ID determines
  whether the [multiplier](looter.md#ground-item-yield) applies.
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
