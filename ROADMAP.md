# Roadmap

Phases build on each other. Nothing after Phase 1 starts until real users ask for it — this document is a direction, not a backlog.

## Phase 0 — Foundation (v0.1)

- Rust core: document model (versioned JSON), Taffy flexbox layout, printer profiles
- ESC/POS and StarPRNT encoders, each paired with a decoder
- Pixel-exact preview (PNG)
- `slipkit emu`: virtual printer over TCP 9100
- TCP transport
- Flutter binding

## Phase 1 — Zero-config and reliability (v0.2–v0.3)

- Discovery on LAN, USB and BLE, with model auto-detection (ESC/POS `GS I`, Star identification)
- Job queue with real-time status (paper out, cover open, offline), retries, optional on-disk persistence
- Transports: USB (`nusb`), serial, BLE (`btleplug`), host-callback for Bluetooth Classic
- NV logo caching: upload a logo once to printer memory, reference it per receipt
- Star Line mode encoder
- JS/WASM binding, including WebUSB / WebSerial / WebBluetooth printing from the browser

## Phase 2 — Ecosystem (v0.4–v1.0)

- UniFFI bindings: Kotlin, Swift, Python, C#
- Visual designer in the browser, running the real core through WASM
- Templates with data binding; locale-aware currency, date and number formatting
- Digital receipts (SVG, HTML, PDF) from the same document
- Full script shaping: Arabic, Thai, Devanagari, CJK, emoji
- Standalone conformance test suite other printer libraries can use
- Community compatibility database of tested printers

## Phase 3 — Platform (post-v1)

- Label printers: ZPL and TSPL encoders
- Protocol translation proxy (ESC/POS ⇄ StarPRNT) built on decode + encode
- `slipkit-server`: HTTP/WebSocket print server, Raspberry Pi image
- Cloud printing: Star CloudPRNT and Epson Server Direct Print
- MCP server so AI agents can discover printers and print
- `no_std` embedded build (e.g. ESP32 Wi-Fi/BLE print adapter)

## Phase 4 — Moonshots

- Full POS peripheral layer: cash drawers, customer displays, scales, scanners
- Fleet management (hosted): printer health across stores, remote configuration
- Compliance plugins (e.g. Germany TSE signing, Saudi ZATCA invoice QR)
- WASM plugin system for third-party protocols and custom blocks
- AI template generation from a photo of a receipt
