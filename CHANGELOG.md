# Changelog

## [0.11.7] - 2026-12-20

Consolidates shared desktop infrastructure into the external [`studio-shell`](https://github.com/dwifuady/studio-shell) dependency so Larik SQL Studio shares one shell, updater, and MCP transport implementation across studio apps.

### Changed
- **Shared Shell & Settings** — App shell, Win32 Mica window chrome, theme/palette system, motion helpers, rail swipe/hover-peek state, modal backdrop, command palette shell, and settings/update/MCP setup cards now come from `studio-shell` v0.1.0 (#51).
- **Auto-Updater** — Update checking, SHA-256 verification, and installer/portable hand-off now use the shared `studio-update` crate while keeping the same in-app update flow (#51).
- **MCP Server** — `larik-mcp` now runs on the shared `studio-mcp` transport with concurrent request handling and protocol-version negotiation; tool behavior and the in-app approval flow are unchanged (#51).

### Packaging & Internals
- Removed the in-repo `crates/larik-update` crate along with local `motion.rs` and `window_title_bar.rs` modules, replacing them with `studio-core`, `studio-shell`, `studio-update`, and `studio-mcp` git dependencies pinned to `studio-shell` `v0.1.0` (#51).

**Full Changelog**: https://github.com/dwifuady/larik-sql-studio/compare/v0.11.6...v0.11.7
