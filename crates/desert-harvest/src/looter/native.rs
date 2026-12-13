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
    EventIds {
        pickup,
        catch,
        skin,
    }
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
