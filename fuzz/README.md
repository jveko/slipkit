# Fuzzing slipkit

This directory holds cargo-fuzz targets for the document JSON parser and encoder, the ESC/POS and
StarPRNT decoders, and the image decoder and drawing API.

## Setup

Install the fuzzing toolchain once:

```sh
rustup toolchain install nightly
cargo install cargo-fuzz --version 0.13.2
```

`cargo fuzz coverage` also needs the `llvm-tools-preview` component:

```sh
rustup component add llvm-tools-preview --toolchain nightly
```

## Commands

```sh
just fuzz-list
just fuzz document -max_total_time=60 -max_len=8192
just fuzz escpos -max_total_time=60 -max_len=4096
just fuzz image -max_total_time=60 -max_len=8192
just fuzz starprnt -max_total_time=60 -max_len=4096
```

`just fuzz <target>` runs one target. Flags after the target go to libFuzzer. Without flags it
fuzzes for 60 seconds. The four targets are `document`, `escpos`, `image` and `starprnt`.

```sh
just fuzz-check
just fuzz-fmt
```

`fuzz-check` runs clippy and a formatting check against this crate on the stable toolchain, and
`fuzz-fmt` formats it. Run both before committing a change here.

## Directories

| Path | Contents |
|---|---|
| `corpus/<target>/` | Seed inputs, committed. A run adds new inputs here. |
| `artifacts/<target>/` | Crash and timeout inputs written by a failing run. |
| `coverage/<target>/` | Raw and merged profile data from `cargo fuzz coverage`. |
| `target/` | Build output. |

`artifacts`, `coverage` and `target` are ignored by git. Generated corpus inputs are not
ignored, so remove the ones you do not want to keep before committing.

## Separate workspace

`fuzz/Cargo.toml` declares its own `[workspace]`, and the root workspace lists `fuzz` in
`exclude`. The fuzz crate therefore has its own `Cargo.lock`, and the libFuzzer dependency graph
never enters the root `Cargo.lock`, `cargo deny`, `cargo test --workspace`, `cargo fmt --all` or
the hk lint steps, which exclude `fuzz/**`.

## License

`libfuzzer-sys` is licensed `(MIT OR Apache-2.0) AND NCSA`. The NCSA license covers the vendored
LLVM libFuzzer C++ sources. It is a tooling dependency only: `slipkit-fuzz` is unshipped, and
`deny.toml` does not list the license because the crate is outside the root workspace and its
dependency graph.
