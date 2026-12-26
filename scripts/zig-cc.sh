#!/bin/sh
# C compiler and linker of a Linux release. zig brings the headers and the symbol lists of an old
# glibc, so the program also starts where glibc is older than on the machine that builds it.
for arg do
  shift
  case "$arg" in
    # zig names its target itself and does not know the names of Rust.
    --target=* | -m64) ;;
    # A fix for one old ARM processor, which the linker of zig does not have.
    -Wl,--fix-cortex-a53-843419) ;;
    -lgcc_s) set -- "$@" -lunwind ;;
    *) set -- "$@" "$arg" ;;
  esac
done
exec zig cc -target "$FLECTEN_ZIG_TARGET" "$@"
