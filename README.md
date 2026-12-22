# Packet

Packet is a keyboard-first desktop HTTP client in early development. See the
[development plan](DEVELOPMENT_PLAN.md) and [milestone logs](dev-logs/).

## Run

Use recent stable Rust (tested with 1.100.1) and a graphical desktop. On Ubuntu
or Zorin, the standard build dependencies are:

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev
```

```sh
cargo run --locked
```

## Check a change

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

## Assets

The executable embeds the [Packet mark](packet-handoff/source/design-system/brand/README.md),
[Inter](packet-handoff/source/design-system/fonts/Inter-OFL.txt),
[JetBrains Mono](packet-handoff/source/design-system/fonts/JetBrains-Mono-LICENSE.txt)
and [Material Symbols](packet-handoff/source/design-system/icons/LICENSE.txt).
Keep the handoff directory in place and include these licenses when distributing
the app. `crates/packet-app/assets/InterVariable.ttf` is the bundled Inter WOFF2
decompressed with FontTools for native font loading.
