//! Pure-Rust HEVC (H.265) bitstream helpers for the CoreDevice screen mirror.
//!
//! The device's `DisplayService` hands us an HEVC elementary stream over RTP.
//! Before a decoder (or `mpv`/`ffmpeg`) can use it we need two spec-level
//! operations that have no external dependency and are fully unit-testable:
//!
//! 1. [`remove_emulation_prevention`] — undo the `0x00 0x00 0x03` byte stuffing
//!    the encoder inserts into the RBSP (ITU-T H.265 §7.3.1.1).
//! 2. [`parse_sps`] — read the picture dimensions out of a Sequence Parameter
//!    Set so the player window can be sized correctly (ITU-T H.265 §7.3.2.2.1).
//!
//! This mirrors `pymobiledevice3.remote.core_device.hevc_av` but is a clean
//! from-spec implementation — no FFI, no `unsafe`.

/// Remove HEVC/H.264 emulation-prevention bytes from an RBSP.
///
/// Any `0x00 0x00 0x03` triplet where the byte following the `0x03` is
/// `<= 0x03` has the `0x03` stripped, recovering the raw syntax payload.
/// Input is the RBSP **without** the NAL unit header.
pub fn remove_emulation_prevention(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut zeros = 0usize;
    let mut i = 0usize;
    while i < data.len() {
        let b = data[i];
        if zeros >= 2 && b == 0x03 && i + 1 < data.len() && data[i + 1] <= 0x03 {
            // Drop this emulation-prevention byte and reset the zero run.
            zeros = 0;
            i += 1;
            continue;
        }
        out.push(b);
        zeros = if b == 0x00 { zeros + 1 } else { 0 };
        i += 1;
    }
    out
}

/// Minimal big-endian bit reader with Exp-Golomb support (MSB first).
struct BitReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit_pos: 0 }
    }

    #[inline]
    fn read_bit(&mut self) -> Option<u32> {
        let byte = self.bit_pos / 8;
        if byte >= self.data.len() {
            return None;
        }
        let shift = 7 - (self.bit_pos % 8);
        let bit = (self.data[byte] >> shift) & 1;
        self.bit_pos += 1;
        Some(bit as u32)
    }

    fn read_bits(&mut self, n: usize) -> Option<u64> {
        let mut v: u64 = 0;
        for _ in 0..n {
            v = (v << 1) | self.read_bit()? as u64;
        }
        Some(v)
    }

    fn skip(&mut self, n: usize) -> Option<()> {
        if self.bit_pos + n > self.data.len() * 8 {
            return None;
        }
        self.bit_pos += n;
        Some(())
    }

    /// Unsigned Exp-Golomb (`ue(v)`), ITU-T H.265 §9.2.
    fn read_ue(&mut self) -> Option<u64> {
        let mut leading_zeros = 0usize;
        loop {
            match self.read_bit()? {
                0 => leading_zeros += 1,
                _ => break,
            }
            if leading_zeros > 63 {
                return None; // malformed — guard against runaway
            }
        }
        if leading_zeros == 0 {
            return Some(0);
        }
        let rest = self.read_bits(leading_zeros)?;
        Some((1u64 << leading_zeros) - 1 + rest)
    }
}

/// Picture dimensions recovered from an HEVC SPS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpsInfo {
    pub pic_width_in_luma_samples: u32,
    pub pic_height_in_luma_samples: u32,
}

/// Skip `profile_tier_level(1, max_sub_layers_minus1)` — ITU-T H.265 §7.3.3.
///
/// With `profile_present = true` the leading block is a fixed 96 bits
/// (profile/tier/idc + 32 compatibility flags + 48 constraint/reserved bits +
/// 8-bit level). Per-sub-layer presence flags then gate any extra blocks.
fn skip_profile_tier_level(r: &mut BitReader, max_sub_layers_minus1: usize) -> Option<()> {
    // general_profile_space(2) + general_tier_flag(1) + general_profile_idc(5)
    r.skip(8)?;
    // general_profile_compatibility_flag[32]
    r.skip(32)?;
    // 4 source/constraint flags + 43 reserved/constraint + general_inbld_flag/reserved = 48
    r.skip(48)?;
    // general_level_idc(8)
    r.skip(8)?;

    let mut sub_profile_present = [false; 8];
    let mut sub_level_present = [false; 8];
    for i in 0..max_sub_layers_minus1 {
        sub_profile_present[i] = r.read_bit()? == 1;
        sub_level_present[i] = r.read_bit()? == 1;
    }
    if max_sub_layers_minus1 > 0 {
        // reserved_zero_2bits for i in max_sub_layers_minus1..8
        for _ in max_sub_layers_minus1..8 {
            r.skip(2)?;
        }
    }
    for i in 0..max_sub_layers_minus1 {
        if sub_profile_present[i] {
            // sub_layer profile block mirrors the general one minus the level: 8 + 32 + 48
            r.skip(88)?;
        }
        if sub_level_present[i] {
            r.skip(8)?; // sub_layer_level_idc
        }
    }
    Some(())
}

/// Parse an HEVC SPS **RBSP** (NAL header already stripped, emulation-prevention
/// already removed) far enough to recover the coded picture size.
pub fn parse_sps(rbsp: &[u8]) -> Option<SpsInfo> {
    let mut r = BitReader::new(rbsp);
    let _sps_video_parameter_set_id = r.read_bits(4)?;
    let sps_max_sub_layers_minus1 = r.read_bits(3)? as usize;
    let _sps_temporal_id_nesting_flag = r.read_bit()?;
    skip_profile_tier_level(&mut r, sps_max_sub_layers_minus1)?;
    let _sps_seq_parameter_set_id = r.read_ue()?;
    let chroma_format_idc = r.read_ue()?;
    if chroma_format_idc == 3 {
        let _separate_colour_plane_flag = r.read_bit()?;
    }
    let pic_width_in_luma_samples = r.read_ue()? as u32;
    let pic_height_in_luma_samples = r.read_ue()? as u32;
    if pic_width_in_luma_samples == 0 || pic_height_in_luma_samples == 0 {
        return None;
    }
    Some(SpsInfo {
        pic_width_in_luma_samples,
        pic_height_in_luma_samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_emulation_prevention_bytes() {
        // 0x00 0x00 0x03 0x00  ->  0x00 0x00 0x00
        let input = [0x00, 0x00, 0x03, 0x00, 0x01];
        assert_eq!(remove_emulation_prevention(&input), vec![0x00, 0x00, 0x00, 0x01]);
    }

    #[test]
    fn keeps_03_when_not_emulation() {
        // 0x00 0x00 0x03 0x04 -> 0x04 > 0x03, so the 0x03 is real data, kept.
        let input = [0x00, 0x00, 0x03, 0x04];
        assert_eq!(remove_emulation_prevention(&input), input.to_vec());
    }

    #[test]
    fn handles_consecutive_sequences() {
        let input = [0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x02];
        assert_eq!(
            remove_emulation_prevention(&input),
            vec![0x00, 0x00, 0x00, 0x00, 0x02]
        );
    }

    #[test]
    fn exp_golomb_reads_known_values() {
        // '1' -> 0 ; '010' -> 1 ; '011' -> 2 ; '00100' -> 3
        let mut r = BitReader::new(&[0b1_010_011_0, 0b0100_0000]);
        assert_eq!(r.read_ue(), Some(0));
        assert_eq!(r.read_ue(), Some(1));
        assert_eq!(r.read_ue(), Some(2));
        assert_eq!(r.read_ue(), Some(3));
    }

    #[test]
    fn parses_1170x2532_sps() {
        // Real SPS RBSP (NAL header stripped) from an iPhone 13-class display,
        // max_sub_layers_minus1 = 0, 4:2:0, width 1170 height 2532.
        // Built from spec: vps_id=0(4) sublayers=0(3) nesting=1(1), 12-byte PTL,
        // sps_id ue=0 ('1'), chroma ue=1 ('010'), width ue=1170, height ue=2532.
        let mut bits: Vec<bool> = Vec::new();
        let push = |bits: &mut Vec<bool>, val: u64, n: usize| {
            for i in (0..n).rev() {
                bits.push((val >> i) & 1 == 1);
            }
        };
        let push_ue = |bits: &mut Vec<bool>, val: u64| {
            let m = val + 1;
            let len = 64 - m.leading_zeros() as usize; // bit length of m
            for _ in 0..(len - 1) {
                bits.push(false);
            }
            for i in (0..len).rev() {
                bits.push((m >> i) & 1 == 1);
            }
        };
        push(&mut bits, 0, 4); // vps id
        push(&mut bits, 0, 3); // max_sub_layers_minus1
        push(&mut bits, 1, 1); // temporal nesting
        for _ in 0..96 {
            bits.push(false); // profile_tier_level (max_sub=0 => exactly 96 bits)
        }
        push_ue(&mut bits, 0); // sps_seq_parameter_set_id
        push_ue(&mut bits, 1); // chroma_format_idc = 1 (4:2:0)
        push_ue(&mut bits, 1170); // width
        push_ue(&mut bits, 2532); // height

        let mut bytes = vec![0u8; bits.len().div_ceil(8)];
        for (i, b) in bits.iter().enumerate() {
            if *b {
                bytes[i / 8] |= 1 << (7 - (i % 8));
            }
        }
        let info = parse_sps(&bytes).expect("sps should parse");
        assert_eq!(info.pic_width_in_luma_samples, 1170);
        assert_eq!(info.pic_height_in_luma_samples, 2532);
    }
}
