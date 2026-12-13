# pc98-sound86

**Pure Rust, zero-dependency, `no_std` model of the NEC PC-9801-86 Sound Board (board ID/OPNA unlock, 32 KiB 16-bit stereo PCM FIFO, electronic volume mixer) and the PC-98 motherboard Intel 8253 PIT beeper.**

[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)
[![no_std](https://img.shields.io/badge/no__std-compatible-success.svg)](#features)

The NEC PC-9801-86 Sound Board pairs a Yamaha YM2608 (OPNA) FM/SSG chip with a board-level ID/unlock register (`0xA460`), an 8-channel electronic volume controller (`0xA466`), and a 32 KiB 16-bit stereo PCM FIFO DAC (`0xA466`–`0xA46C`). PC-98 software also drives the motherboard Intel 8253/8254 PIT Channel 1 (`0x73`/`0x77`/`0x3FDB`) gated by 8255 PPI Port C bit 3 (`0x37`) for square-wave beeper audio.

`pc98-sound86` models the board glue, 86-PCM FIFO, electronic volume mixer, and motherboard PIT beeper as a standalone hardware crate. Pair it with a YM2203/YM2608 synthesizer crate (such as `ym-opn`) via `Sound86Board::mix_with_opna` to build a complete PC-9801-86 audio subsystem.

---

## Features

- **Zero dependencies:** `[dependencies]` is empty.
- **`#![no_std]`:** `default = ["std"]`, `std = ["alloc"]`, `alloc = []`. `Pcm86` and `Sound86Board` store only registers and resampler metadata (keeping stack usage tiny in pure `no_std`) and operate on a caller-supplied 32 KiB ring slice; under `alloc`/`std`, `Sound86BoardOwned` wraps `Sound86Board` with a heap-allocated `Box<[u8; 32768]>` FIFO.
- **`#![forbid(unsafe_code)]`** and **`#![warn(missing_docs)]`**.
- **Board ID & OPNA Unlock (`0xA460`):** High-nibble board ID (`0x40` default), bit 0 OPNA extended bank enable, bit 1 OPN/OPNA mask.
- **86-PCM 32 KiB Stereo FIFO (`0xA466`–`0xA46C`):**
  - All 8 hardware sample rates (`44100`, `33075`, `22050`, `16537.5`, `11025`, `8268.75`, `5512.5`, `4134.375` Hz) via exact rational resampling.
  - Signed 16-bit big-endian and signed 8-bit PCM in stereo, left-only, right-only, and muted channel modes.
  - Watermark IRQ assertion when buffered bytes drop below the configured 128-byte-granularity threshold, with write-0 clear semantics on `0xA468` bit 4.
  - Status readback (`0xA466`: full, empty, busy, L/R clock toggle) and safe overflow/underflow handling.
- **Motherboard 8253 PIT Beeper (`0x35`, `0x37`, `0x73`, `0x77`, `0x3FDB`, `0x3FDF`):** 16-bit LSB/MSB divisor latch on `2.4576 MHz` or `1.9968 MHz` PIT clock with PPI Port C bit 3 mute gating.

---

## Quickstart

```rust
use pc98_sound86::{ports, Sound86BoardOwned};

let mut board = Sound86BoardOwned::new();

// Retail PC-9801-86 detection and OPNA extended-bank unlock sequence:
if (board.read_port(ports::PORT_BOARD_ID) & 0xF0) == ports::BOARD_ID_PC9801_86 {
    board.write_port(ports::PORT_BOARD_ID, 0x41);
}
assert!(board.opna_enabled());

// Configure 16-bit stereo 86-PCM at 44.1 kHz, full volume on channel 5:
board.write_port(ports::PORT_PCM_CTRL, 0x00);        // 44.1 kHz, IRQ enable = 0
board.write_port(ports::PORT_PCM_FORMAT, 0x32);      // 16-bit, stereo (bits [6:4] = 0b011)
board.write_port(ports::PORT_VOLUME_STATUS, 0xA0);   // channel 5 (86-PCM), 0 dB

// Push one big-endian stereo 16-bit sample pair (L = +16000, R = -16000):
for b in 16_000i16.to_be_bytes() {
    board.write_port(ports::PORT_PCM_DATA, b);
}
for b in (-16_000i16).to_be_bytes() {
    board.write_port(ports::PORT_PCM_DATA, b);
}

// Start playback and render one stereo frame at 44.1 kHz:
board.write_port(ports::PORT_PCM_CTRL, ports::PCM_CTRL_PLAY);
let mut out = [0i16; 2];
board.render_stereo(&mut out, 44_100);
assert_eq!(out, [16_000, -16_000]);
```

---

## Accuracy, honestly

| Part | Status | Source |
| --- | --- | --- |
| Board ID & OPNA unlock register (`0xA460`: high nibble `0x40`, bit 0 enable, bit 1 mask) | **from documentation & retail probe** | NEC PC-9801-86 hardware reference; retail driver detection sequence (`in(0xA460) & 0xF0 == 0x40 -> out(0xA460, 0x41)`) |
| 86-PCM FIFO capacity (32 KiB ring buffer), 8 hardware sample rates, 16-bit big-endian & 8-bit signed decoding | **from documentation** | NEC PC-9801-86 technical reference (`44100` down to `4134.375` Hz exact `1/8 Hz` ratios) |
| `0xA46A` format vs. IRQ watermark multiplexing (`0xA468` bit 5 = 0 sets DAC format via bits `[6:4]` without clobbering watermark; bit 5 = 1 sets 8-bit watermark) | **from documentation** | NEC PC-9801-86 technical reference (`0x32` = 16-bit stereo, `0x72` = 8-bit stereo) |
| `0xA466` status readback (full/empty/busy/L-R clock toggle) | **modeled** | Bit 7 full, bit 6 empty, bit 5 busy, bit 0 L/R clock toggle; exact hardware L/R clock duty timing is not cycle-timed |
| `0xA466` electronic volume curve (`-1.5 dB` per step, step 15 = mute) | **modeled** | Fixed-point Q15 `-1.5 dB/step` attenuation curve; analog DAC/op-amp tolerances not measured on hardware |
| Resampling (zero-order hold via exact rational phase accumulator) | **modeled** | No analog reconstruction low-pass filter |
| 8253 PIT Channel 1 beeper (`0x35`, `0x37`, `0x73`, `0x77`, `0x3FDB`, `0x3FDF`) on `2.4576` / `1.9968 MHz` clock | **from documentation** | Intel 8253/8254 & 8255 datasheets + PC-98 I/O map; ideal square wave without speaker acoustic filtering |
| Record mode (`0xA468` bit 6 = 1) | **FIFO readback only** | Analog ADC input is not modeled; `0xA46C` reads back queued ring bytes safely |

Nothing here was measured on physical silicon. Where hardware behavior is ambiguous or analog, the table above states the exact model used.

---

## License

Licensed under either of:
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))
