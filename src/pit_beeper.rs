//! Motherboard Intel 8253 / 8254 PIT Channel 1 beeper and 8255 PPI Port C
//! mute gate (`0x35`, `0x37`, `0x71`, `0x73`, `0x75`, `0x77`, `0x3FDB`, `0x3FDF`).

use crate::ports::PPI_PORTC_BEEP_MUTE;

/// Default peak amplitude of the square-wave beeper output in signed 16-bit PCM.
pub const DEFAULT_BEEPER_AMPLITUDE: i16 = 4_096;

/// Base clock frequency feeding the PC-98 motherboard Intel 8253/8254 PIT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PitClock {
    /// `2.4576 MHz` PIT clock used on 5 MHz / 10 MHz bus PC-98 systems (default).
    #[default]
    Clock2457600Hz,
    /// `1.9968 MHz` PIT clock used on 8 MHz bus PC-98 systems.
    Clock1996800Hz,
}

impl PitClock {
    /// Returns the clock rate in Hz.
    #[must_use]
    pub const fn hz(self) -> u32 {
        match self {
            Self::Clock2457600Hz => 2_457_600,
            Self::Clock1996800Hz => 1_996_800,
        }
    }
}

/// 8253 PIT counter read/write access mode (`mode_reg` bits `[5:4]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AccessMode {
    /// Low byte only (`0b01`).
    LsbOnly,
    /// High byte only (`0b10`).
    MsbOnly,
    /// Low byte followed by high byte (`0b11`).
    LsbThenMsb,
}

/// Motherboard 8253 PIT Channel 1 square-wave beeper and 8255 PPI Port C gate.
#[derive(Debug, Clone)]
pub struct PitBeeper {
    clock: PitClock,
    /// 8255 PPI Port C latch. Bit 3 == `0` enables the beeper; `1` mutes it.
    ppi_port_c: u8,
    /// Configured 16-bit Channel 1 reload divisor (`0` means `65536`).
    divisor: u16,
    /// Latched low byte while awaiting the high byte in `LsbThenMsb` mode.
    pending_lsb: u8,
    /// Next byte expected on `0x73` / `0x3FDB` writes (`false` = LSB, `true` = MSB).
    write_high_byte: bool,
    /// Next byte returned on `0x73` / `0x3FDB` reads (`false` = LSB, `true` = MSB).
    read_high_byte: bool,
    /// Latched Channel 1 counter snapshot for read-back.
    read_latch: u16,
    /// Current Channel 1 access mode.
    access_mode: AccessMode,
    /// Channel 1 operating mode bits `[3:1]`.
    operating_mode: u8,
    /// Exact rational phase accumulator for square-wave half-cycles.
    phase_acc: u64,
    /// Current square-wave polarity (`true` = +amplitude, `false` = -amplitude).
    polarity: bool,
    /// Peak output amplitude when unmuted.
    amplitude: i16,
}

impl Default for PitBeeper {
    fn default() -> Self {
        Self::new(PitClock::default())
    }
}

impl PitBeeper {
    /// Creates a new muted `PitBeeper` driven by `clock`.
    #[must_use]
    pub const fn new(clock: PitClock) -> Self {
        Self {
            clock,
            ppi_port_c: PPI_PORTC_BEEP_MUTE,
            divisor: 0x04CE, // ~2000 Hz at 2.4576 MHz (standard PC-98 BIOS beep)
            pending_lsb: 0,
            write_high_byte: false,
            read_high_byte: false,
            read_latch: 0x04CE,
            access_mode: AccessMode::LsbThenMsb,
            operating_mode: 3,
            phase_acc: 0,
            polarity: true,
            amplitude: DEFAULT_BEEPER_AMPLITUDE,
        }
    }

    /// Resets the beeper to muted power-on state while preserving the PIT clock
    /// selection and output amplitude.
    pub fn reset(&mut self) {
        self.ppi_port_c = PPI_PORTC_BEEP_MUTE;
        self.divisor = 0x04CE;
        self.pending_lsb = 0;
        self.write_high_byte = false;
        self.read_high_byte = false;
        self.read_latch = 0x04CE;
        self.access_mode = AccessMode::LsbThenMsb;
        self.operating_mode = 3;
        self.phase_acc = 0;
        self.polarity = true;
    }

    /// Returns the active PIT base clock configuration.
    #[must_use]
    pub const fn clock(&self) -> PitClock {
        self.clock
    }

    /// Changes the PIT base clock configuration.
    pub fn set_clock(&mut self, clock: PitClock) {
        self.clock = clock;
    }

    /// Returns the configured peak output amplitude (`0..=i16::MAX`).
    #[must_use]
    pub const fn amplitude(&self) -> i16 {
        self.amplitude
    }

    /// Sets the peak square-wave output amplitude (negative values are clamped to `0`).
    pub fn set_amplitude(&mut self, amplitude: i16) {
        self.amplitude = if amplitude < 0 { 0 } else { amplitude };
    }

    /// Returns `true` when PPI Port C bit 3 is `0` (beeper unmuted / audible).
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        (self.ppi_port_c & PPI_PORTC_BEEP_MUTE) == 0
    }

    /// Returns the raw 8-bit PPI Port C latch value.
    #[must_use]
    pub const fn ppi_port_c(&self) -> u8 {
        self.ppi_port_c
    }

    /// Returns the raw 16-bit Channel 1 divisor register (`0` represents `65536`).
    #[must_use]
    pub const fn divisor(&self) -> u16 {
        self.divisor
    }

    /// Returns the effective counter reload value (`1..=65536`).
    #[must_use]
    pub const fn effective_divisor(&self) -> u32 {
        if self.divisor == 0 {
            65_536
        } else {
            self.divisor as u32
        }
    }

    /// Returns the resulting beeper square-wave frequency in Hz (rounded).
    #[must_use]
    pub const fn frequency_hz(&self) -> u32 {
        let div = self.effective_divisor();
        (self.clock.hz() + div / 2) / div
    }

    /// Handles a direct write to 8255 PPI Port C (`0x35`).
    pub fn write_ppi_port_c(&mut self, value: u8) {
        self.ppi_port_c = value;
    }

    /// Handles a write to 8255 PPI control port `0x37`.
    ///
    /// When bit 7 is `0`, bits `[3:1]` select a Port C bit (`0..=7`) and bit `0`
    /// sets (`1`) or clears (`0`) that bit. For bit 3:
    /// - `0x06` clears bit 3 -> beeper ON (unmuted).
    /// - `0x07` sets bit 3 -> beeper OFF (muted).
    pub fn write_ppi_ctrl(&mut self, value: u8) {
        if (value & 0x80) == 0 {
            let bit_index = (value >> 1) & 0x07;
            let mask = 1u8 << bit_index;
            if (value & 0x01) != 0 {
                self.ppi_port_c |= mask;
            } else {
                self.ppi_port_c &= !mask;
            }
        }
    }

    /// Handles a write to PIT mode/command port `0x77` or `0x3FDF`.
    pub fn write_mode(&mut self, value: u8) {
        let channel = (value >> 6) & 0x03;
        if channel != 1 {
            // Channels 0 and 2 are system timer / RS-232C and do not drive the beeper.
            return;
        }
        let access = (value >> 4) & 0x03;
        match access {
            0b00 => {
                // Counter latch command for Channel 1.
                self.read_latch = self.divisor;
                self.read_high_byte = false;
            }
            0b01 => {
                self.access_mode = AccessMode::LsbOnly;
                self.operating_mode = (value >> 1) & 0x07;
                self.write_high_byte = false;
                self.read_high_byte = false;
            }
            0b10 => {
                self.access_mode = AccessMode::MsbOnly;
                self.operating_mode = (value >> 1) & 0x07;
                self.write_high_byte = true;
                self.read_high_byte = true;
            }
            _ => {
                self.access_mode = AccessMode::LsbThenMsb;
                self.operating_mode = (value >> 1) & 0x07;
                self.write_high_byte = false;
                self.read_high_byte = false;
            }
        }
    }

    /// Handles a write to PIT Channel 1 counter port `0x73` or `0x3FDB`.
    pub fn write_ch1_counter(&mut self, value: u8) {
        match self.access_mode {
            AccessMode::LsbOnly => {
                self.divisor = (self.divisor & 0xFF00) | (value as u16);
                self.read_latch = self.divisor;
            }
            AccessMode::MsbOnly => {
                self.divisor = (self.divisor & 0x00FF) | ((value as u16) << 8);
                self.read_latch = self.divisor;
            }
            AccessMode::LsbThenMsb => {
                if !self.write_high_byte {
                    self.pending_lsb = value;
                    self.write_high_byte = true;
                } else {
                    self.divisor = u16::from_le_bytes([self.pending_lsb, value]);
                    self.read_latch = self.divisor;
                    self.write_high_byte = false;
                }
            }
        }
    }

    /// Handles a read from PIT Channel 1 counter port `0x73` or `0x3FDB`.
    pub fn read_ch1_counter(&mut self) -> u8 {
        match self.access_mode {
            AccessMode::LsbOnly => (self.read_latch & 0x00FF) as u8,
            AccessMode::MsbOnly => (self.read_latch >> 8) as u8,
            AccessMode::LsbThenMsb => {
                if !self.read_high_byte {
                    self.read_high_byte = true;
                    (self.read_latch & 0x00FF) as u8
                } else {
                    self.read_high_byte = false;
                    (self.read_latch >> 8) as u8
                }
            }
        }
    }

    /// Generates one mono signed 16-bit sample at `output_sample_rate_hz`.
    ///
    /// Returns `0` immediately (performing zero divisions) when the beeper is
    /// muted via PPI Port C bit 3 or when `output_sample_rate_hz == 0`.
    pub fn next_sample(&mut self, output_sample_rate_hz: u32) -> i16 {
        if !self.is_enabled() || output_sample_rate_hz == 0 {
            return 0;
        }

        let half_period = (self.effective_divisor() as u64) * (output_sample_rate_hz as u64);
        let step = (self.clock.hz() as u64) * 2;
        self.phase_acc += step;

        if self.phase_acc >= half_period {
            let fast_limit = half_period.saturating_mul(4);
            if step >= fast_limit || self.phase_acc >= fast_limit {
                let flips = self.phase_acc / half_period;
                self.phase_acc %= half_period;
                if (flips & 1) == 1 {
                    self.polarity = !self.polarity;
                }
            } else {
                while self.phase_acc >= half_period {
                    self.phase_acc -= half_period;
                    self.polarity = !self.polarity;
                }
            }
        }

        if self.polarity {
            self.amplitude
        } else {
            -self.amplitude
        }
    }
}
