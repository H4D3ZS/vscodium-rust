//! The keyless passive sources. Keyed sources (SecurityTrails, VirusTotal,
//! Shodan, Censys, Chaos) are a later increment — they need an operator API
//! key and so belong behind profile config, not here.

mod anubis;
mod certspotter;
mod crtsh;
mod hackertarget;
mod otx;
mod wayback;

use crate::source::Source;

/// Every keyless source, in a stable order.
pub fn all() -> Vec<Box<dyn Source>> {
    vec![
        Box::new(crtsh::CrtSh),
        Box::new(certspotter::CertSpotter),
        Box::new(hackertarget::HackerTarget),
        Box::new(otx::AlienVaultOtx),
        Box::new(anubis::Anubis),
        Box::new(wayback::Wayback),
    ]
}
