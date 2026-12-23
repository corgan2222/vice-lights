#!/bin/sh
# Makes demo/page, the page on GitHub where everybody can try the effects. Run from the project folder, in Git Bash.
# "demo.sh code" only builds the effects again: enough after a change to core/ or demo/src. The rest takes the
# renders of all.sh and a few minutes more. To look at the page: node tools/showcase/serve.mjs, then open port 8123.
set -e
PYTHON=${PYTHON:-python} OUT=target/showcase PAGE=demo/page
export OPENBLAS_NUM_THREADS=8 OMP_NUM_THREADS=8

# Rust's own library is built along, from the sources that come with "rustup component add rust-src": so no second
# toolchain has to be downloaded. RUSTC_BOOTSTRAP lets the stable compiler do that.
LIB=$(rustc --print sysroot)/lib/rustlib/src/rust/library/vendor
command -v cygpath >/dev/null && LIB=$(cygpath -m "$LIB")
cargo test --offline --manifest-path demo/Cargo.toml --target-dir target/wasm
# No places in the source: they would tell everybody the folders of this computer
(cd demo && RUSTC_BOOTSTRAP=1 RUSTFLAGS=-Zlocation-detail=none cargo build --offline --release --target wasm32-unknown-unknown -Z build-std=std,panic_abort \
  --target-dir ../target/wasm --config 'source.crates-io.replace-with="vendored"' --config "source.vendored.directory=\"$LIB\"")
WASM=target/wasm/wasm32-unknown-unknown/release/vice_lights_demo.wasm
if grep -qaiE 'users.{1,2}|/home/|\.cargo' $WASM; then echo "folders of this computer in $WASM"; exit 1; fi
cp $WASM $PAGE/effects.wasm
mkdir -p $PAGE/icons $PAGE/setup && cp docs/icons/*.svg $PAGE/icons/ && cp docs/media/connect-*.webp $PAGE/setup/  # logos/ holds small copies of docs/logos
[ "$1" = code ] && exit

for part in desk room pc clips sound; do "$PYTHON" tools/showcase/demo.py $OUT $PAGE $part; done
