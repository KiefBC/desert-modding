# Settings reference

The menu writes to `bin64/DesertTooling.ini`. Each key belongs to the
section above it. For example, disabling `[Overlay]` hides the menu while
Harvest and Dispatch keep running.

Use **Settings** to pick a hotkey or enter a single key name in the INI.
Names ignore case. Use F1–F24, A–Z, 0–9, NUM0–NUM9 or one of these names.

```text
NUMMULT NUMPLUS NUMMINUS NUMDOT NUMDIV
HOME END INSERT DELETE PAGEUP PAGEDOWN TAB SPACE BACKSPACE
SCROLLLOCK PAUSE MOUSE3 MOUSE4 MOUSE5
```

## Release defaults

This is the same file that ships in the zip. A new INI created by the
plugin uses the same defaults. Add `Font` by hand to override the default
font in the released menu.

```ini
{{#include ../../../crates/desert-tooling/DesertTooling.ini}}
```
