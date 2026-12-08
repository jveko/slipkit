# slipkit

One API for receipt printers: any brand, any language.

slipkit is a Rust library that turns a receipt document into the bytes a receipt printer understands.
You describe the receipt once, pick a printer profile, and slipkit decides how each part prints on
that printer. It supports ESC/POS printers (Epson and compatible models) and Star printers that use
StarPRNT. It can also draw a PNG preview of a receipt, so you can check the result without a printer.

## Features

- **Layout instead of character counting.** A receipt is a tree of rows and columns with gaps,
  padding, alignment and flex grow and shrink rules. Text can wrap, clip at its box, or end with
  `...` via the `overflow` style.
- **Building blocks for receipts.** Typed builders in `slipkit::ui` construct the receipt tree in
  Rust, and its JSON form stays the contract. Text, dividers, spacers, images, QR codes, barcodes
  (EAN-13, EAN-8, UPC-A, Code 39, ITF and Code 128), paper feeds, cuts and cash drawer pulses. A
  cut uses the model's own cut form. When the model's cut command feeds the paper, the cut lands at
  the last printed line. Other ESC/POS models feed three blank lines before the cut. The
  `cut_feed_lines` option sets that margin. A drawer pulse uses the standard command, and the
  `drawer_on_ms` and `drawer_off_ms` options set its timings.
- **Any language.** Text is sent in a code page the printer has. A code page is the table that maps
  bytes to characters on the printer. Text that no code page covers, or that needs shaping such as
  Thai or Arabic, is drawn as an image instead.
- **Raster fallback.** Each horizontal strip of the receipt first tries the printer's own commands.
  When the printer cannot reproduce it exactly, slipkit draws that strip and prints it as an image.
  A raster mode draws the whole receipt, so for documents without raw nodes, printers with the
  same paper width and dpi print it the same way whatever their brand.
- **Printer profiles.** A profile describes the paper width, dpi, fonts, code pages and native
  features of one model. Built-in profiles cover 50 ESC/POS models, 9 Star models (TSP100IV,
  TSP100IV-58, mC-Print2, mC-Print3, mC-Print3-58, mPOP, BSC10II, SM-L200 and SM-L300) and two
  generic profiles, `generic-58mm` and `generic-80mm`. `profile::generic` builds a profile for a
  printable width in dots, `Profile::from_json` reads one from JSON, and `Profile::validate`
  checks the values that would make printing fail. `profile::find` looks a model up by name,
  ignoring case, spaces and punctuation and accepting the vendor prefix; a name that matches more
  than one model returns an `AmbiguousProfile` error.
- **Preview.** `Encoder::preview` renders the printer bytes for a profile back into a PNG image.
  It decodes the bytes with the profile's protocol, so it shows what the printer receives.
- **Raw commands.** Send protocol-specific bytes for a printer feature the document model does not
  cover. A raw command may not appear in the preview and weakens the brand-independence guarantee
  for that document.
- **Command line.** The `slipkit` binary draws a receipt as a PNG, prints it as printer bytes, and
  runs a virtual receipt printer that draws each job it receives as an image. Run it with
  `cargo run -p slipkit-cli --`.
- **Network printing.** `Printer::tcp` sends a receipt to a printer on TCP port 9100. Each print
  uses one connection. The `tcp` feature enables it.
- **Small core.** `slipkit-core` builds without the standard library, so it can run on embedded
  targets.

## Example

```rust,no_run
use slipkit::ui::*;
use slipkit::{Encoder, Receipt, profile};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let receipt = Receipt::new()
        .child(text("Hello").bold())
        .child(divider())
        .child(qr("https://example.com"))
        .child(cut());

    let profile = profile::by_id("TM-T88V")?;
    let output = Encoder::new(&profile).encode(&receipt)?;
    let png = Encoder::new(&profile).preview(&receipt)?;
    std::fs::write("receipt.bin", output.bytes).expect("write bytes");
    std::fs::write("receipt.png", png).expect("write preview");

    let mut printer = slipkit::Printer::tcp("192.168.1.50:9100", profile)?;
    printer.print(&receipt)?;
    Ok(())
}
```

`Printer::tcp` opens one connection, sends the encoded bytes and closes it after the job. It is
behind the `tcp` feature, which a caller enables in its `Cargo.toml`. Use `Encoder::painter` to
supply your own fonts for drawn text.

The same receipt as a JSON document:

```rust,no_run
fn main() -> Result<(), slipkit::Error> {
    let document = slipkit::Document::from_json(r#"{
        "schema": 1,
        "root": { "type": "column", "children": [
            { "type": "text", "content": "Hello", "style": { "bold": true } },
            { "type": "divider" },
            { "type": "qr", "data": "https://example.com" },
            { "type": "cut" }
        ]}
    }"#)?;

    let profile = slipkit::profile::by_id("TM-T88V")?;
    let output = slipkit::Encoder::new(&profile).encode(&document)?;
    let png = slipkit::Encoder::new(&profile).preview(&document)?;
    std::fs::write("receipt.bin", output.bytes).expect("write bytes");
    std::fs::write("receipt.png", png).expect("write preview");
    Ok(())
}
```

A receipt is a JSON document: a tree of nodes with a root and a schema version. `Receipt::from_json`
parses and validates one, and `Receipt::to_json` writes a receipt back to the same compact form. The
schema is in `crates/slipkit-core/schema/document.schema.json`, and version 1 is the only version.

## Command line

The `slipkit-cli` crate builds the `slipkit` binary. The commands below run it from this
repository. Save the JSON document above as `receipt.json`.

Draw a preview:

```sh
cargo run -p slipkit-cli -- preview receipt.json --profile TM-T88V -o receipt.png
```

Print the bytes the printer receives:

```sh
cargo run -p slipkit-cli -- encode receipt.json --profile TM-T88V -o receipt.bin --report report.json
```

`--report` writes a JSON report of what the encoder chose, with the bands it drew as an image and
why, and the text it substituted. Without `-o`, both commands write to standard output.

Run the virtual printer:

```sh
cargo run -p slipkit-cli -- emu --profile TM-T88V -o emu-out
```

It listens on `127.0.0.1:9100` and writes each job it receives to `emu-out/job-0001.png`,
`job-0002.png` and so on. A job ends after 500 ms of silence. The printer answers the ESC/POS status
queries `DLE EOT 1` to `4` and `GS r 1`, `2`, `49` and `50` with a healthy reply. It does not answer
Star status flows: the StarIO classic driver expects a model handshake and a checked block, and
StarIO10 finds printers over UDP discovery and reads status on port 9101.

A connection closes after 90 seconds with no activity. `--connection-idle-ms 0` keeps it open, so a
client that holds the connection while it works is not cut off. To print from a phone on the same
network, listen on every address with `--bind 0.0.0.0` and connect the phone to the computer's LAN
address, for example `192.168.1.20:9100`.

A job at the size limit can take about 1 GB of memory and several seconds to draw, so keep the
default loopback bind or lower `--max-job-bytes` on a shared network. One job logs at most 64 unknown
byte runs and 64 status answers, then a line with the count not shown. A later session in the same
`--out` folder overwrites the earlier session's files.

## Crates

| Crate | Purpose |
|---|---|
| `slipkit` | The main entry point: encoding, raster fallback and preview |
| `slipkit-core` | Document model, layout, profiles and the ESC/POS and StarPRNT encoders. Works without the standard library |
| `slipkit-render` | Draws text, images and codes for the raster fallback and the preview |
| `slipkit-cli` | The slipkit binary: preview, encode and the virtual printer |

Cargo features of `slipkit`, enabled by default: `builtin-profiles`, `preview` and `bundled-font`.
`raster` enables the fallback drawing, and `schema` exposes the JSON schema for documents. `transport`
enables `Printer` and the transport trait; `tcp` adds the TCP transport and implies `transport`. Both
are off by default.

## Status

Early development. The crates are not on crates.io. Planned next: Flutter bindings. See [ROADMAP.md](ROADMAP.md) for the longer direction.

## License

MIT. See [LICENSE](LICENSE). The ESC/POS printer profiles are derived from escpos-printer-db under
CC-BY-4.0, and the bundled fonts are IBM Plex Mono Medium and Bold under the SIL Open Font
License. See [NOTICE](NOTICE) for every third-party source.
