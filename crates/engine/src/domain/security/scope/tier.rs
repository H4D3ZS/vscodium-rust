//! Safety tiers, modeled on bounty-harness `tools/safety_profiles.yaml`.

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tier {
    /// Read-only, no direct interaction with the target.
    Passive,
    /// Talks to the target but only reads, no exploitation.
    Active,
    /// May trigger a WAF, send payloads or raise alerts.
    Intrusive,
    /// Could modify data or cause harm: never auto-approved.
    DestructiveManual,
}

impl Default for Tier {
    /// What OpenCyber already allowed once its engagement is approved.
    fn default() -> Self {
        Tier::Intrusive
    }
}

impl Tier {
    pub fn name(self) -> &'static str {
        match self {
            Tier::Passive => "passive",
            Tier::Active => "active",
            Tier::Intrusive => "intrusive",
            Tier::DestructiveManual => "destructive-manual",
        }
    }

    /// Calls per minute per target (the profile's `rate_limit_default`).
    pub fn default_rate_per_min(self) -> u32 {
        match self {
            Tier::Passive => 50,
            Tier::Active => 100,
            Tier::Intrusive => 50,
            Tier::DestructiveManual => 10,
        }
    }

    /// Whether a call of this tier is asked about every single time.
    pub fn needs_call_approval(self) -> bool {
        self == Tier::DestructiveManual
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Credential attacks are never usable without a per-call decision.
const CREDENTIAL_ATTACK: &[&str] = &[
    "spray",
    "kerbrute",
    "brute",
    "hydra",
    "medusa",
    "ncrack",
    "patator",
    "crack",
    "stuffing",
    "trevorspray",
    "crackmapexec",
    "netexec",
];

/// True if `text` names a password-spray / brute-force / credential attack.
pub fn is_credential_attack(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    CREDENTIAL_ATTACK.iter().any(|w| lower.contains(w))
}
