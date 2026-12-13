//! Unified NEC PC-9801-86 Sound Board + Motherboard 8253 PIT Beeper I/O bus
//! and stereo audio mixer.

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "alloc")]
use alloc::boxed::Box;

use crate::pcm86::Pcm86;
use crate::pit_beeper::{PitBeeper, PitClock};
#[cfg(feature = "alloc")]
use crate::ports::FIFO_CAPACITY;
use crate::ports::{
    BOARD_CTRL_OPNA_ENABLE, BOARD_CTRL_OPNA_MASK, BOARD_ID_PC9801_86, MIXER_CH_OPNA,
    MIXER_CH_PCM86, PORT_BOARD_ID, PORT_PCM_CTRL, PORT_PCM_DATA, PORT_PCM_FORMAT, PORT_PIT_CH0,
    PORT_PIT_CH1, PORT_PIT_CH1_ALT, PORT_PIT_CH2, PORT_PIT_MODE, PORT_PIT_MODE_ALT, PORT_PPI_CTRL,
    PORT_PPI_PORT_C, PORT_VOLUME_STATUS,
};
use crate::volume::VolumeMixer;

/// Zero-allocation model of the NEC PC-9801-86 Sound Board and motherboard
/// 8253 PIT beeper.
///
/// Holds only register and resampler metadata (no inline 32 KiB FIFO array),
/// operating on a caller-supplied 32 KiB FIFO slice so it stays tiny on the
/// stack in `#![no_std]` builds. When the `alloc` feature is enabled, see
/// `Sound86BoardOwned` for a convenience wrapper that owns a heap-allocated
/// 32 KiB FIFO buffer.
///
/// Routes PC-98 I/O port reads/writes for:
/// - `0xA460`: Board ID (`0x40`) and OPNA extended bank enable/mask
/// - `0xA466`: Electronic volume mixer (write) and PCM FIFO status (read)
/// - `0xA468`: PCM FIFO control, rate selection, reset, and IRQ flag
/// - `0xA46A`: PCM format (8/16-bit, stereo/L/R) and IRQ watermark
/// - `0xA46C`: 32 KiB PCM FIFO ring-buffer data
/// - `0x35`: 8255 PPI Port C data register (read/write)
/// - `0x37`: 8255 PPI Port C bit-set/reset control register (write-only)
/// - `0x71`/`0x73`/`0x75`/`0x77`/`0x3FDB`/`0x3FDF`: 8253 PIT Channel 1 beeper
#[derive(Debug, Clone)]
pub struct Sound86Board {
    board_id: u8,
    board_ctrl: u8,
    volume: VolumeMixer,
    pcm: Pcm86,
    beeper: PitBeeper,
}

impl Default for Sound86Board {
    fn default() -> Self {
        Self::new()
    }
}

impl Sound86Board {
    /// Creates a new PC-9801-86 sound board with default ID `0x40` and a
    /// `2.4576 MHz` motherboard PIT clock.
    #[must_use]
    pub const fn new() -> Self {
        Self::with_config(BOARD_ID_PC9801_86, PitClock::Clock2457600Hz)
    }

    /// Creates a new PC-9801-86 sound board with a custom motherboard PIT clock.
    #[must_use]
    pub const fn with_pit_clock(clock: PitClock) -> Self {
        Self::with_config(BOARD_ID_PC9801_86, clock)
    }

    /// Creates a new PC-9801-86 sound board with a custom high-nibble board ID
    /// (e.g. `0x40` or `0x50`) and PIT clock.
    #[must_use]
    pub const fn with_config(board_id: u8, clock: PitClock) -> Self {
        Self {
            board_id: board_id & 0xF0,
            board_ctrl: 0,
            volume: VolumeMixer::new(),
            pcm: Pcm86::new(),
            beeper: PitBeeper::new(clock),
        }
    }

    /// Resets the board ID control bits, volume mixer, PCM FIFO pointers, and
    /// 8253 PIT beeper to power-on defaults (without zeroing backing FIFO RAM).
    pub fn reset(&mut self) {
        self.board_ctrl = 0;
        self.volume.reset();
        self.pcm.reset();
        self.beeper.reset();
    }

    /// Returns the board's high-nibble hardware ID (`0x40` by default).
    #[must_use]
    pub const fn board_id(&self) -> u8 {
        self.board_id
    }

    /// Returns `true` if the YM2608 OPNA extended bank (`0x18C`/`0x18E`) is
    /// unlocked (`0xA460` bit 0 == `1` and bit 1 == `0`).
    #[must_use]
    pub const fn opna_enabled(&self) -> bool {
        (self.board_ctrl & BOARD_CTRL_OPNA_ENABLE) != 0
            && (self.board_ctrl & BOARD_CTRL_OPNA_MASK) == 0
    }

    /// Returns `true` if OPN/OPNA access is masked via `0xA460` bit 1.
    #[must_use]
    pub const fn opna_masked(&self) -> bool {
        (self.board_ctrl & BOARD_CTRL_OPNA_MASK) != 0
    }

    /// Returns `true` if the 86-PCM FIFO has a pending watermark IRQ.
    #[must_use]
    pub const fn irq_pending(&self) -> bool {
        self.pcm.irq_pending()
    }

    /// Returns the number of bytes currently queued in the 32 KiB PCM FIFO.
    #[must_use]
    pub const fn fifo_bytes_used(&self) -> usize {
        self.pcm.bytes_used()
    }

    /// Returns `true` if the motherboard 8253 PIT beeper is currently unmuted.
    #[must_use]
    pub const fn beeper_enabled(&self) -> bool {
        self.beeper.is_enabled()
    }

    /// Returns a shared reference to the 8-channel electronic volume mixer.
    #[must_use]
    pub const fn volume(&self) -> &VolumeMixer {
        &self.volume
    }

    /// Returns a mutable reference to the 8-channel electronic volume mixer.
    pub fn volume_mut(&mut self) -> &mut VolumeMixer {
        &mut self.volume
    }

    /// Returns a shared reference to the 86-PCM FIFO engine.
    #[must_use]
    pub const fn pcm(&self) -> &Pcm86 {
        &self.pcm
    }

    /// Returns a mutable reference to the 86-PCM FIFO engine.
    pub fn pcm_mut(&mut self) -> &mut Pcm86 {
        &mut self.pcm
    }

    /// Returns a shared reference to the motherboard 8253 PIT beeper.
    #[must_use]
    pub const fn beeper(&self) -> &PitBeeper {
        &self.beeper
    }

    /// Returns a mutable reference to the motherboard 8253 PIT beeper.
    pub fn beeper_mut(&mut self) -> &mut PitBeeper {
        &mut self.beeper
    }

    /// Writes a byte directly into the caller-supplied PCM FIFO ring buffer
    /// (equivalent to writing port `0xA46C`).
    pub fn write_fifo(&mut self, fifo: &mut [u8], byte: u8) {
        self.pcm.write_fifo(fifo, byte);
    }

    /// Reads a byte directly from the caller-supplied PCM FIFO ring buffer
    /// (equivalent to reading port `0xA46C`).
    pub fn read_fifo(&mut self, fifo: &[u8]) -> u8 {
        self.pcm.read_fifo(fifo)
    }

    /// Writes a byte to a PC-98 hardware I/O port using a caller-supplied
    /// 32 KiB FIFO ring slice for port `0xA46C`.
    ///
    /// Unrecognized ports are safely ignored.
    pub fn write_port_with_fifo(&mut self, fifo: &mut [u8], port: u16, value: u8) {
        match port {
            PORT_BOARD_ID => {
                self.board_ctrl = value & (BOARD_CTRL_OPNA_ENABLE | BOARD_CTRL_OPNA_MASK);
            }
            PORT_VOLUME_STATUS => {
                self.volume.write(value);
            }
            PORT_PCM_CTRL => {
                self.pcm.write_ctrl(value);
            }
            PORT_PCM_FORMAT => {
                self.pcm.write_format_or_watermark(value);
            }
            PORT_PCM_DATA => {
                self.pcm.write_fifo(fifo, value);
            }
            PORT_PPI_PORT_C => {
                self.beeper.write_ppi_port_c(value);
            }
            PORT_PPI_CTRL => {
                self.beeper.write_ppi_ctrl(value);
            }
            PORT_PIT_CH1 | PORT_PIT_CH1_ALT => {
                self.beeper.write_ch1_counter(value);
            }
            PORT_PIT_MODE | PORT_PIT_MODE_ALT => {
                self.beeper.write_mode(value);
            }
            PORT_PIT_CH0 | PORT_PIT_CH2 => {
                // Non-audio PIT channels accepted without side effects.
            }
            _ => {}
        }
    }

    /// Reads a byte from a PC-98 hardware I/O port using a caller-supplied
    /// 32 KiB FIFO ring slice for port `0xA46C`.
    ///
    /// Write-only registers (such as PPI control port `0x37`) and unrecognized
    /// ports return `0xFF` (open bus).
    pub fn read_port_with_fifo(&mut self, fifo: &[u8], port: u16) -> u8 {
        match port {
            PORT_BOARD_ID => self.board_id | self.board_ctrl,
            PORT_VOLUME_STATUS => self.pcm.read_status(),
            PORT_PCM_CTRL => self.pcm.read_ctrl(),
            PORT_PCM_DATA => self.pcm.read_fifo(fifo),
            PORT_PPI_PORT_C => self.beeper.ppi_port_c(),
            PORT_PIT_CH1 | PORT_PIT_CH1_ALT => self.beeper.read_ch1_counter(),
            _ => 0xFF,
        }
    }

    /// Renders interleaved stereo signed 16-bit PCM (`[L0, R0, L1, R1, ...]`)
    /// at `sample_rate_hz` using a caller-supplied 32 KiB FIFO ring slice,
    /// mixing the 86-PCM FIFO (attenuated by mixer channel 5) and the
    /// motherboard 8253 PIT beeper.
    ///
    /// If `out.len()` is odd, the trailing single element is left untouched.
    pub fn render_stereo_with_fifo(&mut self, fifo: &[u8], out: &mut [i16], sample_rate_hz: u32) {
        let pcm_gain = self.volume.gain_q15(MIXER_CH_PCM86);
        for frame in out.chunks_exact_mut(2) {
            let (pcm_l, pcm_r) = self.pcm.next_sample(fifo, sample_rate_hz);
            let scaled_l = VolumeMixer::apply_gain_q15(pcm_gain, pcm_l);
            let scaled_r = VolumeMixer::apply_gain_q15(pcm_gain, pcm_r);
            let beep = self.beeper.next_sample(sample_rate_hz);

            frame[0] = scaled_l.saturating_add(beep);
            frame[1] = scaled_r.saturating_add(beep);
        }
    }

    /// Mixes an external interleaved stereo OPNA buffer (e.g., rendered by
    /// `ym-opn`) into `dst`, applying the board's `0xA466` channel 0 OPNA
    /// volume attenuation and saturating to `i16`.
    ///
    /// If `opna_masked()` is `true` or channel 0 is muted, `dst` is untouched.
    pub fn mix_with_opna(&self, dst: &mut [i16], opna_stereo: &[i16]) {
        if self.opna_masked() {
            return;
        }
        let gain = self.volume.gain_q15(MIXER_CH_OPNA);
        if gain == 0 {
            return;
        }
        let len = dst.len().min(opna_stereo.len());
        if gain == 32_768 {
            for i in 0..len {
                dst[i] = dst[i].saturating_add(opna_stereo[i]);
            }
        } else {
            let gain_i32 = gain as i32;
            for i in 0..len {
                let scaled = ((opna_stereo[i] as i32 * gain_i32) >> 15) as i16;
                dst[i] = dst[i].saturating_add(scaled);
            }
        }
    }
}

/// Convenience wrapper around [`Sound86Board`] that owns a heap-allocated
/// 32 KiB PCM FIFO buffer (`Box<[u8; 32768]>`), avoiding any 32 KiB stack
/// allocation while providing a zero-boilerplate `write_port` / `read_port` /
/// `render_stereo` API.
#[cfg(feature = "alloc")]
#[derive(Debug, Clone)]
pub struct Sound86BoardOwned {
    board: Sound86Board,
    fifo: Box<[u8; FIFO_CAPACITY]>,
}

#[cfg(feature = "alloc")]
impl Default for Sound86BoardOwned {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "alloc")]
impl Sound86BoardOwned {
    /// Allocates a 32 KiB FIFO buffer on the heap (without placing 32 KiB on
    /// the stack) and creates a new PC-9801-86 sound board with default ID
    /// `0x40` and a `2.4576 MHz` PIT clock.
    #[must_use]
    pub fn new() -> Self {
        Self::with_config(BOARD_ID_PC9801_86, PitClock::default())
    }

    /// Creates a new owned PC-9801-86 sound board with a custom PIT clock.
    #[must_use]
    pub fn with_pit_clock(clock: PitClock) -> Self {
        Self::with_config(BOARD_ID_PC9801_86, clock)
    }

    /// Creates a new owned PC-9801-86 sound board with a custom high-nibble
    /// board ID and PIT clock.
    #[must_use]
    pub fn with_config(board_id: u8, clock: PitClock) -> Self {
        let boxed_slice = alloc::vec![0u8; FIFO_CAPACITY].into_boxed_slice();
        let fifo: Box<[u8; FIFO_CAPACITY]> = match boxed_slice.try_into() {
            Ok(b) => b,
            Err(_) => unreachable!("Vec length is exactly FIFO_CAPACITY"),
        };
        Self {
            board: Sound86Board::with_config(board_id, clock),
            fifo,
        }
    }

    /// Resets the board registers, volume mixer, PCM FIFO pointers, and PIT
    /// beeper without zeroing the 32 KiB backing FIFO allocation.
    pub fn reset(&mut self) {
        self.board.reset();
    }

    /// Returns a shared reference to the underlying zero-allocation [`Sound86Board`].
    #[must_use]
    pub const fn board(&self) -> &Sound86Board {
        &self.board
    }

    /// Returns a mutable reference to the underlying zero-allocation [`Sound86Board`].
    pub fn board_mut(&mut self) -> &mut Sound86Board {
        &mut self.board
    }

    /// Returns a shared reference to the heap-allocated 32 KiB FIFO ring buffer.
    #[must_use]
    pub fn fifo(&self) -> &[u8; FIFO_CAPACITY] {
        &self.fifo
    }

    /// Returns a mutable reference to the heap-allocated 32 KiB FIFO ring buffer.
    pub fn fifo_mut(&mut self) -> &mut [u8; FIFO_CAPACITY] {
        &mut self.fifo
    }

    /// Returns the board's high-nibble hardware ID (`0x40` by default).
    #[must_use]
    pub const fn board_id(&self) -> u8 {
        self.board.board_id()
    }

    /// Returns `true` if the YM2608 OPNA extended bank (`0x18C`/`0x18E`) is unlocked.
    #[must_use]
    pub const fn opna_enabled(&self) -> bool {
        self.board.opna_enabled()
    }

    /// Returns `true` if OPN/OPNA access is masked via `0xA460` bit 1.
    #[must_use]
    pub const fn opna_masked(&self) -> bool {
        self.board.opna_masked()
    }

    /// Returns `true` if the 86-PCM FIFO has a pending watermark IRQ.
    #[must_use]
    pub const fn irq_pending(&self) -> bool {
        self.board.irq_pending()
    }

    /// Returns the number of bytes currently queued in the 32 KiB PCM FIFO.
    #[must_use]
    pub const fn fifo_bytes_used(&self) -> usize {
        self.board.fifo_bytes_used()
    }

    /// Returns `true` if the motherboard 8253 PIT beeper is currently unmuted.
    #[must_use]
    pub const fn beeper_enabled(&self) -> bool {
        self.board.beeper_enabled()
    }

    /// Returns a shared reference to the 8-channel electronic volume mixer.
    #[must_use]
    pub const fn volume(&self) -> &VolumeMixer {
        self.board.volume()
    }

    /// Returns a mutable reference to the 8-channel electronic volume mixer.
    pub fn volume_mut(&mut self) -> &mut VolumeMixer {
        self.board.volume_mut()
    }

    /// Returns a shared reference to the 86-PCM FIFO engine.
    #[must_use]
    pub const fn pcm(&self) -> &Pcm86 {
        self.board.pcm()
    }

    /// Returns a mutable reference to the 86-PCM FIFO engine.
    pub fn pcm_mut(&mut self) -> &mut Pcm86 {
        self.board.pcm_mut()
    }

    /// Returns a shared reference to the motherboard 8253 PIT beeper.
    #[must_use]
    pub const fn beeper(&self) -> &PitBeeper {
        self.board.beeper()
    }

    /// Returns a mutable reference to the motherboard 8253 PIT beeper.
    pub fn beeper_mut(&mut self) -> &mut PitBeeper {
        self.board.beeper_mut()
    }

    /// Writes a byte to a PC-98 hardware I/O port.
    pub fn write_port(&mut self, port: u16, value: u8) {
        self.board
            .write_port_with_fifo(self.fifo.as_mut_slice(), port, value);
    }

    /// Reads a byte from a PC-98 hardware I/O port.
    pub fn read_port(&mut self, port: u16) -> u8 {
        self.board.read_port_with_fifo(self.fifo.as_slice(), port)
    }

    /// Renders interleaved stereo signed 16-bit PCM (`[L0, R0, L1, R1, ...]`)
    /// at `sample_rate_hz`, mixing the 86-PCM FIFO and motherboard PIT beeper.
    pub fn render_stereo(&mut self, out: &mut [i16], sample_rate_hz: u32) {
        self.board
            .render_stereo_with_fifo(self.fifo.as_slice(), out, sample_rate_hz);
    }

    /// Mixes an external interleaved stereo OPNA buffer into `dst`, applying
    /// the board's `0xA466` channel 0 OPNA volume attenuation.
    pub fn mix_with_opna(&self, dst: &mut [i16], opna_stereo: &[i16]) {
        self.board.mix_with_opna(dst, opna_stereo);
    }
}

/// Saturating element-wise mix of two interleaved stereo `i16` buffers (`dst += src`).
pub fn mix_stereo_buffers(dst: &mut [i16], src: &[i16]) {
    let len = dst.len().min(src.len());
    for i in 0..len {
        dst[i] = dst[i].saturating_add(src[i]);
    }
}
