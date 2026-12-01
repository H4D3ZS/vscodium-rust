//! Pinned llama.cpp release.
//!
//! Tag and every sha256 live in source, like the Lemonade pins. The digests
//! were taken from the downloaded bytes (curl + shasum) and match the GitHub
//! asset metadata. Updating is a deliberate code change: bump `TAG`, replace
//! the table, review the diff. CUDA builds are not pinned (their runtime
//! archives are 0.5 GB); NVIDIA machines use the Vulkan build.

use super::release::Asset;

pub const TAG: &str = "b12893";
const BASE: &str = "https://github.com/ggml-org/llama.cpp/releases/download";

/// `(asset suffix after "-bin-", sha256, size in bytes)` for `llama-<TAG>-bin-<suffix>`.
const PINS: &[(&str, &str, u64)] = &[
    (
        "macos-arm64.tar.gz",
        "9b593d8aa6aaa361ba68f279cbfa6c95ccff26e826152f26ff320af754693507",
        16_978_962,
    ),
    (
        "macos-x64.tar.gz",
        "833f3e66f2b25adf3e512965f6603bee314fb89eb3a67ebf1d25fb363ba387c7",
        12_708_941,
    ),
    (
        "ubuntu-arm64.tar.gz",
        "fbdeb9f23d0aa72f672504fdcbc8d7fe63e3310075865b198759adcb9db62b4f",
        19_149_247,
    ),
    (
        "ubuntu-x64.tar.gz",
        "ec55865f74568770797eee6cf421b3856895f97a9a75b8c6b89ce78569155f76",
        23_610_815,
    ),
    (
        "ubuntu-vulkan-arm64.tar.gz",
        "41594b29320da607afe219cf20ff138114a88612e04e2a6c07daa6fd04fea5a8",
        30_989_752,
    ),
    (
        "ubuntu-vulkan-x64.tar.gz",
        "710bc36ffa46c861f5589535a2a986e70c4f36d4a884b0bd0112f90c2a6fda2c",
        38_169_826,
    ),
    (
        "win-cpu-arm64.zip",
        "bb7a740c8908b5971314dc8b4aa854f0b204300b4783b13d834c4eb65ed71d56",
        13_457_037,
    ),
    (
        "win-cpu-x64.zip",
        "08931333f211b9210872b3f5ff7a18251947a53ef0aed5a542f8b951b2c4839d",
        25_430_630,
    ),
    (
        "win-vulkan-arm64.zip",
        "4c4c7a0a34461fdb39fc34ef859dadef15dfa09d91221a203000ef602c37aa47",
        27_707_627,
    ),
    (
        "win-vulkan-x64.zip",
        "a4be553a2ab31998e68f79f6b8421b17d8823ffbea785beeef45ab73b868dc7e",
        40_125_727,
    ),
];

/// The pinned asset for a platform suffix (`<os-arch>[-backend]` plus extension).
pub fn pinned_asset(suffix: &str) -> Option<Asset> {
    let (_, sha, size) = PINS.iter().find(|(s, _, _)| *s == suffix)?;
    let name = format!("llama-{TAG}-bin-{suffix}");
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
    fn every_pin_is_a_full_sha256_on_the_pinned_tag() {
        for (sfx, _, _) in PINS {
            let a = pinned_asset(sfx).unwrap();
            let d = a.digest.unwrap();
            let hex = d.strip_prefix("sha256:").unwrap();
            assert!(
                hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()),
                "{sfx}"
            );
            assert!(
                a.url.contains(&format!("/{TAG}/")) && a.url.ends_with(&format!("-bin-{sfx}")),
                "{}",
                a.url
            );
        }
    }
}
