# Modbus TCP Studio

Modbus TCP Studio is a modern desktop Modbus debugging tool built with Tauri, Vue 3, TypeScript, and Rust.

The current version focuses on Modbus TCP read workflows. It is designed for quick field diagnostics, register inspection, and data type interpretation without the visual clutter of a generic engineering template.

## Features

- Modbus TCP connection management with unit ID and timeout settings
- Read function support for:
  - `01` Coils
  - `02` Discrete Inputs
  - `03` Holding Registers
  - `04` Input Registers
- Zero-based address input
- Manual read and auto polling
- Register decoding as `uint16`, `int16`, `uint32`, `int32`, and `float32`
- 32-bit word order support: `AB/CD` and `CD/AB`
- Decimal, hexadecimal, and binary display
- Internal scrolling for data lists so the main window stays fixed
- Floating status and error notifications

## Tech Stack

- [Tauri 2](https://tauri.app/)
- [Vue 3](https://vuejs.org/)
- [TypeScript](https://www.typescriptlang.org/)
- [Vite](https://vite.dev/)
- [tokio-modbus](https://github.com/slowtec/tokio-modbus)
- [Lucide Icons](https://lucide.dev/)

## Development

Install dependencies:

```bash
npm install
```

Run the web UI in development mode:

```bash
npm run dev
```

Run the Tauri desktop app:

```bash
npm run tauri dev
```

Run tests:

```bash
npm test
cd src-tauri
cargo test
```

## Build

Build the frontend:

```bash
npm run build
```

Build the desktop app without bundling:

```bash
npm run tauri build -- --no-bundle
```

Build a macOS app or DMG bundle:

```bash
npm run tauri build -- --bundles app
npm run tauri build -- --bundles dmg
```

For public macOS distribution, sign and notarize the app with an Apple Developer ID certificate.

## Project Status

This is an early version. It currently supports read-only Modbus TCP diagnostics. RTU, write operations, export, history charts, and saved profiles are not implemented yet.

## License

This project is licensed under the MIT License. See [LICENSE](LICENSE) for details.
