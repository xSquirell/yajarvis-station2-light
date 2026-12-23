#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
target=aarch64-unknown-linux-musl
host="$(rustc -vV | sed -n 's/^host: //p')"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER="$(rustc --print sysroot)/lib/rustlib/$host/bin/rust-lld"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_RUNNER=qemu-aarch64
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
cargo fmt --check
cargo test --locked
cargo test --locked --target "$target" -- --test-threads=1
RUSTFLAGS="--remap-path-prefix=$CARGO_HOME=/cargo --remap-path-prefix=$PWD=/station2-light" \
    cargo build --locked --release --target "$target"
python3 package.py
if [[ "${1:-}" == "--github-runner" && "${GITHUB_ACTIONS:-}" == true ]]; then
    # Hosted Linux runners may have a virtual framebuffer. Keep all physical
    # devices outside the smoke test and run it as the unprivileged runner.
    sudo systemd-run --quiet --collect --wait --pipe \
        --property=PrivateDevices=yes --property=NoNewPrivileges=yes \
        --uid="$(id -u)" --gid="$(id -g)" --working-directory="$PWD" \
        /usr/bin/python3 smoke.py
else
    python3 smoke.py
fi
(cd dist && sha256sum --check SHA256SUMS.txt)
