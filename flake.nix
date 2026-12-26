{
  description = "Crimson Desert mods - desert-core + Desert Tooling, the single ASI plugin merging the looter, gatherer, overlay and dispatch subsystems (Rust, cross-compiled to Windows x64)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay.url = "github:oxalica/rust-overlay";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, rust-overlay, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs {
          inherit system;
          overlays = [ (import rust-overlay) ];
        };

        # Rust toolchain with the Windows GNU target added.
        toolchain = pkgs.rust-bin.stable.latest.default.override {
          extensions = [ "rust-src" "rust-analyzer" ];
          targets = [ "x86_64-pc-windows-gnu" ];
        };

        # mingw-w64 cross toolchain provides the linker: x86_64-w64-mingw32-gcc
        mingw = pkgs.pkgsCross.mingwW64;
        # Rust's windows-gnu target links -l:libpthread.a (winpthreads); the
        # Nix mingw cc does not put it on the search path by itself.
        pthreads = mingw.windows.pthreads;
      in
      {
        devShells.default = pkgs.mkShell {
          packages = [
            toolchain
            mingw.stdenv.cc

            # Binary-analysis tooling for reverse-engineering the game and the
            # reference mod, used BY HAND: strings, objdump, file. Nothing in
            # tools/ calls them any more - sigscan, xrefs and dis are Rust and
            # read the PE themselves - but they are what you reach for when a
            # question does not fit an existing tool. Ghidra itself is NOT here:
            # it runs on the Windows side and is driven through the GhidraMCP
            # server; see README.md.
            pkgs.binutils
            pkgs.file

            # Hand tools, not called by anything: jq for eyeballing a 230 KB
            # pack JSON without opening an editor, zip/unzip for looking inside
            # a release archive. The `dist` tool builds the zips itself now
            # through the zip crate, so nothing in the repo shells out to these.
            pkgs.jq
            pkgs.zip
            pkgs.unzip

            # The task runner (justfile at the workspace root) and the RustSec
            # advisory check behind `just audit`.
            pkgs.just
            pkgs.cargo-audit

            # Builds the documentation book in docs/ (`just docs`).
            pkgs.mdbook
          ];

          # minifb has a small C scaler. Keep the cross compiler out of host builds.
          CC_x86_64_unknown_linux_gnu = "cc";
          AR_x86_64_unknown_linux_gnu = "ar";
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [ pkgs.libx11 pkgs.libxcursor ];

          # Cargo uses this linker for the gnu target. Scoped to this shell, so
          # nothing is hardcoded to a machine-specific path.
          CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER =
            "${mingw.stdenv.cc}/bin/x86_64-w64-mingw32-gcc";

          # NOTE: this env var REPLACES target.<triple>.rustflags from
          # .cargo/config.toml, so every flag for the gnu target lives here.
          #   +crt-static  -> no mingw runtime DLL dependencies
          #   -L native    -> where libpthread.a lives
          CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS =
            "-C target-feature=+crt-static -L native=${pthreads}/lib";

          shellHook = ''
            echo "Crimson Desert mods workspace ready (run just from the repo root)."
            echo "  just            list the recipes"
            echo "  just build      release build of the plugin"
            echo "  just ci         clippy (no warnings) + tests on both targets + cargo audit"
            echo "  just install    copy the .asi file into the game's bin64"
            echo "  just docs       build the documentation book into target/book"
          '';
        };
      });
}
