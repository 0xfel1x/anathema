#!/bin/sh
# Build anxrun on a Mac (any arch): x86_64-apple-darwin with the system linker.
# .cargo/config.toml is for rift's linux cross build (ld64.lld + stub tbds);
# RUSTFLAGS and the linker env var override it here.
cd "$(dirname "$0")"
exec env RUSTFLAGS="-Cdebuginfo=1 -Clink-arg=-lobjc -Clink-arg=-Wl,-undefined,dynamic_lookup" CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER=cc \
  cargo build --release --target x86_64-apple-darwin "$@"
