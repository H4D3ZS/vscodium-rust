use super::MonacoModel;

impl MonacoModel {
    pub fn insert_spaces(&self) -> bool {
        self.indent_with_spaces.unwrap_or(true)
    }

    pub fn insert_tab(&mut self) {
        if self.insert_spaces() {
            self.insert_text(&" ".repeat(self.tab_size.max(1)));
        } else {
            self.insert_text("\t");
        }
    }

    pub fn insert_newline(&mut self) {
        let line = self.current_line().to_owned();
        let leading = line.len() - line.trim_start_matches([' ', '\t']).len();
        let ending = self.line_ending.map_or_else(
            || if line.ends_with('\r') { "\r\n" } else { "\n" },
            crate::editorconfig::LineEnding::as_str,
        );
        let mut text = format!("{ending}{}", &line[..leading]);
        if line.trim_end().ends_with('{') {
            if self.insert_spaces() {
                text.push_str(&" ".repeat(self.tab_size.max(1)));
            } else {
                text.push('\t');
            }
        }
        self.insert_text(&text);
    }
}
