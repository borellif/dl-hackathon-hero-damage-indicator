//! Spectator-only Hero Damage Indicator helper crate (`hdi-helper`).
//!
//! This crate reads Deadlock replay and SourceTV broadcast streams via `haste`
//! and `valveprotos` without touching game memory, injecting DLLs, hooking
//! active gameplay, or making outbound telemetry calls.
//!
//! # Crate Architecture
//!
//! - [`config`]: Shared configuration, `hdi.toml` parser, CLI overrides, and validation.
//! - [`damage`]: Hero-vs-hero damage decoder and pause-accurate match clock.
//! - Reserved downstream modules (planned in subsequent milestones):
//!   - `source`: Replay file and SourceTV broadcast stream adapters.
//!   - `engine`: Pure highlight state machine (`HighlightEngine`).
//!   - `heroes`: Multi-locale hero identity and slot resolver.
//!   - `bridge`: Localhost (`127.0.0.1`) HTTP bridge server for Panorama UI.

pub mod config;
pub mod damage;
