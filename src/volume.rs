//! PC-9801-86 electronic volume controller (`0xA466` write).
//!
//! Each write to port `0xA466` selects one of 8 mixer channels in bits `[7:5]`
//! and writes a 4-bit attenuation level in bits `[3:0]` (bit `4` is ignored by
//! PC-9801-86 hardware):
//! - `0` (`0 dB`, full gain) through `14` (`-21.0 dB` in `-1.5 dB` steps)
//! - `15` (`0x0F`) mutes the channel.

/// Q15 fixed-point gain table (`32768 == 1.0`, `0 == mute`) for the 16
/// attenuation steps (`-1.5 dB` per step, index `15` = mute).
const ATTENUATION_Q15: [u16; 16] = [
    32_768, //  0:   0.0 dB
    27_571, //  1:  -1.5 dB
    23_198, //  2:  -3.0 dB
    19_518, //  3:  -4.5 dB
    16_423, //  4:  -6.0 dB
    13_818, //  5:  -7.5 dB
    11_626, //  6:  -9.0 dB
    9_782,  //  7: -10.5 dB
    8_231,  //  8: -12.0 dB
    6_925,  //  9: -13.5 dB
    5_827,  // 10: -15.0 dB
    4_903,  // 11: -16.5 dB
    4_125,  // 12: -18.0 dB
    3_471,  // 13: -19.5 dB
    2_920,  // 14: -21.0 dB
    0,      // 15: mute
];

/// State of the 8-channel electronic volume controller mapped at port `0xA466`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeMixer {
    /// Raw 5-bit volume/mute register per channel (`0..8`).
    channels: [u8; 8],
}

impl Default for VolumeMixer {
    fn default() -> Self {
        Self::new()
    }
}

impl VolumeMixer {
    /// Creates a new volume controller with all channels unmuted at `0 dB`.
    #[must_use]
    pub const fn new() -> Self {
        Self { channels: [0; 8] }
    }

    /// Resets all mixer channels to `0 dB` (unmuted).
    pub fn reset(&mut self) {
        self.channels = [0; 8];
    }

    /// Handles a byte write to port `0xA466`.
    ///
    /// Bits `[7:5]` select the channel (`0..=7`), bits `[3:0]` set the
    /// attenuation level (`0..=14` = `0` to `-21.0 dB`, `15` = mute). Bit `4`
    /// is ignored per real PC-9801-86 hardware.
    pub fn write(&mut self, value: u8) {
        let ch = ((value >> 5) & 0x07) as usize;
        self.channels[ch] = value & 0x0F;
    }

    /// Returns the stored 4-bit attenuation register value (`0..=15`) for `channel` (`0..=7`).
    #[must_use]
    pub const fn raw_channel(&self, channel: u8) -> u8 {
        self.channels[(channel & 0x07) as usize]
    }

    /// Returns the 4-bit attenuation level (`0..=15`) for `channel`.
    #[must_use]
    pub const fn attenuation(&self, channel: u8) -> u8 {
        self.channels[(channel & 0x07) as usize] & 0x0F
    }

    /// Returns `true` if `channel` is muted (attenuation bits `[3:0] == 0x0F`).
    #[must_use]
    pub const fn is_muted(&self, channel: u8) -> bool {
        (self.channels[(channel & 0x07) as usize] & 0x0F) == 0x0F
    }

    /// Returns the Q15 linear gain (`0..=32768`) for `channel`.
    #[must_use]
    #[inline]
    pub const fn gain_q15(&self, channel: u8) -> u16 {
        ATTENUATION_Q15[(self.channels[(channel & 0x07) as usize] & 0x0F) as usize]
    }

    /// Scales a signed 16-bit PCM sample by a pre-fetched Q15 gain (`0..=32768`).
    ///
    /// Prefer hoisting [`gain_q15`](Self::gain_q15) outside sample rendering
    /// loops and calling this helper per sample.
    #[must_use]
    #[inline]
    pub const fn apply_gain_q15(gain_q15: u16, sample: i16) -> i16 {
        if gain_q15 == 0 {
            0
        } else if gain_q15 == 32_768 {
            sample
        } else {
            ((sample as i32 * gain_q15 as i32) >> 15) as i16
        }
    }

    /// Scales a signed 16-bit PCM sample by `channel`'s current attenuation.
    #[must_use]
    #[inline]
    pub const fn apply(&self, channel: u8, sample: i16) -> i16 {
        Self::apply_gain_q15(self.gain_q15(channel), sample)
    }
}
