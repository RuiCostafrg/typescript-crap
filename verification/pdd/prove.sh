#!/usr/bin/env bash
# Run from the repository root with pdd-kit 0.0.14 and its Verus tools installed.
set -euo pipefail

[[ "$(pdd-kit --version)" == "pdd-kit 0.0.14" ]]
env_lines=$(pdd-kit tool env)
eval "$env_lines"
[[ "$(command -v verus)" == "${PATH%%:*}/verus" ]]
tools=${PDD_KIT_TOOLS_HOME:-"$HOME/.pdd-kit/tools"}
export RUSTUP_HOME="$tools/rust/1.100.0/rustup"
export RUSTUP_TOOLCHAIN="1.100.0-$(uname -m)-unknown-linux-gnu"
export RUSTUP_AUTO_INSTALL=0
export PATH="$tools/rust/1.100.0/bin:$PATH"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
python3 verification/pdd/assemble.py > "$work/gate.rs"
verus --compile -C linker=/usr/bin/gcc "$work/gate.rs" -o "$work/replay" | tee "$work/results"
grep -Eq '^verification results:: 4 verified, 0 errors' "$work/results"
"$work/replay"
