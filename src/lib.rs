//! Pure Rust, zero-dependency, `#![no_std]`-compatible hardware model of the
//! **NEC PC-9801-86 Sound Board** and **Motherboard Intel 8253 PIT Beeper**.
//!
//! # Hardware Scope
//! - **Board ID & OPNA Unlock (`0xA460`):** High-nibble board identification
//!   (`0x40` for PC-9801-86), bit 0 OPNA extended register bank enable, and
//!   bit 1 OPN/OPNA mask.
//! - **86-PCM 32 KiB Stereo FIFO (`0xA466`, `0xA468`, `0xA46A`, `0xA46C`):**
//!   Electronic volume mixer, FIFO status flags (full/empty/busy/L-R clock),
//!   all 8 hardware sample rates (`44100` Hz down to `4134.375` Hz), signed
//!   16-bit big-endian and 8-bit stereo/L/R decoding, watermark IRQ generation
//!   and clearing, and safe ring-buffer overflow/underflow handling.
//! - **Motherboard 8253 PIT Channel 1 Beeper (`0x35`, `0x37`, `0x73`, `0x77`, `0x3FDB`):**
//!   16-bit counter divisor latch on `2.4576 MHz` or `1.9968 MHz` PC-98 PIT
//!   clock with square-wave synthesis gated by 8255 PPI Port C bit 3.
//! - **Unified Bus & Stereo Mixer ([`Sound86Board`], `Sound86BoardOwned`):**
//!   Routes PC-98 I/O ports, renders mixed stereo PCM without placing 32 KiB on
//!   the stack, and provides [`Sound86Board::mix_with_opna`] to combine board
//!   output with a companion YM2608 OPNA synthesizer (such as `ym-opn`).

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod board;
pub mod pcm86;
pub mod pit_beeper;
pub mod ports;
pub mod volume;

#[cfg(feature = "alloc")]
pub use board::Sound86BoardOwned;
pub use board::{mix_stereo_buffers, Sound86Board};
pub use pcm86::{Pcm86, PcmBitDepth, PcmChannels, PcmFormat};
pub use pit_beeper::{PitBeeper, PitClock, DEFAULT_BEEPER_AMPLITUDE};
pub use volume::VolumeMixer;
