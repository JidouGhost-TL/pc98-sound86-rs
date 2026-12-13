//! NEC PC-9801-86 32 KiB 16-bit stereo PCM FIFO engine (`0xA466` status,
//! `0xA468` control, `0xA46A` format/watermark, `0xA46C` data).
//!
//! [`Pcm86`] stores only the FIFO registers, pointers, and resampler state
//! (no inline 32 KiB array), operating on a caller-supplied 32 KiB ring slice
//! so it remains tiny on the stack in `#![no_std]` environments.

use crate::ports::{
    FIFO_CAPACITY, PCM_CTRL_IRQ_ENABLE, PCM_CTRL_IRQ_FLAG, PCM_CTRL_PLAY, PCM_CTRL_RATE_MASK,
    PCM_CTRL_RECORD, PCM_CTRL_RESET, PCM_FMT_8BIT, PCM_FMT_CH_LEFT, PCM_FMT_CH_MASK,
    PCM_FMT_CH_RIGHT, PCM_FMT_CH_STEREO, PCM_SAMPLE_RATES_EIGHTHS_HZ, PCM_SAMPLE_RATES_HZ,
    STATUS_FIFO_BUSY, STATUS_FIFO_EMPTY, STATUS_FIFO_FULL, STATUS_LR_CLOCK, WATERMARK_UNIT_BYTES,
};

/// Sample bit depth configured via `0xA46A` bit 6 (`0x40`) when `0xA468` bit 5 is `0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmBitDepth {
    /// Signed 16-bit big-endian PCM (`bit 6 == 0`).
    Bits16,
    /// Signed 8-bit PCM (`bit 6 == 1`).
    Bits8,
}

/// Channel routing configured via `0xA46A` bits `[5:4]` (`0x30`) when `0xA468` bit 5 is `0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmChannels {
    /// Both channels disabled / muted (`0x00`).
    Muted,
    /// Mono output routed to the right channel (`0x10`).
    Right,
    /// Mono output routed to the left channel (`0x20`).
    Left,
    /// Interleaved stereo (Left then Right, `0x30`).
    Stereo,
}

/// Complete PCM format decoded from port `0xA46A`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmFormat {
    /// Sample width (8-bit or 16-bit big-endian).
    pub bit_depth: PcmBitDepth,
    /// Active stereo/mono channel routing.
    pub channels: PcmChannels,
}

impl Default for PcmFormat {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl PcmFormat {
    /// Power-on default format: 16-bit signed big-endian stereo.
    pub const DEFAULT: Self = Self {
        bit_depth: PcmBitDepth::Bits16,
        channels: PcmChannels::Stereo,
    };

    /// Returns the number of FIFO bytes consumed per PCM sample frame.
    #[must_use]
    pub const fn bytes_per_frame(self) -> usize {
        let sample_bytes = match self.bit_depth {
            PcmBitDepth::Bits16 => 2,
            PcmBitDepth::Bits8 => 1,
        };
        let channel_count = match self.channels {
            PcmChannels::Stereo => 2,
            PcmChannels::Left | PcmChannels::Right => 1,
            PcmChannels::Muted => 0,
        };
        sample_bytes * channel_count
    }
}

#[inline]
fn ring_read(fifo: &[u8], index: usize) -> u8 {
    if fifo.len() >= FIFO_CAPACITY {
        fifo[index & (FIFO_CAPACITY - 1)]
    } else if !fifo.is_empty() {
        fifo[index % fifo.len()]
    } else {
        0
    }
}

#[inline]
fn ring_write(fifo: &mut [u8], index: usize, value: u8) {
    if fifo.len() >= FIFO_CAPACITY {
        fifo[index & (FIFO_CAPACITY - 1)] = value;
    } else if !fifo.is_empty() {
        let len = fifo.len();
        fifo[index % len] = value;
    }
}

/// NEC PC-9801-86 32 KiB stereo PCM FIFO register/resampler state.
///
/// Holds only metadata and resampler state (no inline 32 KiB buffer). Methods
/// that touch FIFO bytes accept a caller-supplied ring buffer slice (typically
/// `&mut [u8; FIFO_CAPACITY]`).
#[derive(Debug, Clone)]
pub struct Pcm86 {
    read_pos: usize,
    write_pos: usize,
    used: usize,
    ctrl: u8,
    format: PcmFormat,
    irq_watermark_bytes: usize,
    irq_pending: bool,
    irq_armed: bool,
    lr_clock_toggle: bool,
    has_frame: bool,
    phase_acc: u64,
    current_left: i16,
    current_right: i16,
    overflow_count: u64,
    underflow_count: u64,
}

impl Default for Pcm86 {
    fn default() -> Self {
        Self::new()
    }
}

impl Pcm86 {
    /// Creates a new `Pcm86` engine with an empty FIFO, 16-bit stereo format,
    /// 44.1 kHz sample rate, and a 128-byte IRQ watermark.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            read_pos: 0,
            write_pos: 0,
            used: 0,
            ctrl: 0,
            format: PcmFormat::DEFAULT,
            irq_watermark_bytes: WATERMARK_UNIT_BYTES,
            irq_pending: false,
            irq_armed: true,
            lr_clock_toggle: false,
            has_frame: false,
            phase_acc: 0,
            current_left: 0,
            current_right: 0,
            overflow_count: 0,
            underflow_count: 0,
        }
    }

    /// Resets the FIFO pointers, control registers, format, IRQ state, and
    /// resampler state to power-on defaults (without zeroing backing RAM).
    pub fn reset(&mut self) {
        self.read_pos = 0;
        self.write_pos = 0;
        self.used = 0;
        self.ctrl = 0;
        self.format = PcmFormat::DEFAULT;
        self.irq_watermark_bytes = WATERMARK_UNIT_BYTES;
        self.irq_pending = false;
        self.irq_armed = true;
        self.lr_clock_toggle = false;
        self.has_frame = false;
        self.phase_acc = 0;
        self.current_left = 0;
        self.current_right = 0;
        self.overflow_count = 0;
        self.underflow_count = 0;
    }

    /// Resets FIFO read/write pointers and buffered count without altering
    /// format, rate, or IRQ enable/watermark settings.
    pub fn clear_fifo(&mut self) {
        self.read_pos = 0;
        self.write_pos = 0;
        self.used = 0;
        self.irq_armed = true;
        self.has_frame = false;
        self.phase_acc = 0;
        self.current_left = 0;
        self.current_right = 0;
    }

    /// Returns the number of unread bytes currently buffered in the 32 KiB FIFO.
    #[must_use]
    pub const fn bytes_used(&self) -> usize {
        self.used
    }

    /// Returns the number of free bytes available in a 32 KiB FIFO.
    #[must_use]
    pub const fn bytes_free(&self) -> usize {
        FIFO_CAPACITY.saturating_sub(self.used)
    }

    /// Returns `true` if playback/record is active (`0xA468` bit 7 == `1`).
    #[must_use]
    pub const fn is_playing(&self) -> bool {
        (self.ctrl & PCM_CTRL_PLAY) != 0
    }

    /// Returns `true` if record direction is selected (`0xA468` bit 6 == `1`).
    #[must_use]
    pub const fn is_recording(&self) -> bool {
        (self.ctrl & PCM_CTRL_RECORD) != 0
    }

    /// Returns `true` if watermark IRQ generation is enabled (`0xA468` bit 5 == `1`).
    #[must_use]
    pub const fn irq_enabled(&self) -> bool {
        (self.ctrl & PCM_CTRL_IRQ_ENABLE) != 0
    }

    /// Returns `true` if a FIFO watermark IRQ is currently latched.
    #[must_use]
    pub const fn irq_pending(&self) -> bool {
        self.irq_pending
    }

    /// Returns the currently selected hardware rate index (`0..=7`).
    #[must_use]
    pub const fn rate_index(&self) -> u8 {
        self.ctrl & PCM_CTRL_RATE_MASK
    }

    /// Returns the currently selected hardware PCM sample rate in integer Hz.
    #[must_use]
    pub const fn sample_rate_hz(&self) -> u32 {
        PCM_SAMPLE_RATES_HZ[(self.ctrl & PCM_CTRL_RATE_MASK) as usize]
    }

    /// Returns the currently configured PCM format.
    #[must_use]
    pub const fn format(&self) -> PcmFormat {
        self.format
    }

    /// Sets the PCM format directly.
    pub fn set_format(&mut self, format: PcmFormat) {
        self.format = format;
    }

    /// Returns the configured IRQ watermark threshold in bytes.
    #[must_use]
    pub const fn irq_watermark_bytes(&self) -> usize {
        self.irq_watermark_bytes
    }

    /// Sets the IRQ watermark threshold in bytes (clamped to `1..=FIFO_CAPACITY`)
    /// and re-evaluates the watermark IRQ condition if raised above `used`.
    pub fn set_irq_watermark_bytes(&mut self, bytes: usize) {
        let old = self.irq_watermark_bytes;
        self.irq_watermark_bytes = if bytes == 0 {
            WATERMARK_UNIT_BYTES
        } else if bytes > FIFO_CAPACITY {
            FIFO_CAPACITY
        } else {
            bytes
        };
        if self.irq_watermark_bytes > old && self.used < self.irq_watermark_bytes {
            self.irq_armed = true;
        }
        self.evaluate_watermark_irq();
    }

    /// Returns how many bytes were dropped due to FIFO overflow since reset.
    #[must_use]
    pub const fn overflow_count(&self) -> u64 {
        self.overflow_count
    }

    /// Returns how many PCM frames underflowed during active playback since reset.
    #[must_use]
    pub const fn underflow_count(&self) -> u64 {
        self.underflow_count
    }

    /// Updates watermark IRQ latch/arm state:
    /// - Re-arms whenever `used >= irq_watermark_bytes`.
    /// - Latches `irq_pending` once when `irq_enabled() && irq_armed && used < irq_watermark_bytes`,
    ///   then disarms until refilled above watermark or explicitly re-armed.
    #[inline]
    fn evaluate_watermark_irq(&mut self) {
        if self.used >= self.irq_watermark_bytes {
            self.irq_armed = true;
        } else if self.irq_enabled() && self.irq_armed {
            self.irq_pending = true;
            self.irq_armed = false;
        }
    }

    /// Reads the FIFO status byte from port `0xA466`.
    ///
    /// - Bit 7 (`0x80`): FIFO full
    /// - Bit 6 (`0x40`): FIFO empty
    /// - Bit 5 (`0x20`): FIFO/DAC busy (active playback with buffered data)
    /// - Bit 0 (`0x01`): L/R clock phase toggle
    pub fn read_status(&mut self) -> u8 {
        self.lr_clock_toggle = !self.lr_clock_toggle;
        let mut status = 0u8;
        if self.used >= FIFO_CAPACITY {
            status |= STATUS_FIFO_FULL;
        }
        if self.used == 0 {
            status |= STATUS_FIFO_EMPTY;
        }
        if self.is_playing() && self.used > 0 {
            status |= STATUS_FIFO_BUSY;
        }
        if self.lr_clock_toggle {
            status |= STATUS_LR_CLOCK;
        }
        status
    }

    /// Reads the FIFO control register from port `0xA468`.
    #[must_use]
    pub const fn read_ctrl(&self) -> u8 {
        let base = self.ctrl & !(PCM_CTRL_IRQ_FLAG | PCM_CTRL_RESET);
        if self.irq_pending {
            base | PCM_CTRL_IRQ_FLAG
        } else {
            base
        }
    }

    /// Writes the FIFO control register at port `0xA468`.
    ///
    /// - Bit 7: play/stop
    /// - Bit 6: direction (`0` = playback, `1` = record)
    /// - Bit 5: IRQ enable (also selects watermark mode for `0xA46A`; a `0 -> 1`
    ///   transition re-arms and evaluates the watermark IRQ condition)
    /// - Bit 4: write `0` to clear a pending IRQ flag; writing `1` leaves it intact
    /// - Bit 3: write `1` to reset FIFO pointers and clear buffered count
    /// - Bits `[2:0]`: sample rate index (`0..=7`)
    pub fn write_ctrl(&mut self, value: u8) {
        let was_irq_enabled = self.irq_enabled();
        let was_playing = self.is_playing();

        if (value & PCM_CTRL_IRQ_FLAG) == 0 {
            self.irq_pending = false;
        }
        if (value & PCM_CTRL_RESET) != 0 {
            self.clear_fifo();
        }

        self.ctrl = value & !(PCM_CTRL_IRQ_FLAG | PCM_CTRL_RESET);

        if was_playing && !self.is_playing() {
            self.has_frame = false;
            self.phase_acc = 0;
        }

        if !was_irq_enabled && self.irq_enabled() {
            self.irq_armed = true;
            self.evaluate_watermark_irq();
        }
    }

    /// Writes the PCM format / IRQ watermark register at port `0xA46A`.
    ///
    /// - When `0xA468` bit 5 (`IRQ_ENABLE`) is `1`, all 8 bits configure the
    ///   IRQ watermark threshold as `((value as usize) + 1) * 128` bytes
    ///   (`128..=32768`), leaving the PCM format unchanged.
    /// - When `0xA468` bit 5 (`IRQ_ENABLE`) is `0`, `0xA46A` (`dactrl`)
    ///   configures the PCM format without altering `irq_watermark_bytes`:
    ///   - Bit 6 (`0x40`): `0` = 16-bit signed big-endian, `1` = 8-bit signed
    ///   - Bits `[5:4]` (`0x30`): `0x30` = Stereo, `0x20` = Left only,
    ///     `0x10` = Right only, `0x00` = Muted
    ///   - Bits `[3:0]` do not modify the IRQ watermark (e.g. standard PC-98
    ///     `0x32` = 16-bit stereo, `0x72` = 8-bit stereo).
    pub fn write_format_or_watermark(&mut self, value: u8) {
        if self.irq_enabled() {
            let old = self.irq_watermark_bytes;
            let threshold = ((value as usize) + 1) * WATERMARK_UNIT_BYTES;
            self.irq_watermark_bytes = threshold.min(FIFO_CAPACITY);
            if self.irq_watermark_bytes > old && self.used < self.irq_watermark_bytes {
                self.irq_armed = true;
            }
            self.evaluate_watermark_irq();
        } else {
            let bit_depth = if (value & PCM_FMT_8BIT) != 0 {
                PcmBitDepth::Bits8
            } else {
                PcmBitDepth::Bits16
            };
            let channels = match value & PCM_FMT_CH_MASK {
                PCM_FMT_CH_STEREO => PcmChannels::Stereo,
                PCM_FMT_CH_LEFT => PcmChannels::Left,
                PCM_FMT_CH_RIGHT => PcmChannels::Right,
                _ => PcmChannels::Muted,
            };
            self.format = PcmFormat {
                bit_depth,
                channels,
            };
        }
    }

    /// Writes a single byte into the caller-supplied PCM FIFO ring buffer via
    /// port `0xA46C`.
    ///
    /// If the FIFO is already full (or `fifo` is empty), the byte is safely
    /// dropped and [`overflow_count`](Self::overflow_count) is incremented.
    pub fn write_fifo(&mut self, fifo: &mut [u8], byte: u8) {
        let cap = fifo.len().min(FIFO_CAPACITY);
        if cap == 0 || self.used >= cap {
            self.overflow_count = self.overflow_count.saturating_add(1);
            return;
        }
        ring_write(fifo, self.write_pos, byte);
        self.write_pos = if cap == FIFO_CAPACITY {
            (self.write_pos + 1) & (FIFO_CAPACITY - 1)
        } else {
            (self.write_pos + 1) % cap
        };
        self.used += 1;
        if self.used >= self.irq_watermark_bytes {
            self.irq_armed = true;
        }
    }

    /// Reads a single byte from the caller-supplied PCM FIFO ring buffer via
    /// port `0xA46C`.
    ///
    /// Returns `0x00` safely if the FIFO is empty.
    pub fn read_fifo(&mut self, fifo: &[u8]) -> u8 {
        let cap = fifo.len().min(FIFO_CAPACITY);
        if self.used == 0 || cap == 0 {
            return 0;
        }
        let b = ring_read(fifo, self.read_pos);
        self.read_pos = if cap == FIFO_CAPACITY {
            (self.read_pos + 1) & (FIFO_CAPACITY - 1)
        } else {
            (self.read_pos + 1) % cap
        };
        self.used -= 1;
        self.evaluate_watermark_irq();
        b
    }

    /// Pops one byte without checking `self.used` (caller must verify
    /// `self.used >= frame_bytes` and `cap > 0`).
    #[inline]
    fn pop_byte(&mut self, fifo: &[u8], cap: usize) -> u8 {
        let b = ring_read(fifo, self.read_pos);
        self.read_pos = if cap == FIFO_CAPACITY {
            (self.read_pos + 1) & (FIFO_CAPACITY - 1)
        } else {
            (self.read_pos + 1) % cap
        };
        self.used -= 1;
        b
    }

    /// Advances the FIFO by one hardware PCM frame and updates the latched
    /// stereo output sample and watermark IRQ flag.
    fn step_hardware_frame(&mut self, fifo: &[u8]) {
        let needed = self.format.bytes_per_frame();
        if needed == 0 {
            self.current_left = 0;
            self.current_right = 0;
            return;
        }
        let cap = fifo.len().min(FIFO_CAPACITY);
        if self.used < needed || cap == 0 {
            self.current_left = 0;
            self.current_right = 0;
            self.underflow_count = self.underflow_count.saturating_add(1);
            self.evaluate_watermark_irq();
            return;
        }

        let (left, right) = match (self.format.bit_depth, self.format.channels) {
            (PcmBitDepth::Bits16, PcmChannels::Stereo) => {
                let l_hi = self.pop_byte(fifo, cap);
                let l_lo = self.pop_byte(fifo, cap);
                let r_hi = self.pop_byte(fifo, cap);
                let r_lo = self.pop_byte(fifo, cap);
                (
                    i16::from_be_bytes([l_hi, l_lo]),
                    i16::from_be_bytes([r_hi, r_lo]),
                )
            }
            (PcmBitDepth::Bits16, PcmChannels::Left) => {
                let hi = self.pop_byte(fifo, cap);
                let lo = self.pop_byte(fifo, cap);
                (i16::from_be_bytes([hi, lo]), 0)
            }
            (PcmBitDepth::Bits16, PcmChannels::Right) => {
                let hi = self.pop_byte(fifo, cap);
                let lo = self.pop_byte(fifo, cap);
                (0, i16::from_be_bytes([hi, lo]))
            }
            (PcmBitDepth::Bits8, PcmChannels::Stereo) => {
                let l = self.pop_byte(fifo, cap) as i8;
                let r = self.pop_byte(fifo, cap) as i8;
                ((l as i16) << 8, (r as i16) << 8)
            }
            (PcmBitDepth::Bits8, PcmChannels::Left) => {
                let l = self.pop_byte(fifo, cap) as i8;
                ((l as i16) << 8, 0)
            }
            (PcmBitDepth::Bits8, PcmChannels::Right) => {
                let r = self.pop_byte(fifo, cap) as i8;
                (0, (r as i16) << 8)
            }
            (_, PcmChannels::Muted) => (0, 0),
        };

        self.current_left = left;
        self.current_right = right;
        self.evaluate_watermark_irq();
    }

    /// Generates one stereo sample pair `(left, right)` at `output_sample_rate_hz`,
    /// reading PCM data from `fifo` and advancing the resampler by one output
    /// sample period.
    ///
    /// Returns `(0, 0)` when playback is stopped, record mode is active, or
    /// `output_sample_rate_hz == 0`.
    pub fn next_sample(&mut self, fifo: &[u8], output_sample_rate_hz: u32) -> (i16, i16) {
        if !self.is_playing() || self.is_recording() || output_sample_rate_hz == 0 {
            return (0, 0);
        }

        if !self.has_frame {
            self.has_frame = true;
            self.step_hardware_frame(fifo);
            return (self.current_left, self.current_right);
        }

        let rate_eighths = PCM_SAMPLE_RATES_EIGHTHS_HZ[self.rate_index() as usize] as u64;
        let threshold = (output_sample_rate_hz as u64) * 8;

        self.phase_acc += rate_eighths;
        while self.phase_acc >= threshold {
            self.phase_acc -= threshold;
            self.step_hardware_frame(fifo);
        }

        (self.current_left, self.current_right)
    }
}
