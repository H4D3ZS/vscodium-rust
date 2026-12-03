//! Port-spec parsing and the common-ports table. Pure and offline: no sockets,
//! no state, so everything here is unit-tested without the network.

use std::collections::HashSet;

/// Highest valid TCP port; values outside `1..=MAX_PORT` are skipped.
const MAX_PORT: u32 = u16::MAX as u32;
/// Hard cap on how many ports [`parse_ports`] returns — bounded output, never
/// an unbounded buffer even for a hostile spec.
const MAX_PORTS: usize = 65_535;

/// Parse a port spec like `"80,443,8000-8100"` into a de-duplicated,
/// order-preserving list of ports.
///
/// Tokens are comma-separated; each is either a single port or an inclusive
/// `lo-hi` range. Surrounding whitespace is ignored. Anything that does not
/// parse, port `0`, and values above [`MAX_PORT`] are skipped; a range is
/// clamped into the valid window (so `"0-100"` yields `1..=100`) and dropped if
/// it is then empty or reversed. The result is capped at [`MAX_PORTS`].
pub fn parse_ports(spec: &str) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::new();
    let mut seen: HashSet<u16> = HashSet::new();
    for token in spec.split(',') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        match token.split_once('-') {
            Some((lo, hi)) => {
                let (lo, hi) = match (lo.trim().parse::<u32>(), hi.trim().parse::<u32>()) {
                    (Ok(lo), Ok(hi)) => (lo.max(1), hi.min(MAX_PORT)),
                    _ => continue,
                };
                if lo > hi {
                    continue;
                }
                for port in lo..=hi {
                    push(port, &mut out, &mut seen);
                }
            }
            None => {
                if let Ok(port) = token.parse::<u32>() {
                    push(port, &mut out, &mut seen);
                }
            }
        }
        if out.len() >= MAX_PORTS {
            break;
        }
    }
    out.truncate(MAX_PORTS);
    out
}

/// Push one candidate if it is a valid, not-yet-seen port.
fn push(port: u32, out: &mut Vec<u16>, seen: &mut HashSet<u16>) {
    if (1..=MAX_PORT).contains(&port) {
        let port = port as u16;
        if seen.insert(port) {
            out.push(port);
        }
    }
}

/// The ~100 most commonly open TCP ports (nmap top-100, ascending), returned as
/// an owned list.
pub fn top_ports() -> Vec<u16> {
    const TOP: &[u16] = &[
        7, 20, 21, 22, 23, 25, 26, 37, 53, 79, 80, 81, 88, 106, 110, 111, 113, 119, 135, 139, 143,
        144, 179, 199, 389, 427, 443, 444, 445, 465, 513, 514, 515, 543, 544, 548, 554, 587, 631,
        646, 873, 990, 993, 995, 1025, 1026, 1027, 1028, 1029, 1110, 1433, 1720, 1723, 1755, 1900,
        2000, 2001, 2049, 2121, 2717, 3000, 3128, 3306, 3389, 3986, 4899, 5000, 5009, 5051, 5060,
        5101, 5190, 5357, 5432, 5631, 5666, 5800, 5900, 6000, 6001, 6646, 7070, 8000, 8008, 8009,
        8080, 8081, 8443, 8888, 9100, 9999, 10000, 32768, 49152, 49153, 49154, 49155, 49156, 49157,
    ];
    TOP.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ports_handles_singles_ranges_and_dedup() {
        assert_eq!(parse_ports("80,443"), vec![80, 443]);
        assert_eq!(parse_ports("8000-8003"), vec![8000, 8001, 8002, 8003]);
        // dedup preserves first-seen order across singles and ranges
        assert_eq!(parse_ports("80,443,80,22"), vec![80, 443, 22]);
        assert_eq!(parse_ports("80,80-82"), vec![80, 81, 82]);
        // surrounding whitespace is tolerated
        assert_eq!(parse_ports(" 80 , 443 "), vec![80, 443]);
    }

    #[test]
    fn parse_ports_skips_garbage_overflow_and_bad_ranges() {
        assert!(parse_ports("").is_empty());
        assert!(parse_ports("abc").is_empty());
        assert!(parse_ports("99999").is_empty()); // above MAX_PORT
        assert!(parse_ports("0").is_empty()); // port 0 is not valid
        assert!(parse_ports("100-50").is_empty()); // reversed range
        assert!(parse_ports("80-").is_empty()); // malformed range
        assert!(parse_ports("-80").is_empty()); // malformed range
                                                // garbage mixed with good tokens keeps only the good ones
        assert_eq!(parse_ports("abc,443,99999"), vec![443]);
        // a range overrunning the top is clamped, not dropped
        assert_eq!(parse_ports("65534-70000"), vec![65534, 65535]);
    }

    #[test]
    fn parse_ports_caps_total_at_max() {
        let all = parse_ports("1-65535");
        assert_eq!(all.len(), MAX_PORTS);
        assert_eq!(all[0], 1);
        assert_eq!(all[MAX_PORTS - 1], 65535);
        // duplicate ranges cannot grow the result past the cap
        assert_eq!(parse_ports("1-65535,1-65535").len(), MAX_PORTS);
    }

    #[test]
    fn top_ports_is_nonempty_valid_and_unique() {
        let top = top_ports();
        assert!(!top.is_empty());
        assert!(top.contains(&80) && top.contains(&443));
        assert!(top.iter().all(|&p| p != 0));
        let mut deduped = top.clone();
        deduped.sort_unstable();
        deduped.dedup();
        assert_eq!(
            deduped.len(),
            top.len(),
            "top_ports must have no duplicates"
        );
    }
}
