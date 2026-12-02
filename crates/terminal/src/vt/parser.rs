use super::Terminal;
use vte::{Params, Perform};

impl Perform for Terminal {
    fn print(&mut self, c: char) {
        self.put(c);
    }

    fn execute(&mut self, byte: u8) {
        if byte < 0x20 {
            self.ground(char::from(byte));
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        if !ignore && intermediates == b" " && action == 'q' {
            self.set_cursor_style(params.iter().next().map_or(0, |first| first[0]));
            return;
        }
        let private = intermediates == b"?";
        if ignore || (!intermediates.is_empty() && !private) {
            return;
        }
        let mut values = [0; 32];
        let mut count = 0;
        for (value, param) in values.iter_mut().zip(params) {
            *value = usize::from(param[0]);
            count += 1;
        }
        self.apply_csi(&values[..count], private, action);
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if !ignore && intermediates.is_empty() {
            self.escape(char::from(byte));
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _: bool) {
        match params {
            [b"0" | b"2", title @ ..] => {
                self.title = osc_text(title);
            }
            [b"7", path @ ..] => {
                let uri = osc_text(path);
                if uri.starts_with("file://") && !uri.chars().any(char::is_control) {
                    self.working_directory_uri = Some(uri);
                }
            }
            _ => {}
        }
    }
}

fn osc_text(parts: &[&[u8]]) -> String {
    parts
        .iter()
        .map(|part| String::from_utf8_lossy(part))
        .collect::<Vec<_>>()
        .join(";")
}
