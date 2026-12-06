//! Spectator-only Hero Damage Indicator helper crate (`hdi-helper`).
//!
//! This crate reads Deadlock replay and SourceTV broadcast streams via `haste`
//! and `valveprotos` without touching game memory, injecting DLLs, hooking
//! active gameplay, or making outbound telemetry calls.
//!
//! # Crate Architecture
//!
//! - [`bridge`]: Localhost (`127.0.0.1`) HTTP bridge server for Panorama UI (`BridgeServer`).
//! - [`config`]: Shared configuration, `hdi.toml` parser, CLI overrides, and validation.
//! - [`damage`]: Hero-vs-hero damage decoder and pause-accurate match clock (`DamageDecoder`).
//! - [`engine`]: Pure highlight state machine (`HighlightEngine`).
//! - [`heroes`]: Multi-locale hero identity and slot resolver (`HeroResolver`).
//! - [`orchestrator`]: Pure unified `auto` mode orchestrator and status state machine (`SessionOrchestrator`).
//! - [`source`]: Match source seam (`MatchSource`), offline `.dem` replay adapter, and live SourceTV adapter.

pub mod bridge;
pub mod config;
pub mod damage;
pub mod engine;
pub mod heroes;
pub mod orchestrator;
pub mod source;
