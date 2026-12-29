# Pickups and item notifications

Start in `crates/desert-harvest/src/looter/`. F9 and automatic gathering
both call `Gatherer::pickup` in `autogather.rs`.

| Change | Files |
| --- | --- |
| World, actor and table reads | `game.rs`, `game/pickup.rs`, `actors.rs`, `tables.rs` |
| Target categories and priority | `classification.rs`, `selection.rs` |
| Attempts, acknowledgements and retries | `tracking.rs` |
| Bag space | `autogather/inventory.rs`, `desert-core/src/inventory.rs` |
| Game events | `native.rs`, `events.rs`, `payload.rs` |
| Item notifications and HUD filtering | `notices.rs`, `itemlog.rs`, `logfilter.rs` |

## From selection to pickup

1. The Harvest worker waits 20 seconds before looking for the world.
   It can use a unique actor-manager type or a validated client slot.
   Coordinates and surveys can work even when pickup checks fail.
2. Selection checks range and category, then reads candidates nearest
   first. Nodes without prompts use their normal category. A matching
   node with a prompt within 10 cm takes priority even during cooldown.
   Wells are excluded. Container labels in F11 surveys are informational.
3. The worker checks the bag and queues one request. With a full bag,
   only a gathering node can qualify. Every declared output must fit an
   existing stack. A learned quantity can increase the required space.
4. The game-thread callback rechecks the world, actor, ownership where
   applicable, and inventory. It builds and sends the event on that thread
   because the game's allocator and queue depend on thread-local state.
5. Only a successful send counts as an attempt. Three unsuccessful attempts
   pause that target for 30 seconds. Unknown ownership also causes a pause.
   Confirmed ownership blocks the actor until it leaves or is replaced.
   Changing worlds discards pending requests and old replies.

## Item limits

`desert-core/src/limit_items` maps stable gimmick and character keys to
inventory item keys. Run `just gen-item-limits` to regenerate the catalogue
with the local English item names. `just verify` checks the mappings from
the extracted tables even when those names are unavailable.

`looter/item_limits.rs` filters the nearest eligible candidates in order.
It sums stacks in the configured bag once per search when a limit applies.
The menu has a separate, short-lived copy. The sweep rejects a changed rule
or bag before sending. Only automatic requests for limited items carry
allowances. F9, skinning and body searches bypass them.

On Steam build 27471360, the gathering branch rolls the rewards before
passing them to the inventory transaction with source `0x1C`. The hook at
`+0x2F07555` checks the actor, component, record and fresh item rows and
reduces each applicable quantity in that transaction. The catch hook caps
its count after the species multiplier. A pending request matches by entity
ID and record row. Another limited pickup waits for the bag to reflect
the grant or for the two-second receipt window to expire. The worker
discards pending allowances on a world change. Capped requests never
teach the yield cache a smaller amount.

Run `just replay` to exercise a split stack, the last unit of a large roll,
a catch, a dropped stack, mixed stone grades and F9. For a live test, set a flower and a bug
to one above their bag counts with multipliers greater than one. Compare
the `[limits]` log lines against the bag after each pickup, then spend one
and confirm collection resumes. Check that F9 still gives the normal yield.

## Ground item yield

The same `item_basic_*` carrier can hold many different items. On build
27471360, the pickup caller moves the item at gimmick component `+0xC0`
into a local owner and passes it to the grant handler. With any saved
limits, the worker reads the original UID, item index and count before
pickup and resolves the index to the bag's stable item key. The sweep
rechecks the contents before sending. An unknown stack is skipped. A
stack larger than the remaining allowance is also skipped because the
game takes the entire object. The worker can still select a farther item.

`ground/live.rs` checks the original item's inventory ID and the temporary
grant copy. It scales only the copy, so a failed pickup can retry from
the original amount. A matching automated request can reduce the bonus
to its remaining allowance. At 1× and on discards the original count
still counts toward the pending grant. `ground.rs` excludes quest items and caps eligible
items at 50 or 100. `just gen-quest-items` generates both the quest list
and `ground_items.rs`.

`hunting.rs` scales the rolled loot from skinning and searching before the
game grants it. Editing shared reward tables here could also affect chests
and missions. Hand catches use the [catch hook](gatherer.md#catches).

## Receipts and the item log

The HUD hook reads notifications before filtering messages. At startup
the plugin checks the notification layout and falls back to the named
event if necessary. The worker resolves item keys and logs receipts with
`LogReceived=1`. Filtering a message leaves the grant alone.

Learning requires a successful gather request and a matching notification
from source `0x1C` within two seconds. The item must be a declared output.
`DesertTooling.yields` caches observations. A mismatched cache header makes
the worker ignore the file. Confirm actual quantities against the bag.

Use `just test-native` for selection and tracking, then `just replay` for
the Windows pickup path. See [Build and test](build-and-test.md).
