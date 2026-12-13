use core::mem::size_of;

use pc98_sound86::ports::{
    BOARD_CTRL_OPNA_ENABLE, BOARD_CTRL_OPNA_MASK, BOARD_ID_PC9801_86, BOARD_ID_PC9801_86_ALT,
    FIFO_CAPACITY, MIXER_CH_OPNA, MIXER_CH_PCM86, PCM_CTRL_IRQ_ENABLE, PCM_CTRL_IRQ_FLAG,
    PCM_CTRL_PLAY, PCM_CTRL_RECORD, PCM_CTRL_RESET, PCM_SAMPLE_RATES_HZ, PORT_BOARD_ID,
    PORT_PCM_CTRL, PORT_PCM_DATA, PORT_PCM_FORMAT, PORT_PIT_CH1, PORT_PIT_CH1_ALT, PORT_PIT_MODE,
    PORT_PIT_MODE_ALT, PORT_PPI_CTRL, PORT_PPI_PORT_C, PORT_VOLUME_STATUS, PPI_PORTC_BEEP_MUTE,
    STATUS_FIFO_BUSY, STATUS_FIFO_EMPTY, STATUS_FIFO_FULL,
};
use pc98_sound86::{
    mix_stereo_buffers, Pcm86, PcmBitDepth, PcmChannels, PcmFormat, PitClock, Sound86Board,
    DEFAULT_BEEPER_AMPLITUDE,
};

#[cfg(feature = "alloc")]
use pc98_sound86::Sound86BoardOwned;

/// Helper that pairs a zero-allocation `Sound86Board` with a heap-backed 32 KiB
/// FIFO slice so all tests run identically under both default and
/// `--no-default-features` (`no_std`) library builds without putting 32 KiB on
/// the test thread stack.
struct TestBoard {
    board: Sound86Board,
    fifo: Vec<u8>,
}

impl TestBoard {
    fn new() -> Self {
        Self {
            board: Sound86Board::new(),
            fifo: vec![0u8; FIFO_CAPACITY],
        }
    }

    fn with_config(board_id: u8, clock: PitClock) -> Self {
        Self {
            board: Sound86Board::with_config(board_id, clock),
            fifo: vec![0u8; FIFO_CAPACITY],
        }
    }

    fn write_port(&mut self, port: u16, value: u8) {
        self.board.write_port_with_fifo(&mut self.fifo, port, value);
    }

    fn read_port(&mut self, port: u16) -> u8 {
        self.board.read_port_with_fifo(&self.fifo, port)
    }

    fn render_stereo(&mut self, out: &mut [i16], sample_rate_hz: u32) {
        self.board
            .render_stereo_with_fifo(&self.fifo, out, sample_rate_hz);
    }
}

#[test]
fn structs_stay_small_on_stack() {
    assert!(
        size_of::<Pcm86>() <= 256,
        "Pcm86 is too large for stack: {} bytes",
        size_of::<Pcm86>()
    );
    assert!(
        size_of::<Sound86Board>() <= 256,
        "Sound86Board is too large for stack: {} bytes",
        size_of::<Sound86Board>()
    );
    #[cfg(feature = "alloc")]
    assert!(
        size_of::<Sound86BoardOwned>() <= 256,
        "Sound86BoardOwned is too large for stack: {} bytes",
        size_of::<Sound86BoardOwned>()
    );
}

#[test]
fn board_id_detection_and_opna_unlock_sequence() {
    let mut tb = TestBoard::new();

    // Power-on state: PC-9801-86 ID 0x40, OPNA extended bank disabled, unmasked.
    let probe = tb.read_port(PORT_BOARD_ID);
    assert_eq!(probe & 0xF0, BOARD_ID_PC9801_86);
    assert_eq!(probe, 0x40);
    assert!(!tb.board.opna_enabled());
    assert!(!tb.board.opna_masked());

    // Retail probe sequence: (in(0xA460) & 0xF0) == 0x40 -> out(0xA460, 0x41)
    if (probe & 0xF0) == 0x40 {
        tb.write_port(PORT_BOARD_ID, 0x41);
    }
    assert!(tb.board.opna_enabled());
    assert!(!tb.board.opna_masked());
    assert_eq!(tb.read_port(PORT_BOARD_ID), 0x41);

    // Masking OPN/OPNA via bit 1 disables OPNA access even if bit 0 is set.
    tb.write_port(
        PORT_BOARD_ID,
        0x40 | BOARD_CTRL_OPNA_ENABLE | BOARD_CTRL_OPNA_MASK,
    );
    assert!(tb.board.opna_masked());
    assert!(!tb.board.opna_enabled());
    assert_eq!(tb.read_port(PORT_BOARD_ID), 0x43);

    // Custom high-nibble board ID (0x50) is preserved across writes.
    let mut alt = TestBoard::with_config(BOARD_ID_PC9801_86_ALT, PitClock::Clock1996800Hz);
    alt.write_port(PORT_BOARD_ID, 0x01);
    assert_eq!(alt.read_port(PORT_BOARD_ID), 0x51);
    assert!(alt.board.opna_enabled());
}

#[test]
fn pcm86_format_0x32_and_0x72_do_not_clobber_watermark() {
    let mut tb = TestBoard::new();

    // Configure a 2048-byte watermark while IRQ_ENABLE == 1: (15 + 1) * 128 = 2048.
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_IRQ_ENABLE);
    tb.write_port(PORT_PCM_FORMAT, 15);
    assert_eq!(tb.board.pcm().irq_watermark_bytes(), 2_048);

    // Clear IRQ_ENABLE to write DAC format register (0xA46A).
    tb.write_port(PORT_PCM_CTRL, 0x00);

    // Standard PC-98 0x32: bit 6 = 0 (16-bit), bits [5:4] = 11 (Stereo), low bits = 0x2.
    tb.write_port(PORT_PCM_FORMAT, 0x32);
    assert_eq!(
        tb.board.pcm().format(),
        PcmFormat {
            bit_depth: PcmBitDepth::Bits16,
            channels: PcmChannels::Stereo,
        }
    );
    assert_eq!(
        tb.board.pcm().irq_watermark_bytes(),
        2_048,
        "0x32 format write must not clobber irq_watermark_bytes"
    );

    // Standard PC-98 0x72: bit 6 = 1 (8-bit), bits [5:4] = 11 (Stereo), low bits = 0x2.
    tb.write_port(PORT_PCM_FORMAT, 0x72);
    assert_eq!(
        tb.board.pcm().format(),
        PcmFormat {
            bit_depth: PcmBitDepth::Bits8,
            channels: PcmChannels::Stereo,
        }
    );
    assert_eq!(
        tb.board.pcm().irq_watermark_bytes(),
        2_048,
        "0x72 format write must not clobber irq_watermark_bytes"
    );

    // Verify mono Left (0x20), mono Right (0x10), and Muted (0x00) bit decoding.
    tb.write_port(PORT_PCM_FORMAT, 0x20);
    assert_eq!(
        tb.board.pcm().format(),
        PcmFormat {
            bit_depth: PcmBitDepth::Bits16,
            channels: PcmChannels::Left,
        }
    );
    tb.write_port(PORT_PCM_FORMAT, 0x10);
    assert_eq!(
        tb.board.pcm().format(),
        PcmFormat {
            bit_depth: PcmBitDepth::Bits16,
            channels: PcmChannels::Right,
        }
    );
    tb.write_port(PORT_PCM_FORMAT, 0x40);
    assert_eq!(
        tb.board.pcm().format(),
        PcmFormat {
            bit_depth: PcmBitDepth::Bits8,
            channels: PcmChannels::Muted,
        }
    );
    assert_eq!(tb.board.pcm().irq_watermark_bytes(), 2_048);
}

#[test]
fn pcm86_16bit_stereo_big_endian_streaming() {
    let mut tb = TestBoard::new();

    // 44.1 kHz, IRQ disabled while setting format.
    tb.write_port(PORT_PCM_CTRL, 0x00);
    // Standard PC-98 16-bit stereo (`0x32`: bit 6 = 0, bits [5:4] = 11).
    tb.write_port(PORT_PCM_FORMAT, 0x32);
    // Channel 5 (86-PCM), 0 dB attenuation.
    tb.write_port(PORT_VOLUME_STATUS, MIXER_CH_PCM86 << 5);

    let frames: [(i16, i16); 4] = [
        (0x1234, -0x5678),
        (i16::MAX, i16::MIN),
        (-1, 1),
        (12_345, -23_456),
    ];

    for (l, r) in frames {
        for b in l.to_be_bytes() {
            tb.write_port(PORT_PCM_DATA, b);
        }
        for b in r.to_be_bytes() {
            tb.write_port(PORT_PCM_DATA, b);
        }
    }
    assert_eq!(tb.board.fifo_bytes_used(), 16);

    // Start playback at 44.1 kHz and render 4 stereo frames at 44.1 kHz (1:1).
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY);
    let status = tb.read_port(PORT_VOLUME_STATUS);
    assert_eq!(status & STATUS_FIFO_EMPTY, 0);
    assert_ne!(status & STATUS_FIFO_BUSY, 0);

    let mut out = [0i16; 8];
    tb.render_stereo(&mut out, 44_100);
    assert_eq!(
        out,
        [0x1234, -0x5678, i16::MAX, i16::MIN, -1, 1, 12_345, -23_456]
    );
    assert_eq!(tb.board.fifo_bytes_used(), 0);
    assert_ne!(tb.read_port(PORT_VOLUME_STATUS) & STATUS_FIFO_EMPTY, 0);
}

#[test]
fn pcm86_8bit_mono_left_and_right_streaming() {
    let mut tb = TestBoard::new();

    // 8-bit Left-only: bit 6 = 1 (0x40), bits [5:4] = 10 (0x20) -> 0x60.
    tb.write_port(PORT_PCM_CTRL, 0x00);
    tb.write_port(PORT_PCM_FORMAT, 0x60);
    assert_eq!(
        tb.board.pcm().format(),
        PcmFormat {
            bit_depth: PcmBitDepth::Bits8,
            channels: PcmChannels::Left,
        }
    );

    let samples_i8: [i8; 3] = [64, -32, 127];
    for s in samples_i8 {
        tb.write_port(PORT_PCM_DATA, s as u8);
    }

    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY);
    let mut out = [0i16; 6];
    tb.render_stereo(&mut out, 44_100);
    assert_eq!(out, [64 << 8, 0, (-32i16) << 8, 0, 127 << 8, 0]);

    // 8-bit Right-only: bit 6 = 1 (0x40), bits [5:4] = 01 (0x10) -> 0x50.
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_RESET);
    tb.write_port(PORT_PCM_FORMAT, 0x50);
    tb.write_port(PORT_PCM_DATA, (-64i8) as u8);
    tb.write_port(PORT_PCM_DATA, 40u8);
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY);

    let mut out_r = [0i16; 4];
    tb.render_stereo(&mut out_r, 44_100);
    assert_eq!(out_r, [0, (-64i16) << 8, 0, 40 << 8]);
}

#[test]
fn pcm86_all_eight_hardware_sample_rates() {
    let expected_rates = [44_100, 33_075, 22_050, 16_538, 11_025, 8_269, 5_513, 4_134];
    assert_eq!(PCM_SAMPLE_RATES_HZ, expected_rates);

    for (idx, &expected_hz) in expected_rates.iter().enumerate() {
        let mut tb = TestBoard::new();
        // 8-bit mono left (0x60) -> 1 byte per hardware PCM frame.
        tb.write_port(PORT_PCM_CTRL, idx as u8);
        tb.write_port(PORT_PCM_FORMAT, 0x60);
        assert_eq!(tb.board.pcm().sample_rate_hz(), expected_hz);

        // Queue 16 KiB of non-zero bytes.
        let queued = 16_384usize;
        for i in 0..queued {
            tb.write_port(PORT_PCM_DATA, ((i % 100) as u8).wrapping_add(1));
        }

        // Render 0.25 seconds at 44,100 Hz (11,025 stereo output samples).
        tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY | (idx as u8));
        let mut buf = [0i16; 22_050];
        tb.render_stereo(&mut buf, 44_100);

        let consumed = queued - tb.board.fifo_bytes_used();
        let expected_consumed = (expected_hz as usize) / 4;
        let diff = consumed.abs_diff(expected_consumed);
        assert!(
            diff <= 2,
            "rate idx {idx} ({expected_hz} Hz): consumed {consumed}, expected ~{expected_consumed}"
        );
    }
}

#[test]
fn pcm86_watermark_irq_trigger_clear_and_no_spurious_relatch() {
    let mut tb = TestBoard::new();

    // Configure 16-bit stereo format (4 bytes/frame) while IRQ_ENABLE == 0.
    tb.write_port(PORT_PCM_CTRL, 0x00);
    tb.write_port(PORT_PCM_FORMAT, 0x32);

    // Queue 260 bytes (65 stereo 16-bit frames) before enabling IRQ.
    for _ in 0..260 {
        tb.write_port(PORT_PCM_DATA, 0x10);
    }

    // Enable IRQ (used=260 >= default 128 watermark -> no IRQ yet) and set
    // watermark = (1 + 1) * 128 = 256 bytes via 0xA46A while IRQ_ENABLE == 1.
    tb.write_port(
        PORT_PCM_CTRL,
        PCM_CTRL_PLAY | PCM_CTRL_IRQ_ENABLE | PCM_CTRL_IRQ_FLAG,
    );
    tb.write_port(PORT_PCM_FORMAT, 0x01);
    assert_eq!(tb.board.pcm().irq_watermark_bytes(), 256);
    assert!(!tb.board.irq_pending());

    // Render 1 frame (4 bytes) -> 256 bytes left (not strictly below 256 yet).
    let mut one_frame = [0i16; 2];
    tb.render_stereo(&mut one_frame, 44_100);
    assert_eq!(tb.board.fifo_bytes_used(), 256);
    assert!(!tb.board.irq_pending());

    // Render 1 more frame (4 bytes) -> 252 bytes left (< 256) -> IRQ fires!
    tb.render_stereo(&mut one_frame, 44_100);
    assert_eq!(tb.board.fifo_bytes_used(), 252);
    assert!(tb.board.irq_pending());
    assert_ne!(tb.read_port(PORT_PCM_CTRL) & PCM_CTRL_IRQ_FLAG, 0);

    // Writing 0xA468 with bit 4 == 1 preserves the pending IRQ flag.
    tb.write_port(
        PORT_PCM_CTRL,
        PCM_CTRL_PLAY | PCM_CTRL_IRQ_ENABLE | PCM_CTRL_IRQ_FLAG,
    );
    assert!(tb.board.irq_pending());

    // ISR clears the IRQ flag by writing 0xA468 with bit 4 == 0.
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY | PCM_CTRL_IRQ_ENABLE);
    assert!(!tb.board.irq_pending());
    assert_eq!(tb.read_port(PORT_PCM_CTRL) & PCM_CTRL_IRQ_FLAG, 0);

    // Rendering additional frames while still below watermark must NOT re-latch
    // IRQ until the FIFO is refilled above watermark or IRQ is re-armed.
    tb.render_stereo(&mut one_frame, 44_100);
    assert_eq!(tb.board.fifo_bytes_used(), 248);
    assert!(
        !tb.board.irq_pending(),
        "must not re-latch IRQ on every sample after ISR clears bit 4"
    );

    // Refill FIFO to 256 bytes (at watermark) -> re-arms watermark IRQ.
    for _ in 0..8 {
        tb.write_port(PORT_PCM_DATA, 0x10);
    }
    assert_eq!(tb.board.fifo_bytes_used(), 256);
    assert!(!tb.board.irq_pending());

    // Draining below watermark again triggers IRQ once more.
    tb.render_stereo(&mut one_frame, 44_100);
    assert_eq!(tb.board.fifo_bytes_used(), 252);
    assert!(tb.board.irq_pending());

    // Clear IRQ, then raise watermark to 2048 bytes while used (252) < 2048 -> triggers.
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY | PCM_CTRL_IRQ_ENABLE);
    assert!(!tb.board.irq_pending());
    tb.write_port(PORT_PCM_FORMAT, 15);
    assert_eq!(tb.board.pcm().irq_watermark_bytes(), 2_048);
    assert_eq!(tb.board.pcm().format(), PcmFormat::default());
    assert!(tb.board.irq_pending());

    // Disabling then re-enabling IRQ while used < watermark re-arms and triggers.
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY);
    assert!(!tb.board.irq_pending());
    tb.write_port(
        PORT_PCM_CTRL,
        PCM_CTRL_PLAY | PCM_CTRL_IRQ_ENABLE | PCM_CTRL_IRQ_FLAG,
    );
    assert!(tb.board.irq_pending());
}

#[test]
fn pcm86_ring_buffer_wraparound_overflow_and_underflow_safety() {
    let mut tb = TestBoard::new();
    // 8-bit mono left (0x60 -> 1 byte/frame), 44.1 kHz.
    tb.write_port(PORT_PCM_CTRL, 0x00);
    tb.write_port(PORT_PCM_FORMAT, 0x60);

    // Fill the entire 32 KiB FIFO plus 16 overflow bytes.
    for i in 0..(FIFO_CAPACITY + 16) {
        tb.write_port(PORT_PCM_DATA, (i & 0x7F) as u8);
    }
    assert_eq!(tb.board.fifo_bytes_used(), FIFO_CAPACITY);
    assert_eq!(tb.board.pcm().overflow_count(), 16);
    assert_ne!(tb.read_port(PORT_VOLUME_STATUS) & STATUS_FIFO_FULL, 0);

    // Drain 20,000 bytes via playback, then write 20,000 more bytes to force
    // ring-buffer wraparound across the 32,768-byte boundary.
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY);
    let mut chunk = [0i16; 200]; // 100 stereo frames per iteration
    for _ in 0..200 {
        tb.render_stereo(&mut chunk, 44_100);
    }
    assert_eq!(tb.board.fifo_bytes_used(), FIFO_CAPACITY - 20_000);

    // Push 20,000 bytes wrapping around the ring buffer.
    for i in 0..20_000usize {
        tb.write_port(PORT_PCM_DATA, ((i % 50) as u8).wrapping_add(10));
    }
    assert_eq!(tb.board.fifo_bytes_used(), FIFO_CAPACITY);

    // Record-mode readback drains safely, including past empty (underflow).
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_RECORD);
    let first = tb.read_port(PORT_PCM_DATA);
    assert_eq!(first, (20_000 & 0x7F) as u8);

    // Reset FIFO and verify underflow during playback produces silence safely.
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_RESET);
    assert_eq!(tb.board.fifo_bytes_used(), 0);
    assert_eq!(tb.read_port(PORT_PCM_DATA), 0);

    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY);
    let mut silence = [99i16; 8];
    tb.render_stereo(&mut silence, 44_100);
    assert_eq!(silence, [0; 8]);
    assert_eq!(tb.board.pcm().underflow_count(), 4);
}

#[test]
fn volume_attenuation_bit4_ignored_and_opna_mixing() {
    let mut tb = TestBoard::new();
    tb.write_port(PORT_BOARD_ID, 0x41); // Unlock OPNA
    tb.write_port(PORT_PCM_CTRL, 0x00);
    tb.write_port(PORT_PCM_FORMAT, 0x32); // 16-bit stereo

    // Bit 4 (0x10) on port 0xA466 is ignored per real PC-9801-86 hardware.
    tb.write_port(PORT_VOLUME_STATUS, (MIXER_CH_PCM86 << 5) | 0x10);
    assert!(!tb.board.volume().is_muted(MIXER_CH_PCM86));
    assert_eq!(tb.board.volume().gain_q15(MIXER_CH_PCM86), 32_768);

    // Push 2 stereo 16-bit frames of (16000, -16000).
    for _ in 0..2 {
        for b in 16_000i16.to_be_bytes() {
            tb.write_port(PORT_PCM_DATA, b);
        }
        for b in (-16_000i16).to_be_bytes() {
            tb.write_port(PORT_PCM_DATA, b);
        }
    }

    // Attenuate 86-PCM (channel 5) by step 4 (~ -6.0 dB => roughly half amplitude).
    tb.write_port(PORT_VOLUME_STATUS, (MIXER_CH_PCM86 << 5) | 4);
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY);
    let mut out = [0i16; 2];
    tb.render_stereo(&mut out, 44_100);
    assert!(out[0] > 7_500 && out[0] < 8_500, "got {}", out[0]);
    assert!(out[1] < -7_500 && out[1] > -8_500, "got {}", out[1]);

    // Mute 86-PCM (attenuation 0x0F).
    tb.write_port(PORT_VOLUME_STATUS, (MIXER_CH_PCM86 << 5) | 0x0F);
    assert!(tb.board.volume().is_muted(MIXER_CH_PCM86));
    let mut muted = [1i16; 2];
    tb.render_stereo(&mut muted, 44_100);
    assert_eq!(muted, [0, 0]);

    // Mix with external OPNA stereo buffer using saturating addition.
    let mut mix = [20_000i16, -20_000, 1_000, -1_000];
    let opna = [20_000i16, -20_000, 500, -500];
    tb.board.mix_with_opna(&mut mix, &opna);
    assert_eq!(mix, [i16::MAX, i16::MIN, 1_500, -1_500]);

    // Attenuated OPNA mixing (step 4 -> ~half).
    tb.write_port(PORT_VOLUME_STATUS, (MIXER_CH_OPNA << 5) | 4);
    let mut mix_atten = [0i16, 0];
    tb.board.mix_with_opna(&mut mix_atten, &[16_000, -16_000]);
    assert!(mix_atten[0] > 7_500 && mix_atten[0] < 8_500);
    assert!(mix_atten[1] < -7_500 && mix_atten[1] > -8_500);

    // Muting OPNA channel 0 suppresses OPNA contribution.
    tb.write_port(PORT_VOLUME_STATUS, (MIXER_CH_OPNA << 5) | 0x0F);
    let mut mix2 = [100i16, -100];
    tb.board.mix_with_opna(&mut mix2, &[5_000, -5_000]);
    assert_eq!(mix2, [100, -100]);

    // Standalone buffer mixer helper.
    let mut dst = [30_000i16, -30_000];
    mix_stereo_buffers(&mut dst, &[10_000, -10_000]);
    assert_eq!(dst, [i16::MAX, i16::MIN]);
}

#[test]
fn ppi_port_c_reads_on_0x35_and_0x37_is_write_only() {
    let mut tb = TestBoard::new();

    // Power-on: Port C bit 3 set (muted). Port 0x35 reads Port C; 0x37 is write-only (0xFF).
    assert_eq!(tb.read_port(PORT_PPI_PORT_C), PPI_PORTC_BEEP_MUTE);
    assert_eq!(tb.read_port(PORT_PPI_CTRL), 0xFF);

    // Unmute via BSR control port 0x37 (0x06 clears bit 3).
    tb.write_port(PORT_PPI_CTRL, 0x06);
    assert_eq!(tb.read_port(PORT_PPI_PORT_C) & PPI_PORTC_BEEP_MUTE, 0);
    assert_eq!(tb.read_port(PORT_PPI_CTRL), 0xFF);

    // Mute via BSR control port 0x37 (0x07 sets bit 3).
    tb.write_port(PORT_PPI_CTRL, 0x07);
    assert_ne!(tb.read_port(PORT_PPI_PORT_C) & PPI_PORTC_BEEP_MUTE, 0);
    assert_eq!(tb.read_port(PORT_PPI_CTRL), 0xFF);

    // Direct write to Port C (0x35) updates the latch and reflects on readback.
    tb.write_port(PORT_PPI_PORT_C, 0x00);
    assert!(tb.board.beeper_enabled());
    assert_eq!(tb.read_port(PORT_PPI_PORT_C), 0x00);
}

#[test]
fn pit_beeper_frequency_generation_and_ppi_gating() {
    let mut tb = TestBoard::new();

    // Default state: muted via PPI Port C bit 3.
    assert!(!tb.board.beeper_enabled());
    let mut silent = [123i16; 16];
    tb.render_stereo(&mut silent, 44_100);
    assert_eq!(silent, [0; 16]);

    // Program PIT Channel 1: mode 0x76 (Ch1, LSB+MSB, Mode 3 square wave).
    // Divisor = 2458 -> 2,457,600 / 2458 ≈ 1000 Hz.
    tb.write_port(PORT_PIT_MODE, 0x76);
    let div: u16 = 2_458;
    tb.write_port(PORT_PIT_CH1, (div & 0xFF) as u8);
    tb.write_port(PORT_PIT_CH1, (div >> 8) as u8);
    assert_eq!(tb.board.beeper().divisor(), div);
    assert_eq!(tb.board.beeper().frequency_hz(), 1_000);

    // Unmute beeper via PPI Port C bit 3 reset (0x06).
    tb.write_port(PORT_PPI_CTRL, 0x06);
    assert!(tb.board.beeper_enabled());

    // Render 100 ms (4,410 stereo frames = 8,820 samples) at 44.1 kHz.
    let mut out = [0i16; 8_820];
    tb.render_stereo(&mut out, 44_100);

    // Verify stereo symmetry, exact +/- DEFAULT_BEEPER_AMPLITUDE levels, and
    // ~100 full cycles (~200 polarity transitions) in 100 ms at 1000 Hz.
    let mut transitions = 0usize;
    let mut prev = out[0];
    for frame in out.chunks_exact(2) {
        assert_eq!(frame[0], frame[1]);
        assert_eq!(frame[0].abs(), DEFAULT_BEEPER_AMPLITUDE);
        if frame[0] != prev {
            transitions += 1;
            prev = frame[0];
        }
    }
    assert!(
        (198..=202).contains(&transitions),
        "expected ~200 half-cycle transitions for 1000 Hz over 100 ms, got {transitions}"
    );

    // Ultrasonic high-frequency divisor (div = 1 -> exercises div/mod fallback safely).
    tb.write_port(PORT_PIT_MODE, 0x76);
    tb.write_port(PORT_PIT_CH1, 0x01);
    tb.write_port(PORT_PIT_CH1, 0x00);
    let mut ultra = [0i16; 16];
    tb.render_stereo(&mut ultra, 44_100);
    for frame in ultra.chunks_exact(2) {
        assert_eq!(frame[0], frame[1]);
        assert_eq!(frame[0].abs(), DEFAULT_BEEPER_AMPLITUDE);
    }

    // Verify late-model alias ports (0x3FDF / 0x3FDB) and 1.9968 MHz PIT clock.
    tb.board.beeper_mut().set_clock(PitClock::Clock1996800Hz);
    tb.write_port(PORT_PIT_MODE_ALT, 0x76);
    let div_8mhz: u16 = 1_997; // 1,996,800 / 1997 ≈ 1000 Hz
    tb.write_port(PORT_PIT_CH1_ALT, (div_8mhz & 0xFF) as u8);
    tb.write_port(PORT_PIT_CH1_ALT, (div_8mhz >> 8) as u8);
    assert_eq!(tb.board.beeper().frequency_hz(), 1_000);

    // Mute beeper via PPI Port C bit 3 set (0x07).
    tb.write_port(PORT_PPI_CTRL, 0x07);
    assert!(!tb.board.beeper_enabled());
    let mut after_mute = [1i16; 16];
    tb.render_stereo(&mut after_mute, 44_100);
    assert_eq!(after_mute, [0; 16]);
}

#[test]
fn reset_restores_all_subsystems() {
    let mut tb = TestBoard::new();
    tb.write_port(PORT_BOARD_ID, 0x41);
    tb.write_port(PORT_PPI_CTRL, 0x06);
    tb.write_port(PORT_PCM_DATA, 0x55);
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY | PCM_CTRL_IRQ_ENABLE);

    tb.board.reset();
    assert!(!tb.board.opna_enabled());
    assert!(!tb.board.beeper_enabled());
    assert!(!tb.board.irq_pending());
    assert_eq!(tb.board.fifo_bytes_used(), 0);
    assert_eq!(tb.read_port(PORT_BOARD_ID), 0x40);
}

#[test]
fn pit_divisor_zero_readback_and_combined_pcm_beeper_mix() {
    let mut tb = TestBoard::new();

    // Divisor 0 represents 65536 on the Intel 8253/8254 PIT.
    tb.write_port(PORT_PIT_MODE, 0x76);
    tb.write_port(PORT_PIT_CH1, 0x00);
    tb.write_port(PORT_PIT_CH1, 0x00);
    assert_eq!(tb.board.beeper().effective_divisor(), 65_536);
    assert_eq!(tb.board.beeper().frequency_hz(), 38); // 2,457,600 / 65,536 = 37.5 -> 38 Hz

    // Counter latch + LSB/MSB readback on 0x73.
    tb.write_port(PORT_PIT_MODE, 0x76);
    tb.write_port(PORT_PIT_CH1, 0x34);
    tb.write_port(PORT_PIT_CH1, 0x12);
    tb.write_port(PORT_PIT_MODE, 0x40); // Latch Ch1
    assert_eq!(tb.read_port(PORT_PIT_CH1), 0x34);
    assert_eq!(tb.read_port(PORT_PIT_CH1), 0x12);

    // Combine 8-bit stereo 86-PCM (0x72) + unmuted PIT beeper in render_stereo.
    tb.write_port(PORT_PCM_CTRL, 0x00);
    tb.write_port(PORT_PCM_FORMAT, 0x72); // 8-bit stereo (bit 6 = 1, bits [5:4] = 11)
    tb.write_port(PORT_PCM_DATA, 10u8); // L = 2560
    tb.write_port(PORT_PCM_DATA, (-10i8) as u8); // R = -2560
    tb.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY);
    tb.write_port(PORT_PPI_CTRL, 0x06); // Beeper ON

    let mut out = [0i16; 3]; // Odd length: trailing element untouched.
    out[2] = 777;
    tb.render_stereo(&mut out, 44_100);
    assert_eq!(out[0], (10i16 << 8) + DEFAULT_BEEPER_AMPLITUDE);
    assert_eq!(out[1], ((-10i16) << 8) + DEFAULT_BEEPER_AMPLITUDE);
    assert_eq!(out[2], 777);

    // Rendering with sample_rate_hz == 0 produces silence without panicking.
    let mut zero_rate = [55i16; 2];
    tb.render_stereo(&mut zero_rate, 0);
    assert_eq!(zero_rate, [0, 0]);
}

#[cfg(feature = "alloc")]
#[test]
fn owned_board_api_end_to_end() {
    let mut board = Sound86BoardOwned::new();
    assert_eq!(board.read_port(PORT_BOARD_ID), 0x40);
    board.write_port(PORT_BOARD_ID, 0x41);
    assert!(board.opna_enabled());

    board.write_port(PORT_PCM_CTRL, 0x00);
    board.write_port(PORT_PCM_FORMAT, 0x32);
    for b in 12_000i16.to_be_bytes() {
        board.write_port(PORT_PCM_DATA, b);
    }
    for b in (-12_000i16).to_be_bytes() {
        board.write_port(PORT_PCM_DATA, b);
    }

    board.write_port(PORT_PCM_CTRL, PCM_CTRL_PLAY);
    let mut out = [0i16; 2];
    board.render_stereo(&mut out, 44_100);
    assert_eq!(out, [12_000, -12_000]);

    // Reset resets pointers without zeroing the 32 KiB backing buffer.
    board.reset();
    assert_eq!(board.fifo_bytes_used(), 0);
    assert_eq!(board.fifo()[0], 12_000i16.to_be_bytes()[0]);
}
