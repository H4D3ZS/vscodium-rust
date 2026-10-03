//! Binary Expert Activation Profile Reader, Writer, and Profiling Engine for Tartarus.
//!
//! Tartarus relies on empirical activation profiles to pre-populate VRAM slots with
//! the highest-frequency experts.
//!
//! Supports:
//! - Tartarus native format (magic: `b"TARX"`), 64-bit aligned.
//! - Full compatibility with `b"STRX"` and legacy `b"STRP"` formats.

use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

/// Magic identifier for Tartarus native profile format
pub const MAGIC_TARX: &[u8; 4] = b"TARX";
/// Compatibility magic identifier for STRX profile format
pub const MAGIC_STRX: &[u8; 4] = b"STRX";
/// Compatibility magic identifier for legacy STRP profile format
pub const MAGIC_STRP: &[u8; 4] = b"STRP";

/// An expert identifier pair: (layer_index, expert_index).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayerExpertId {
    pub layer: usize,
    pub expert: usize,
}

impl LayerExpertId {
    pub fn new(layer: usize, expert: usize) -> Self {
        Self { layer, expert }
    }
}

/// Represents an expert activation profile loaded into memory.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpertProfile {
    /// Number of layers expected by this profile
    pub num_layers: usize,
    /// Number of experts per layer
    pub num_experts: usize,
    /// Target number of slots requested
    pub target_slots: usize,
    /// Ranked list of (layer, expert) pairs in descending order of activation frequency
    pub ranked: Vec<LayerExpertId>,
    /// Empirical frequency count per expert (optional, for scoring & adaptation)
    pub frequency_table: Vec<u32>,
}

impl ExpertProfile {
    /// Constructs a new expert profile from ranked pairs.
    pub fn new(
        num_layers: usize,
        num_experts: usize,
        target_slots: usize,
        ranked: Vec<LayerExpertId>,
    ) -> Self {
        let total = num_layers * num_experts;
        Self {
            num_layers,
            num_experts,
            target_slots,
            ranked,
            frequency_table: vec![0; total],
        }
    }

    /// Read an expert profile from a binary file (`.bin`), automatically detecting
    /// whether it uses the `TARX` native format, `STRX`, or legacy `STRP` format.
    pub fn read_from_file<P: AsRef<Path>>(
        path: P,
        expected_layers: usize,
        expected_experts: usize,
    ) -> Result<Self> {
        let path_ref = path.as_ref();
        let mut file = File::open(path_ref)
            .with_context(|| format!("Cannot open expert profile at {}", path_ref.display()))?;

        let mut magic = [0u8; 4];
        file.read_exact(&mut magic)
            .with_context(|| format!("Profile file {} is too short for magic header", path_ref.display()))?;

        if &magic == MAGIC_TARX || &magic == MAGIC_STRX {
            Self::read_tarx(&mut file, expected_layers, expected_experts, path_ref)
        } else if &magic == MAGIC_STRP {
            Self::read_strp(&mut file, expected_layers, expected_experts, path_ref)
        } else {
            bail!(
                "Invalid magic header {:?} in profile {}. Expected 'TARX', 'STRX', or 'STRP'",
                magic,
                path_ref.display()
            );
        }
    }

    /// Parse legacy STRP format.
    fn read_strp<R: Read>(
        reader: &mut R,
        expected_layers: usize,
        expected_experts: usize,
        path: &Path,
    ) -> Result<Self> {
        let mut hdr = [0u32; 5];
        let mut hdr_bytes = [0u8; 20];
        reader
            .read_exact(&mut hdr_bytes)
            .with_context(|| format!("Failed to read STRP header from {}", path.display()))?;

        for i in 0..5 {
            hdr[i] = u32::from_le_bytes([
                hdr_bytes[i * 4],
                hdr_bytes[i * 4 + 1],
                hdr_bytes[i * 4 + 2],
                hdr_bytes[i * 4 + 3],
            ]);
        }

        let _version = hdr[0];
        let nl = hdr[1] as usize;
        let ne = hdr[2] as usize;
        let want = hdr[3] as usize;
        let n_ranked = hdr[4] as usize;

        if nl != expected_layers || ne != expected_experts {
            bail!(
                "Profile {} is {}x{} but target model is {}x{} - incompatible profile artifact",
                path.display(),
                nl,
                ne,
                expected_layers,
                expected_experts
            );
        }

        if n_ranked > want && want > 0 {
            bail!(
                "Profile {} claims {} ranked pairs, exceeding {} wanted slots",
                path.display(),
                n_ranked,
                want
            );
        }

        let mut raw_pairs = vec![0u8; n_ranked * 4];
        reader
            .read_exact(&mut raw_pairs)
            .with_context(|| format!("Truncated ranked pairs list in {}", path.display()))?;

        let mut ranked = Vec::with_capacity(n_ranked);
        for i in 0..n_ranked {
            let offset = i * 4;
            let l = u16::from_le_bytes([raw_pairs[offset], raw_pairs[offset + 1]]) as usize;
            let e = u16::from_le_bytes([raw_pairs[offset + 2], raw_pairs[offset + 3]]) as usize;

            if l >= nl || e >= ne {
                bail!(
                    "Ranked pair {} is (layer {}, expert {}), out of bounds for {}x{}",
                    i,
                    l,
                    e,
                    nl,
                    ne
                );
            }
            ranked.push(LayerExpertId::new(l, e));
        }

        Ok(Self::new(nl, ne, want, ranked))
    }

    /// Parse native TARX / STRX format.
    fn read_tarx<R: Read>(
        reader: &mut R,
        expected_layers: usize,
        expected_experts: usize,
        path: &Path,
    ) -> Result<Self> {
        let mut hdr_bytes = [0u8; 24];
        reader
            .read_exact(&mut hdr_bytes)
            .with_context(|| format!("Failed to read TARX header from {}", path.display()))?;

        let nl = u32::from_le_bytes(hdr_bytes[4..8].try_into().unwrap()) as usize;
        let ne = u32::from_le_bytes(hdr_bytes[8..12].try_into().unwrap()) as usize;
        let want = u32::from_le_bytes(hdr_bytes[12..16].try_into().unwrap()) as usize;
        let n_ranked = u32::from_le_bytes(hdr_bytes[16..20].try_into().unwrap()) as usize;

        if nl != expected_layers || ne != expected_experts {
            bail!(
                "TARX profile {} is {}x{} but target model is {}x{}",
                path.display(),
                nl,
                ne,
                expected_layers,
                expected_experts
            );
        }

        let mut raw_pairs = vec![0u8; n_ranked * 4];
        reader
            .read_exact(&mut raw_pairs)
            .with_context(|| format!("Truncated ranked pairs in {}", path.display()))?;

        let mut ranked = Vec::with_capacity(n_ranked);
        for i in 0..n_ranked {
            let offset = i * 4;
            let l = u16::from_le_bytes([raw_pairs[offset], raw_pairs[offset + 1]]) as usize;
            let e = u16::from_le_bytes([raw_pairs[offset + 2], raw_pairs[offset + 3]]) as usize;

            if l >= nl || e >= ne {
                bail!(
                    "TARX pair {} is (layer {}, expert {}), out of bounds for {}x{}",
                    i,
                    l,
                    e,
                    nl,
                    ne
                );
            }
            ranked.push(LayerExpertId::new(l, e));
        }

        Ok(Self::new(nl, ne, want, ranked))
    }

    /// Write profile to disk in native TARX format.
    pub fn write_tarx<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        let path_ref = path.as_ref();
        let mut file = File::create(path_ref)
            .with_context(|| format!("Cannot create profile file at {}", path_ref.display()))?;

        file.write_all(MAGIC_TARX)?;

        let version = 1u32;
        let nl = self.num_layers as u32;
        let ne = self.num_experts as u32;
        let want = self.target_slots as u32;
        let n_ranked = self.ranked.len() as u32;
        let flags = 0u32;

        file.write_all(&version.to_le_bytes())?;
        file.write_all(&nl.to_le_bytes())?;
        file.write_all(&ne.to_le_bytes())?;
        file.write_all(&want.to_le_bytes())?;
        file.write_all(&n_ranked.to_le_bytes())?;
        file.write_all(&flags.to_le_bytes())?;

        let mut raw = Vec::with_capacity(self.ranked.len() * 4);
        for pair in &self.ranked {
            raw.extend_from_slice(&(pair.layer as u16).to_le_bytes());
            raw.extend_from_slice(&(pair.expert as u16).to_le_bytes());
        }
        file.write_all(&raw)?;
        file.flush()?;

        Ok(())
    }

    /// Compatibility alias for write_strx.
    pub fn write_strx<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        self.write_tarx(path)
    }

    /// Profile Generator: given a stream of token activation traces `(layer, expert)`,
    /// aggregates activation counts, sorts them in descending order of frequency, and
    /// generates a high-efficiency `ExpertProfile`.
    pub fn generate_from_routing_trace(
        num_layers: usize,
        num_experts: usize,
        target_slots: usize,
        traces: &[LayerExpertId],
    ) -> Self {
        let mut counts: HashMap<LayerExpertId, u32> = HashMap::new();
        for &id in traces {
            if id.layer < num_layers && id.expert < num_experts {
                *counts.entry(id).or_insert(0) += 1;
            }
        }

        let mut ranked: Vec<(LayerExpertId, u32)> = counts.into_iter().collect();
        ranked.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.layer.cmp(&b.0.layer))
                .then_with(|| a.0.expert.cmp(&b.0.expert))
        });

        let ranked_ids: Vec<LayerExpertId> = ranked.into_iter().map(|(id, _)| id).collect();

        let final_ranked = if target_slots > 0 && ranked_ids.len() > target_slots {
            ranked_ids[..target_slots].to_vec()
        } else {
            ranked_ids
        };

        Self::new(num_layers, num_experts, target_slots, final_ranked)
    }
}
