# Two-Part Technology Stack & Rust for `hdi-helper`

We split the **In-Game Mod** into a thin Deadlock Panorama VPK (`mod/panorama/` — XML/CSS/JS) paired with a standalone **Rust** helper (`helper/` — `hdi-helper.exe`) communicating over a `127.0.0.1` localhost bridge, with **Python** (`tools/`) restricted strictly to developer build, VPK packaging, and CI verification scripts. Panorama is required to render native **Spectator** top-bar **Portrait Highlights** cleanly across resolutions and HUD layers, while Rust is used for `hdi-helper` because the Deadlock Source 2 parser ecosystem (`haste` and `valveprotos`) is native Rust, full `.dem` replay pre-indexing requires native speed (~8–9s in release), and **Casters** need a single zero-dependency double-clickable Windows `.exe`.

## Considered Options

- **Pure Panorama JS (no helper app)**: Rejected because Deadlock's Panorama JS sandbox does not expose raw combat-damage attribution (Hero vs. trooper, jungle creep, objective, or self-damage), and reading game memory or injecting DLLs is off-limits due to VAC risk.
- **Python or Node.js/TypeScript for `hdi-helper`**: Rejected because neither has a native, maintained Source 2 / Deadlock replay + live SourceTV parser (requiring fragile FFI bindings to `haste` or a custom bitstream/protobuf decoder), pure-script parsing of ~40-minute `.dem` replays is too slow for responsive `auto` discovery and pre-indexing, and shipping a runtime or bundled Electron/PyInstaller binary adds heavy overhead and friction for non-technical **Casters**.
- **C# / .NET or Go for `hdi-helper`**: Rejected for the same ecosystem gap — `deadlock-api/deadlock-api`'s `haste` (`features = ["async"]`) and `valveprotos` crates are written in Rust and track Valve's Deadlock protobufs (`CCitadelUserMsg_Damage`, `CDemoClassInfo`) directly.

## Consequences

- `hdi-helper` compiles `tokio`, `reqwest` with pure-Rust `rustls` (no OpenSSL DLLs), `haste`/`valveprotos`, and a native Win32 status window (`windows-sys`) into one self-contained `hdi-helper.exe` built reproducibly on GitHub Actions (`windows-latest`), with zero runtime installs required for end users.
- Strong typing and traits enforce clean module boundaries (such as the `MatchSource` seam separating `ReplayFileAdapter` and `LiveSourceTvAdapter` from the pure, I/O-free `HighlightEngine` state machine) and fast offline unit tests.
- Contributors building `helper/` locally need a Rust toolchain (with `protoc-bin-vendored` in `build.rs` eliminating any system `protoc` install); **Casters** never need Rust or Python.
