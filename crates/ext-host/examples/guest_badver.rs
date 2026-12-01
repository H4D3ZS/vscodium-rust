//! Test extension that speaks a future protocol version.

use extension_protocol::{read_frame, write_frame, Frame, PROTOCOL_VERSION};

fn main() {
    let (mut out, mut inp) = (std::io::stdout(), std::io::stdin());
    write_frame(&mut out, &Frame::Hello { version: PROTOCOL_VERSION + 1 }).unwrap();
    let reply = read_frame(&mut inp);
    // The host must answer a bad version with Reject, never Welcome.
    if matches!(reply, Ok(Frame::Reject { .. })) {
        eprintln!("rejected");
    }
}
