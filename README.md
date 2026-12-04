# slipkit

One API for receipt printers: any brand, any language.

slipkit is a Rust core that turns a receipt document into printer bytes for ESC/POS (Epson and compatible clones) and Star (StarPRNT, Star Line) printers, renders an exact preview without hardware, and is exposed to other languages through thin bindings.

- **Flexbox for paper** — lay out receipts with rows, columns and flex rules instead of counting characters
- **Test without hardware** — `slipkit emu` is a virtual printer on port 9100 that renders what it receives
- **Any brand** — printer profiles decide what prints natively and what falls back to raster, so output is consistent

Status: early development. See [ROADMAP.md](ROADMAP.md) for where the project is heading.

## License

MIT — see [LICENSE](LICENSE). Bundled printer profile data comes from escpos-printer-db under CC-BY-4.0; see [NOTICE](NOTICE).
