//! Pinned Lemonade embeddable builds.
//!
//! The version and every sha256 live in source, like the model catalog's GGUF
//! hashes (`catalog.rs`). The digests were taken from the downloaded bytes and
//! cross-checked against the release metadata. Updating Lemonade is a
//! deliberate code change: bump `TAG`, replace the table, review the diff.

use super::super::llamacpp::release::Asset;

pub const TAG: &str = "v2026.48.3";
const BASE: &str = "https://github.com/lemonade-sdk/lemonade/releases/download";

/// `(asset suffix, sha256, size in bytes)` for `lemonade-embeddable-<ver>-<suffix>`.
const PINS: &[(&str, &str, u64)] = &[
    (
        "macos-arm64.tar.gz",
        "d0a78d095bd6a4c2403993cf5b65d97acc1b311b72663818609062860a38d8cf",
        7_180_950,
    ),
    (
        "ubuntu-arm64.tar.gz",
        "c30ddbdf031d7899d619cf1a3cf96e51d55c381879cb2635d48b02a77310acaf",
        8_728_439,
    ),
    (
        "ubuntu-x64.tar.gz",
        "9552749597fc6bae03f37794bd157d2388cbd488f7ad9bab6098d8918e57470d",
        9_562_298,
    ),
    (
        "windows-x64.zip",
        "20ae1c153188e039c98fab24e5d98709f8b655860cc1d62dd41e8881e0dae9c7",
        6_420_736,
    ),
];

/// The pinned asset for a platform suffix, with its digest.
pub fn pinned_asset(suffix: &str) -> Option<Asset> {
    let (_, sha, size) = PINS.iter().find(|(s, _, _)| *s == suffix)?;
    let name = format!(
        "lemonade-embeddable-{}-{suffix}",
        TAG.trim_start_matches('v')
    );
    Some(Asset {
        url: format!("{BASE}/{TAG}/{name}"),
        name,
        size: *size,
        digest: Some(format!("sha256:{sha}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_platform_suffix_has_a_full_sha256_pin() {
        for sfx in [
            "macos-arm64.tar.gz",
            "ubuntu-x64.tar.gz",
            "ubuntu-arm64.tar.gz",
            "windows-x64.zip",
        ] {
            let a = pinned_asset(sfx).unwrap_or_else(|| panic!("no pin for {sfx}"));
            let d = a.digest.unwrap();
            let hex = d.strip_prefix("sha256:").unwrap();
            assert_eq!(hex.len(), 64);
            assert!(hex.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(
                a.url.contains("/v2026.48.3/"),
                "URL must name the pinned tag, not latest: {}",
                a.url
            );
        }
    }
}
