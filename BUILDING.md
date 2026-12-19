# Building cardshark

cardshark is at its start. This builds three Rust crates; there is no Python package yet.

| | Status |
|---|---|
| Linux container | The official build. **It does not exist yet**; its steps will be added here. |
| Windows, native | Supported. Use it until the container exists. |

## Windows

You need:

- **Rust 1.100.1 or newer,** installed with [rustup](https://rustup.rs). Cargo refuses an older version.
- **Visual Studio Build Tools** with the workload "Desktop development with C++". Rust uses its linker.

In the top folder of the repository:

```
cargo build --workspace --locked
cargo test --workspace --locked
```

`--locked` stops the build if `Cargo.lock` does not match the manifests, instead of changing it quietly.

If `cargo` is not found, open a new terminal. Programs started before Rust was installed do not see it.

## Versions

The Rust version is set once, as `rust-version` in `Cargo.toml`. The container will use exactly that version. A native build may use a newer one, so if the two disagree, the container's result counts.

There is deliberately no `rust-toolchain.toml`: with an exact version in it, rustup downloads that toolchain even if the same version is already installed as `stable`.

## Crates

| Crate | Content | May depend on |
|---|---|---|
| `cardshark-core` | What every game shares | no other cardshark crate |
| `cardshark-games` | The rules of the games | `cardshark-core` |
| `cardshark-batch` | Steps many games at once | `cardshark-core` |

None of them may depend on Python, so the engine can be built and tested without it.
