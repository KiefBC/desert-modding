//! Read-only evidence for builds without game RTTI. Shared with the offline
//! retarget report. Inputs are image-relative offsets of *unique* matches.
//! IDs are operands of the game's own builders and can change between builds.

pub const SIGNATURES: &[(&str, &str)] = &[
    // The loose-item handler appends a 0x38-byte grant row and calls
    // the deep copy helper before testing the ORIGINAL instance UID.
    ("ground_copy", "8B 8D 38 01 00 00 FF C9 48 6B C9 38 48 03 8D 30 01 00 00 48 8B BD C8 03 00 00 48 8B 17 E8 ?? ?? ?? ?? 48 8B 07 48 83 38 FF 0F 84 37 01 00 00"),
    ("instance_fields", "48 8B 02 48 89 01 0F B7 42 08 66 89 41 08 0F B7 42 0A 66 89 41 0A 48 8B 42 10 48 89 41 10"),
    // The logout diagnostic and the player getter must use the same client.
    ("client_logout", "48 8D 15 ?? ?? ?? ?? 48 8D 0D ?? ?? ?? ?? E8 ?? ?? ?? ?? 90 48 8D 0D ?? ?? ?? ?? E8 ?? ?? ?? ?? 48 8D 4C 24 50 E8 ?? ?? ?? ?? 90 8B 05 ?? ?? ?? ?? 89 44 24 6C 48 8B 05 ?? ?? ?? ?? 48 8B 48 30 48 8B 81 F0 00 00 00"),
    ("client_player", "48 8B 0D ?? ?? ?? ?? 48 8B 49 30 E8 ?? ?? ?? ?? 90 40 38 74 24 38 74 20 48 8B 43 08 8B 48 60 89 4C 24 60"),
    // The container's hash probe reads values at +A0 and checks slot+4.
    ("actor_lookup", "45 39 44 D3 08 75 16 41 8B 4C D3 0C 49 8B 82 A0 00 00 00 4C 8B 0C C8 45 39 41 04 74 0E FF C2 3B D3 72 DD"),
    // Type 7 -> sub+30 -> index +48 -> gimmickinfo. Character species
    // and control are read through sub+20 and sub+40 in the catch handler.
    ("gimmick_component", "48 8B 81 88 00 00 00 80 78 01 07 75 4B 48 8B 41 68 48 8B 50 30 0F B7 52 48 48 8B 0D ?? ?? ?? ?? E8 ?? ?? ?? ?? 48 8B 0D ?? ?? ?? ?? 48 85 C0 48 0F 45 C8 48 8B 03"),
    ("character_components", "48 8B 56 68 48 8B 42 20 0F B7 48 30 66 89 4D B0 48 8B 42 40 48 8B 48 40 8B 41 08 89 45 B4 8B 41 0C 89 45 B8 0F B6 41 10 88 45 BC"),
    // Match the payload stores, including the target eid, and the lookup
    // and allocation instructions. Only the ID and displacements float.
    ("pickup_builder", "41 BC ?? ?? 00 00 66 44 89 65 AF C6 45 B1 FF 44 88 7D B2 48 8B 43 08 8B 48 60 89 4D B3 66 C7 45 B7 01 01 C6 45 B9 00 B8 FF 00 00 00 66 89 45 BA E8 ?? ?? ?? ?? 41 8B D4 44 8B 05 ?? ?? ?? ?? E8 ?? ?? ?? ?? 4C 8B E8 48 8B 05 ?? ?? ?? ?? 48 89 45 5F 41 BC 0D 00 00 00 41 8B D4 E8 ?? ?? ?? ??"),
    ("catch_builder", "BF ?? ?? 00 00 66 89 BC 24 98 00 00 00 C6 84 24 9A 00 00 00 FF 41 8B 41 60 89 84 24 9B 00 00 00 4C 8B B4 24 A0 00 00 00 41 0F B6 06 88 84 24 9F 00 00 00 E8 ?? ?? ?? ?? 8B D7 44 8B 05 ?? ?? ?? ?? E8 ?? ?? ?? ?? 48 8B F8 4C 8B 25 ?? ?? ?? ?? BA 08 00 00 00 E8 ?? ?? ?? ??"),
    ("skin_builder", "BD ?? ?? 00 00 66 89 6C 24 30 C6 44 24 32 FF 8B 46 60 89 44 24 33 E8 ?? ?? ?? ?? 44 8B 05 ?? ?? ?? ?? 8B D5 E8 ?? ?? ?? ?? 4C 8B 35 ?? ?? ?? ?? 41 BC 07 00 00 00 41 8B D4 48 8B E8 E8 ?? ?? ?? ??"),
    ("trust_builder", "BE 19 08 00 00 66 89 75 9F C6 45 A1 FF 44 89 6D A2 41 8B 46 60 89 45 A6 4C 89 65 AA C6 45 B2 06 E8 ?? ?? ?? ?? 8B D6 44 8B 05 ?? ?? ?? ?? E8 ?? ?? ?? ?? 48 8B F0 4C 8B 3D ?? ?? ?? ?? BA 14 00 00 00 E8 ?? ?? ?? ??"),
];

fn rel(img: &[u8], ins: usize, len: usize) -> Option<usize> {
    let end = ins.checked_add(len)?;
    let disp = i32::from_le_bytes(img.get(end.checked_sub(4)?..end)?.try_into().ok()?);
    let target = end.checked_add_signed(disp as isize)?;
    (target < img.len()).then_some(target)
}

pub fn client_slot(img: &[u8], hit: impl Fn(&str) -> Option<usize>) -> Option<usize> {
    let logout = hit("client_logout")?;
    let player = hit("client_player")?;
    let transform = hit("get_pos")?.checked_add(13)?;
    if !img.get(transform..)?.starts_with(&[0xa0, 1, 0, 0]) {
        return None;
    }
    let label = rel(img, logout, 7)?;
    let slot = rel(img, player, 7)?;
    let getter = rel(img, player.checked_add(11)?, 5)?;
    // mov rdi,[rcx+50], test rdi,rdi, followed by the actor retain call.
    let field = img.get(getter.checked_add(0x1a)?..)?;
    (img.get(label..)?
        .starts_with(b"ClientActorManager::onLogoutActor_Detail\0")
        && field.starts_with(&[
            0x48, 0x8b, 0x79, 0x50, 0x48, 0x85, 0xff, 0x74, 0x1f, 0xba, 4, 0, 0, 0, 0x41, 0xb8,
            0x10, 0, 0, 0,
        ])
        && slot.is_multiple_of(8)
        && rel(img, logout.checked_add(0x35)?, 7)? == slot)
        .then_some(slot)
}

pub fn components(img: &[u8], hit: impl Fn(&str) -> Option<usize>, gimmick_slot: usize) -> bool {
    hit("actor_lookup").is_some()
        && hit("character_components").is_some()
        && hit("gimmick_component")
            .and_then(|p| p.checked_add(25))
            .and_then(|p| rel(img, p, 7))
            == Some(gimmick_slot)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct EventIds {
    pub pickup: Option<u16>,
    pub catch: Option<u16>,
    pub skin: Option<u16>,
    pub trust: Option<u16>,
}

/// Cross-check each builder against the separately matched queue site. The
/// offsets identify the ID, prepare, mask, lookup, queue, allocate and send
/// instructions in that order. A missing optional builder affects only its mode.
pub fn event_ids(img: &[u8], hit: impl Fn(&str) -> Option<usize>, queue: usize) -> EventIds {
    let builder =
        |name, [id, prepare, mask, lookup, slot, alloc, send]: [usize; 7]| -> Option<u16> {
            let start = hit(name)?;
            let at = |off| start.checked_add(off);
            let id = u16::from_le_bytes(img.get(at(id)?..)?.get(..2)?.try_into().ok()?);
            (matches!(id, 1..=0x1fff)
                && rel(img, at(prepare)?, 5)? == rel(img, queue, 5)?
                && rel(img, at(mask)?, 7)? == rel(img, queue.checked_add(5)?, 7)?
                && rel(img, at(lookup)?, 5)? == rel(img, queue.checked_add(0x11)?, 5)?
                && rel(img, at(slot)?, 7)? == rel(img, queue.checked_add(0x16)?, 7)?
                && rel(img, at(alloc)?, 5)? == hit("alloc_event")?
                && img.get(at(send)?) == Some(&0xe8)
                && rel(img, at(send)?, 5)? == hit("enqueue")?)
            .then_some(id)
        };
    let pickup = builder("pickup_builder", [2, 0x30, 0x38, 0x3f, 0x47, 0x5b, 0xea]);
    // The inline alternative must call the same catch handler whose
    // species/control reads identified the character component layout.
    let catch = builder("catch_builder", [1, 0x33, 0x3a, 0x41, 0x49, 0x55, 0x206]).filter(|_| {
        let Some(call) = hit("catch_builder").and_then(|p| p.checked_add(0xa5)) else {
            return false;
        };
        img.get(call) == Some(&0xe8)
            && rel(img, call, 5)
                .and_then(|p| p.checked_add(0x592))
                .is_some_and(|p| Some(p) == hit("character_components"))
    });
    let skin = builder("skin_builder", [1, 0x16, 0x1b, 0x24, 0x29, 0x3c, 0x9c]).filter(|_| {
        hit("skin_builder")
            .and_then(|p| p.checked_add(0xcf))
            .and_then(|p| img.get(p..))
            .is_some_and(|tail| {
                // Its inline fallback reads the dead-drop component.
                tail.starts_with(&[0x48, 0x8b, 0x46, 0x68, 0x48, 0x8b, 0x88, 0xc8, 0, 0, 0])
            })
    });
    if (pickup.is_some() && (pickup == catch || pickup == skin))
        || (catch.is_some() && catch == skin)
    {
        return EventIds::default();
    }
    let trust = builder("trust_builder", [1, 0x20, 0x27, 0x2e, 0x36, 0x42, 0x9f]).filter(|id| {
        // The zero at payload+3 comes from r13d. The inline fallback
        // calls the same Trust processor as the queued event handler.
        *id == 0x819 && ![pickup, catch, skin].contains(&Some(*id))
            && hit("trust_builder") == Some(0x2f26552)
            && img.get(0x2f263b7..0x2f263ba) == Some(&[0x45, 0x33, 0xed])
            && img.get(0x2f26686) == Some(&0xe8)
            && rel(img, 0x2f26686, 5) == Some(0x2c7e2a0)
            // The consumer must still read target +7, reason +19 and delta +11.
            && img.get(0xe654c54..0xe654c5f) == Some(&[0x49, 0x8b, 0x58, 0x18, 0x4d, 0x8b, 0x30, 0x44, 0x8b, 0x43, 7])
            && img.get(0xe654d31..0xe654d3d) == Some(&[0x0f, 0xb6, 0x43, 0x13, 0x88, 0x44, 0x24, 0x30, 0x48, 0x8b, 0x43, 0x0b])
            && img.get(0xe654d58) == Some(&0xe8)
            && rel(img, 0xe654d58, 5) == Some(0x2c7e2a0)
    });
    EventIds { pickup, catch, skin, trust }
}

/// The item notification reads the item index from grant+8. Follow the
/// handler's call to ItemLogData and check that it copies the same grant's
/// 64-bit quantity at +0x10. A layout change disables only this reader.
pub fn item_notice_layout(img: &[u8], handler: usize) -> bool {
    let Some(body) = img.get(handler..) else { return false };
    let has = |code: &[u8], offset, bytes: &[u8]| code.get(offset..).is_some_and(|s: &[u8]| s.starts_with(bytes));
    let Some(call) = handler.checked_add(0x648) else { return false };
    let Some(ctor) = rel(img, call, 5).and_then(|p| img.get(p..)) else { return false };
    has(body, 0x29, &[0x4c, 0x8b, 0xea]) // r13 = grant
        && has(body, 0xe1, &[0x41, 0x0f, 0xb7, 0x55, 8])
        && has(body, 0x642, &[0x49, 0x8b, 0xd5, 0x48, 0x8b, 0xce, 0xe8])
        && has(ctor, 0x22, &[0x48, 0x8b, 0xf2, 0x4c, 0x8b, 0xf1]) // rsi = grant
        && has(ctor, 0x6f, &[0x48, 0x8b, 0x46, 0x10, 0x49, 0x89, 0x86, 0xe0, 0, 0, 0])
}

/// Four whole instructions after the last initialisation call. The replay
/// zeros edx, clears a local, then sets cl from bl before the next compare.
pub const GROUND_REPLAY: [u8; 12] = [
    0x33, 0xd2, 0x48, 0x89, 0x55, 0xd0, 0x80, 0xfb, 0x17, 0x0f, 0x95, 0xc1,
];

/// Resolve only within the verified fresh-item branch. Check the local
/// vector initialiser, UID split, grant arguments and replay boundary as
/// one layout. The offline EXE test also follows the out-of-line copy call.
pub fn ground_site(img: &[u8], hit: impl Fn(&str) -> Option<usize>) -> Option<usize> {
    let copy = hit("ground_copy")?;
    hit("instance_fields")?;
    let body = img.get(copy.checked_sub(0xde)?..)?; // lea rax,[rbp+140]
    let has = |at, bytes: &[u8]| body.get(at..).is_some_and(|b: &[u8]| b.starts_with(bytes));
    let site = 0x344;
    (has(0, &[0x48, 0x8d, 0x85, 0x40, 1, 0, 0, 0x48, 0x89, 0x85, 0x30, 1, 0, 0,
              0x33, 0xff, 0x89, 0xbd, 0x38, 1, 0, 0, 0xc7, 0x85, 0x3c, 1, 0, 0, 2, 0, 0, 0])
        && has(0x228, &[0xbf, 9, 0, 0, 0]) // assigned UID -> source 9
        && has(0x242, &[0xeb, 9, 0xbf, 0x20, 0, 0, 0, 0x0f, 0xb6, 0x5d, 0x80])
        && has(site - 8, &[0x48, 0x8d, 0x45, 0xd8, 0x48, 0x89, 0x45, 0xc8])
        && has(site, &GROUND_REPLAY)
        && has(site + GROUND_REPLAY.len(), &[0x38, 0x55, 0x40, 0x0f, 0x84])
        && has(site + 0x29, &[0x48, 0x8b, 0x85, 0x30, 1, 0, 0, 0x48, 0x89, 0x45, 0xd8,
                              0x8b, 0x85, 0x38, 1, 0, 0, 0x89, 0x45, 0xe0])
        && has(site + 0x79, &[0x66, 0x89, 0x7c, 0x24, 0x58])) // source = di
        .then_some(copy.checked_add(site - 0xde)?)
}

/// Build 27471360. The shared item_basic_* record is only the carrier.
/// The caller moves the actual item from component+0xc0 to a local owner,
/// then passes &owner in r9 to the handler that makes the inventory copy.
/// Check this separately so a changed reader never disables ordinary yield.
pub fn ground_stack_layout(img: &[u8], hit: impl Fn(&str) -> Option<usize>) -> bool {
    let Some(base) = hit("ground_copy").and_then(|p| p.checked_sub(0xaaa)) else { return false };
    let Some(body) = img.get(base..) else { return false };
    let has = |at, bytes: &[u8]| body.get(at..).is_some_and(|b: &[u8]| b.starts_with(bytes));
    hit("gimmick_component").is_some() && hit("instance_fields").is_some()
        && has(0x2c, &[0x48, 0x8b, 0xf9, 0x4c, 0x8b, 0x71, 8]) // component and actor
        && has(0xc3, &[0x48, 0x8d, 0xb7, 0xc0, 0, 0, 0, 0x48, 0x83, 0x3e, 0, 0x0f, 0x84])
        && has(0x22e, &[0x48, 0x8b, 6, 0x48, 0x89, 0x45, 0xcf, 0x48, 0xc7, 6, 0, 0, 0, 0])
        && has(0x2b4, &[0x4c, 0x8d, 0x4d, 0xcf, 0x4d, 0x8b, 0xc5, 0x48, 0x8d, 0x55, 0xcb,
            0x48, 0x8b, 0x4d, 0x47, 0xe8])
        && rel(body, 0x2c3, 5) == Some(0x500)
        && has(0x505, &[0x4c, 0x89, 0x4c, 0x24, 0x20, 0x48, 0x89, 0x4c, 0x24, 8])
        && has(0x529, &[0x4d, 0x8b, 0xe9]) // r13 = owner
        && has(0x53c, &[0x4c, 0x8b, 0x71, 8, 0x4c, 0x89, 0x75, 0x28]) // grant actor
        && has(0x831, &[0x49, 0x8b, 0x5d, 0, 0x48, 0x85, 0xdb, 0x0f, 0x84])
        && has(0x83e, &[0x0f, 0xb7, 0x5b, 8]) // item index from original
}

/// Copy a separate argument into a local, after the gathering roll and
/// before the inventory transaction. All four instructions are independent
/// of the instruction pointer. The next instruction overwrites eax.
pub const GATHER_REPLAY: [u8; 14] = [
    0x48, 0x8b, 0x45, 0, 0x48, 0x89, 0x45, 0xd8, 0x8b, 0x45, 8, 0x89, 0x45, 0xe0,
];

/// Build 27471360. The shared pickup handler has separate loose-item and
/// gathering branches. Follow the latter's call through the 0x38-byte
/// transaction row validator to the item index and signed 64-bit count.
pub fn gather_grant_site(img: &[u8], hit: impl Fn(&str) -> Option<usize>) -> Option<usize> {
    let site = hit("ground_copy")?.checked_add(0xfdb)?;
    let base = site.checked_sub(0x157b)?;
    let has = |at, bytes: &[u8]| img.get(at..).is_some_and(|b: &[u8]| b.starts_with(bytes));
    let roll = rel(img, site - 0x2df, 5)?;
    let build = rel(img, roll + 0x51c, 5)?;
    let ctor = rel(img, build + 0x42d, 5)?;
    let grant = rel(img, site + 0x47, 5)?;
    let validate = rel(img, grant + 0x11e, 5)?;
    (has(base, &[0x48, 0x89, 0x4c, 0x24, 8, 0x55])
        && has(base + 0x10, &[0x48, 0x8d, 0xac, 0x24, 0x90, 0xfc, 0xff, 0xff])
        && has(site - 0x1549, &[0x4c, 0x8b, 0x71, 8, 0x4c, 0x89, 0x75, 0x28]) // component -> actor
        && has(site - 0x42b, &[0x48, 0x8d, 0x85, 0xf0, 0, 0, 0, 0x48, 0x89, 0x85, 0xe0, 0, 0, 0,
            0x45, 0x33, 0xed, 0x44, 0x89, 0xad, 0xe8, 0, 0, 0, 0xb8, 1, 0, 0, 0, 0x89, 0x85, 0xec, 0, 0, 0])
        && has(site - 0x343, &[0x0f, 0xb7, 0x57, 0x48]) // gimmick record index
        && has(site - 0x2ea, &[0x4c, 0x8b, 0x4f, 8, 0x4d, 0x8b, 0xc4, 0x48, 0x8d, 0x55, 0x84, 0xe8])
        && has(site - 0x14, &[0x48, 0x8b, 0xbd, 0xb0, 3, 0, 0, 0x83, 0xbd, 0xe8, 0, 0, 0, 0, 0x0f, 0x84])
        && has(site, &GATHER_REPLAY)
        && has(site + GATHER_REPLAY.len(), &[0x0f, 0xb6, 0x85, 0xe8, 3, 0, 0])
        && has(site + 0x2d, &[0x48, 0x8d, 0x85, 0xe0, 0, 0, 0, 0x48, 0x89, 0x44, 0x24, 0x20,
            0x4d, 0x8b, 0xcc, 0x4c, 0x8b, 0x45, 0xa0, 0x48, 0x8d, 0x55, 0x84, 0x48, 0x8b, 0xcf, 0xe8])
        && has(roll + 0x51c, &[0xe8])
        && has(build + 0x99, &[0x48, 0x8b, 0x46, 0x40, 0x48, 0x2b, 0x46, 0x38]) // max - min
        && has(build + 0x42d, &[0xe8])
        && has(ctor + 0x25, &[0x48, 0xc7, 1, 0xff, 0xff, 0xff, 0xff, 0x0f, 0xb7, 2, 0x66, 0x89, 0x41, 8,
            0x4c, 0x89, 0x41, 0x10]) // unassigned UID, item index, quantity
        && has(grant + 0x59, &[0x49, 0x8b, 8, 0x48, 0x6b, 0xd0, 0x38])
        && has(grant + 0x11e, &[0xe8])
        && has(grant + 0x89c, &[0x66, 0xc7, 0x44, 0x24, 0x58, 0x1c, 0]) // gather notification source
        && has(validate + 0x56, &[0x48, 0x8b, 0x57, 0x30, 0x48, 0x85, 0xd2])
        && has(validate + 0x76, &[0x66, 0x44, 0x39, 0x72, 8, 0x0f, 0x84])
        && has(validate + 0x81, &[0x4c, 0x39, 0x6a, 0x10]))
        .then_some(site)
}

/// The reader and the bounds are specific to Steam 27471360. Verify the
/// getter, its map probe and both identity paths before reading live data.
pub fn trust_layout(img: &[u8], character_slot: usize) -> bool {
    let has = |at: usize, bytes: &[u8]| img.get(at..).is_some_and(|s| s.starts_with(bytes));
    has(0x1a70322, &[0x48, 0x8b, 0x41, 0x68, 0x48, 0x8b, 0xb8, 0x40, 1, 0, 0, 0x48, 0x8b, 0x42, 0x68,
                     0x4c, 0x8b, 0x40, 0x20, 0x41, 0x0f, 0xb7, 0x50, 0x30])
        && rel(img, 0x1a7033a, 7) == Some(character_slot)
        && rel(img, 0x21a7f79, 7) == Some(character_slot)
        && has(0x1a70356, &[0x38, 0x59, 0x2f, 0x74])
        && has(0x1a7037e, &[0xe8, 0xdd, 0x7b, 0x73, 0, 0x48, 0x85, 0xc0, 0x74, 4, 0x48, 0x8b, 0x58, 8])
        && has(0x21a7f9e, &[0x83, 0x7b, 0x1c, 0, 0x74, 0x4d, 0x8b, 0x4b, 0x18, 0x85, 0xc9, 0x74, 0x46,
                             0x45, 0x8b, 9, 0x33, 0xd2, 0x41, 0x8b, 0xc1, 0xf7, 0xf1, 0x44, 0x8b, 0xd2,
                             0x33, 0xd2, 0x49, 0xc1, 0xe2, 8, 0x4c, 3, 0x53, 0x28, 0x45, 0x8b, 0x1a])
        && has(0x21a7fd0, &[0x45, 0x39, 0x4c, 0xd2, 8, 0x75, 0x13, 0x41, 0x8b, 0x4c, 0xd2, 0x0c,
                             0x48, 0x8b, 0x43, 0x30, 0x4c, 0x8b, 4, 0xc8, 0x45, 0x39, 0x48, 4])
        && has(0x21a8028, &[0x80, 0x79, 0x44, 0, 0x74, 0x13, 0x48, 0x8b, 3])
        && has(0x21a8041, &[0x48, 0x8b, 0x0b, 0x8b, 0x53, 8, 0x8b, 0x47, 0x60, 0x4c, 0x6b, 0xc2, 0x78,
                             0x4c, 3, 0xc1, 0x49, 0x3b, 0xc8, 0x74, 0x9b, 0x39, 0x41, 0x60])
        && has(0x1ee8cf, &[0xc7, 5, 0x5f, 0x44, 0xe3, 6, 0x9c, 0xff, 0xff, 0xff])
        && has(0x1ee9cf, &[0x48, 0x89, 0x1d, 0xb2, 0x43, 0xe3, 6])
        && has(0x1eeabf, &[0xc7, 5, 0x0f, 0x43, 0xe3, 6, 0x64, 0, 0, 0])
        // Signed clamps and the protected-record floor.
        && rel(img, 0xc31903e, 7) == Some(0x7022dd8)
        && has(0xc31904a, &[0x44, 0x38, 0x73, 4, 0x74, 0x0c])
        && rel(img, 0xc319050, 7) == Some(0x7022d88)
        && rel(img, 0xc31905c, 7) == Some(0x7022d38)
}
