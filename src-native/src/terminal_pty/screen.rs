use super::*;

impl NativePtySession {
    /// Tell the emulator the panel's size, so a program that asks gets the
    /// truth and wrapping matches what is drawn.
    pub fn resize(&self, rows: usize, cols: usize) {
        let Ok(mut t) = self.grid.lock() else {
            return;
        };
        if t.size() == (rows, cols) {
            return;
        }
        if let Some(process) = self
            .process
            .as_ref()
            .and_then(|process| process.lock().ok())
        {
            let _ = process.master.resize(PtySize {
                rows: rows as u16,
                cols: cols as u16,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
        t.resize(rows, cols);
        self.touch();
    }

    pub fn cursor(&self) -> (usize, usize) {
        self.grid.lock().map(|t| t.cursor()).unwrap_or((0, 0))
    }

    pub fn get_active_prompt(&self) -> String {
        self.grid
            .lock()
            .map(|session| {
                let (row, _) = session.cursor();
                session.row_text(row)
            })
            .unwrap_or_default()
    }
}
