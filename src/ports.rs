//! Hardware I/O port addresses, register bitmasks, and timing constants for
//! the NEC PC-9801-86 Sound Board and motherboard 8253 PIT beeper.

/// PC-9801-86 Sound Board ID and OPNA extended-bank unlock register (`0xA460`).
///
/// - **Read:** Bits `[7:4]` identify the installed board (`0x40` for PC-9801-86);
///   bits `[1:0]` reflect the OPNA unlock and mask control bits.
/// - **Write:** Bit 0 enables the YM2608 OPNA extended bank (`0x18C`/`0x18E`);
///   bit 1 masks OPN/OPNA access.
pub const PORT_BOARD_ID: u16 = 0xA460;

/// PC-9801-86 electronic volume control (write) and FIFO status (read) (`0xA466`).
pub const PORT_VOLUME_STATUS: u16 = 0xA466;

/// PC-9801-86 PCM FIFO control register (`0xA468`).
pub const PORT_PCM_CTRL: u16 = 0xA468;

/// PC-9801-86 PCM format and IRQ watermark register (`0xA46A`).
pub const PORT_PCM_FORMAT: u16 = 0xA46A;

/// PC-9801-86 PCM FIFO data port (`0xA46C`).
pub const PORT_PCM_DATA: u16 = 0xA46C;

/// Motherboard Intel 8255 PPI Port C data port (`0x35`).
///
/// Bit 3 reflects the beeper mute gate (`0` = ON / unmuted, `1` = OFF / muted).
pub const PORT_PPI_PORT_C: u16 = 0x35;

/// Motherboard Intel 8255 PPI Port C bit-set/reset control port (`0x37`, write-only).
///
/// Writing `0x06` clears Port C bit 3 (beeper ON / unmuted); writing `0x07`
/// sets Port C bit 3 (beeper OFF / muted). Reading `0x37` returns open bus (`0xFF`).
pub const PORT_PPI_CTRL: u16 = 0x37;

/// Motherboard Intel 8253/8254 PIT Channel 0 counter port (`0x71`, system timer).
pub const PORT_PIT_CH0: u16 = 0x71;

/// Motherboard Intel 8253/8254 PIT Channel 1 counter port (`0x73`, beeper tone).
pub const PORT_PIT_CH1: u16 = 0x73;

/// Motherboard Intel 8253/8254 PIT Channel 2 counter port (`0x75`, RS-232C clock).
pub const PORT_PIT_CH2: u16 = 0x75;

/// Motherboard Intel 8253/8254 PIT mode/command port (`0x77`).
pub const PORT_PIT_MODE: u16 = 0x77;

/// Late-model PC-98 alias for PIT Channel 1 counter port (`0x3FDB`).
pub const PORT_PIT_CH1_ALT: u16 = 0x3FDB;

/// Late-model PC-98 alias for PIT mode/command port (`0x3FDF`).
pub const PORT_PIT_MODE_ALT: u16 = 0x3FDF;

/// High-nibble board ID for a standard NEC PC-9801-86 Sound Board (`0x40`).
pub const BOARD_ID_PC9801_86: u8 = 0x40;

/// High-nibble board ID for a PC-9801-86 board with integrated Mate/9821 variant (`0x50`).
pub const BOARD_ID_PC9801_86_ALT: u8 = 0x50;

/// Bit 0 of `0xA460`: enables YM2608 OPNA extended register bank (`0x18C`/`0x18E`).
pub const BOARD_CTRL_OPNA_ENABLE: u8 = 0x01;

/// Bit 1 of `0xA460`: masks YM2203/YM2608 OPN/OPNA access.
pub const BOARD_CTRL_OPNA_MASK: u8 = 0x02;

/// Bit 7 of `0xA466` readback: FIFO is full (32,768 bytes queued).
pub const STATUS_FIFO_FULL: u8 = 0x80;

/// Bit 6 of `0xA466` readback: FIFO is empty (0 bytes queued).
pub const STATUS_FIFO_EMPTY: u8 = 0x40;

/// Bit 5 of `0xA466` readback: FIFO / DAC engine is active (busy).
pub const STATUS_FIFO_BUSY: u8 = 0x20;

/// Bit 0 of `0xA466` readback: internal L/R clock phase toggle.
pub const STATUS_LR_CLOCK: u8 = 0x01;

/// Bit 7 of `0xA468`: PCM FIFO play/record enable (`1` = active, `0` = stopped).
pub const PCM_CTRL_PLAY: u8 = 0x80;

/// Bit 6 of `0xA468`: FIFO transfer direction (`0` = playback, `1` = record).
pub const PCM_CTRL_RECORD: u8 = 0x40;

/// Bit 5 of `0xA468`: FIFO watermark IRQ enable (`1` = enabled).
pub const PCM_CTRL_IRQ_ENABLE: u8 = 0x20;

/// Bit 4 of `0xA468`: FIFO watermark IRQ pending flag (write `0` to clear).
pub const PCM_CTRL_IRQ_FLAG: u8 = 0x10;

/// Bit 3 of `0xA468`: FIFO reset strobe (`1` = clear pointers and contents).
pub const PCM_CTRL_RESET: u8 = 0x08;

/// Bits `[2:0]` of `0xA468`: hardware sample-rate selector mask.
pub const PCM_CTRL_RATE_MASK: u8 = 0x07;

/// Bit 6 of `0xA46A` (when `0xA468` bit 5 == `0`): `0` = 16-bit signed big-endian, `1` = 8-bit signed.
pub const PCM_FMT_8BIT: u8 = 0x40;

/// Bits `[5:4]` of `0xA46A` (when `0xA468` bit 5 == `0`): channel routing mask.
pub const PCM_FMT_CH_MASK: u8 = 0x30;

/// Bits `[5:4]` of `0xA46A` = `0b11` (`0x30`): interleaved stereo (L then R).
pub const PCM_FMT_CH_STEREO: u8 = 0x30;

/// Bits `[5:4]` of `0xA46A` = `0b10` (`0x20`): mono left channel only.
pub const PCM_FMT_CH_LEFT: u8 = 0x20;

/// Bits `[5:4]` of `0xA46A` = `0b01` (`0x10`): mono right channel only.
pub const PCM_FMT_CH_RIGHT: u8 = 0x10;

/// Bits `[5:4]` of `0xA46A` = `0b00` (`0x00`): both channels muted.
pub const PCM_FMT_CH_MUTED: u8 = 0x00;

/// Capacity of the PC-9801-86 PCM FIFO ring buffer in bytes (32 KiB).
pub const FIFO_CAPACITY: usize = 32_768;

/// Granularity of the PCM FIFO IRQ watermark threshold in bytes.
pub const WATERMARK_UNIT_BYTES: usize = 128;

/// The eight hardware PCM sample rates supported by `0xA468` bits `[2:0]`,
/// rounded to the nearest integer Hz.
pub const PCM_SAMPLE_RATES_HZ: [u32; 8] =
    [44_100, 33_075, 22_050, 16_538, 11_025, 8_269, 5_513, 4_134];

/// Exact hardware PCM sample rates scaled by 8 (i.e., in units of `1/8 Hz`).
///
/// Every PC-9801-86 divider produces an exact multiple of `1/8 Hz`:
/// `44100`, `33075`, `22050`, `16537.5`, `11025`, `8268.75`, `5512.5`, `4134.375`.
pub const PCM_SAMPLE_RATES_EIGHTHS_HZ: [u32; 8] = [
    352_800, 264_600, 176_400, 132_300, 88_200, 66_150, 44_100, 33_075,
];

/// Mixer channel index for YM2608 OPNA FM/SSG output (`0xA466` bits `[7:5] == 0`).
pub const MIXER_CH_OPNA: u8 = 0;

/// Mixer channel index for CD-DA input (`0xA466` bits `[7:5] == 1`).
pub const MIXER_CH_CDDA: u8 = 1;

/// Mixer channel index for Line input (`0xA466` bits `[7:5] == 2`).
pub const MIXER_CH_LINE: u8 = 2;

/// Mixer channel index for FM/SSG auxiliary (`0xA466` bits `[7:5] == 3`).
pub const MIXER_CH_FM_AUX: u8 = 3;

/// Mixer channel index for Microphone input (`0xA466` bits `[7:5] == 4`).
pub const MIXER_CH_MIC: u8 = 4;

/// Mixer channel index for 86-PCM FIFO DAC output (`0xA466` bits `[7:5] == 5`).
pub const MIXER_CH_PCM86: u8 = 5;

/// PPI Port C bit 3 mask: when `0`, motherboard beeper is ON; when `1`, muted.
pub const PPI_PORTC_BEEP_MUTE: u8 = 0x08;
