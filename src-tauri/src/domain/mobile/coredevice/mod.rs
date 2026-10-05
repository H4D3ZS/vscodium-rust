//! Pure-Rust iPhone screen mirror over Apple **CoreDevice** (iOS 17+).
//!
//! This is a from-scratch, dependency-light reimplementation of the approach
//! used by `omarchy-iphone-mirror` (which relies on Python + `pymobiledevice3`),
//! targeting a pure-Rust pipeline so the IDE needs no Python and no bundled Go
//! `ios` binary for high-fps mirroring.
//!
//! # Pipeline
//! ```text
//!   usbmux ──▶ lockdown/pair ──▶ RSD tunnel ──▶ DisplayService (XPC)
//!                                                     │ start_video_stream
//!                                                     ▼
//!                                 UDP RTP  ──▶  HevcDepacketizer  ──▶  HEVC
//!                                 (rtp.rs)      (rtp.rs)               Annex-B
//!                                                                        │
//!                                           parse_sps / size  (hevc.rs)  ▼
//!                                                                   decoder/render
//! ```
//!
//! # Build status
//! * [`hevc`] — emulation-prevention removal + SPS size parse (for sizing the
//!   player window). **Done, unit-tested.**
//! * Transport (usbmux → RSD tunnel → DisplayService XPC → negotiation →
//!   RTP/HEVC depacketize) — **not hand-rolled.** The `idevice` crate
//!   (MIT, <https://github.com/jkcoxson/idevice>) already ships a complete,
//!   more robust implementation of this exact pipeline (its
//!   `core_device::display_stream` module), including a `HevcDepacketizer`
//!   with out-of-order RTP reassembly and correct per-keyframe parameter-set
//!   re-injection — materially better than a first-pass port would be. We
//!   depend on it directly rather than duplicate it; see [`mirror`].
//! * [`mirror`] — orchestration: resolve a device by UDID, bring up the
//!   tunnel + media stream, and pipe the resulting Annex-B HEVC into a
//!   hardware-accelerated `mpv` for 0-latency playback (same low-latency
//!   profile `omarchy-iphone-mirror` uses). *Built against the `idevice`
//!   crate; verification against physical hardware is the next step.*

pub mod hevc;
pub mod mirror_core; // shell-agnostic transport/session core — no tauri
#[cfg(feature = "tauri")]
pub mod mirror; // thin Tauri command wrapper over `mirror_core`
