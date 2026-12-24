# Ironside Full CI Quality Gate Commands

Run these gates before committing or releasing. All `clippy` commands enforce `-D warnings` and `--locked`.

## 1. Formatting & Host Clippy

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

## 2. Cross-Platform Conditional Compilation Clippy (Linux / Windows)

Platform-gated code (Linux/Win32 `Native View Island`, Windows named pipes, etc.) is not compiled on macOS and must be cross-checked:

```bash
cargo clippy --workspace --all-targets --locked --target x86_64-unknown-linux-gnu -- -D warnings
cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-msvc -- -D warnings
```

## 3. WebAssembly Gates (`wasm32-unknown-unknown` / `wasm32-wasip2`)

`wasm32-wasip2` unit tests require `wasmtime` CLI installed locally:

```bash
cargo clippy -p ironside-reactivity -p ironside-core -p ironside-kernel -p ironside-engine -p ironside-widget -p ironside-widget-macros -p ironside-protocol --target wasm32-unknown-unknown --locked -- -D warnings
cargo clippy -p ironside-reactivity -p ironside-core -p ironside-kernel -p ironside-engine -p ironside-widget -p ironside-widget-macros -p ironside-protocol --target wasm32-wasip2 --locked -- -D warnings
cargo clippy -p ironside-render-terminal --target wasm32-unknown-unknown --locked -- -D warnings
cargo clippy -p ironside-render-terminal --target wasm32-wasip2 --locked -- -D warnings
cargo clippy -p ironside-ui --target wasm32-unknown-unknown --locked -- -D warnings
cargo test -p ironside-reactivity -p ironside-core -p ironside-kernel -p ironside-engine -p ironside-widget -p ironside-protocol --target wasm32-wasip2 --locked
cargo test -p ironside-kernel --features async-handle --target wasm32-wasip2 --locked
```

## 4. Full Tests & Cross-Platform Example Builds

```bash
cargo test --workspace --locked
cargo build -p ironside-ui --examples --locked
```

## 5. Release Dry-Run & Packaging Verification

```bash
# Built-in release orchestrator dry-run (bumps versions, runs all gates & dry-run publish, restores)
cargo release <version> --dry-run

# Workspace crates.io packaging dry-run
cargo publish --workspace --dry-run --locked

# Official release and tag push (only when explicitly releasing)
cargo release <version> --push
```
