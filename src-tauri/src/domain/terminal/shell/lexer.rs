//! Tokenizer for the bundled shell.
//!
//! POSIX word splitting is where every shell bug starts, so quoting is resolved
//! here — into structure, not into text. A word becomes a list of parts, each
//! marked with whether it was quoted, because that decides two things later:
//! whether `*` globs, and whether an expansion is split on whitespace. A lexer
//! that returns `String` has already lost that, and no amount of care further
//! down gets it back.
//!
//! Scope: the POSIX `sh` grammar as bash and zsh accept it for ordinary use —
//! quoting, parameter expansion with the common modifiers, command
//! substitution, arithmetic, redirections including here-documents, pipelines
//! and and-or lists. Not the interactive layer (zle, programmable completion)
//! and not bash arrays.

/// One piece of a word, with its quoting preserved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// Literal text. `quoted` suppresses globbing and field splitting.
    Lit { text: String, quoted: bool },
    /// `$name` or `${name...}`.
    Param {
        name: String,
        modifier: Option<ParamModifier>,
        /// Inside double quotes, so the result is not field-split.
        quoted: bool,
        /// `${arr[1]}` / `${arr[@]}` — the subscript, as written.
        index: Option<String>,
    },
    /// `$(...)` or a backtick substitution. Inner text, parsed when run.
    Command { src: String, quoted: bool },
    /// `$((...))`.
    Arith { src: String },
    /// A leading `~` or `~user`.
    Tilde { user: Option<String> },
    /// `<(cmd)` — substituted with a path the consumer can open.
    ProcSubst { src: String, reading: bool },
}

/// The `${...}` forms that come up in real scripts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParamModifier {
    /// `${v:-word}` — word if unset or empty.
    DefaultIfEmpty(Vec<Part>),
    /// `${v-word}` — word only if unset.
    DefaultIfUnset(Vec<Part>),
    /// `${v:=word}` — assign the default.
    AssignIfEmpty(Vec<Part>),
    /// `${v:+word}` — word if set and non-empty.
    AlternateIfSet(Vec<Part>),
    /// `${v:?word}` — error with word if unset or empty.
    ErrorIfEmpty(Vec<Part>),
    /// `${#v}` — length.
    Length,
    /// `${v#pat}` / `${v##pat}` — strip from the front.
    StripPrefix { pattern: Vec<Part>, longest: bool },
    /// `${v%pat}` / `${v%%pat}` — strip from the back.
    StripSuffix { pattern: Vec<Part>, longest: bool },
}

/// A lexed word.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Word(pub Vec<Part>);

impl Word {
    /// The word as plain text when it needs no expansion, which is how
    /// reserved words and most command names are recognised.
    pub fn as_literal(&self) -> Option<String> {
        let mut out = String::new();
        for p in &self.0 {
            match p {
                Part::Lit { text, .. } => out.push_str(text),
                _ => return None,
            }
        }
        Some(out)
    }

    /// Whether any part was written unquoted, and so may glob.
    pub fn has_unquoted(&self) -> bool {
        self.0.iter().any(|p| match p {
            Part::Lit { quoted, .. } => !quoted,
            Part::Param { quoted, .. } | Part::Command { quoted, .. } => !quoted,
            _ => true,
        })
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A redirection, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Redirect {
    /// `< file`
    In { fd: u32, target: Word },
    /// `> file`
    Out { fd: u32, target: Word, append: bool },
    /// `>| file` — write even with `noclobber` set.
    OutClobber { fd: u32, target: Word },
    /// `<> file`
    ReadWrite { fd: u32, target: Word },
    /// `>&2`, `2>&1`, and `>&-` to close.
    Dup { fd: u32, target_fd: Option<u32>, write: bool },
    /// `<<EOF` / `<<-EOF`. Body is filled in once the following lines arrive.
    HereDoc {
        fd: u32,
        delimiter: String,
        /// `<<-` strips leading tabs from the body and the delimiter line.
        strip_tabs: bool,
        /// A quoted delimiter (`<<'EOF'`) means no expansion in the body.
        expand: bool,
        body: String,
    },
    /// `<<< word`
    HereString { fd: u32, target: Word },
}

/// `<(cmd)` / `>(cmd)` — process substitution, as a word part.
///
/// Implemented with a temporary file rather than `/dev/fd/N`: the `/dev/fd`
/// trick does not exist on Windows, and the point of this shell is that a
/// script behaves the same everywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcSubst {
    pub src: String,
    /// `true` for `<(…)`, where the command writes and the consumer reads.
    pub reading: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    Word(Word),
    /// `NAME=value` in command position.
    Assign { name: String, value: Word },
    /// `NAME=(a b c)` — an array assignment.
    ArrayAssign { name: String, items: Vec<Word> },
    Redirect(Redirect),
    Pipe,
    /// `|&` — pipe stdout and stderr (bash/zsh).
    PipeBoth,
    AndIf,
    OrIf,
    Semi,
    /// `;;` in a case statement.
    DSemi,
    Amp,
    Newline,
    LParen,
    RParen,
    /// `{` as a command group, only where a reserved word may appear.
    LBrace,
    RBrace,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LexError {
    pub message: String,
    /// Byte offset where it went wrong, for an error the user can locate.
    pub at: usize,
}

impl std::fmt::Display for LexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (at byte {})", self.message, self.at)
    }
}

impl std::error::Error for LexError {}

struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    /// Inside `[[ ... ]]`.
    ///
    /// `[[` is a keyword, not a command, so `&&` and `||` between the brackets
    /// belong to the *test* and not to the shell. Lexing them as shell
    /// operators splits `[[ -n x && -n y ]]` into two commands, and the second
    /// one is nonsense.
    in_dbracket: bool,
    /// Here-doc redirections still waiting for their body, in the order the
    /// bodies will appear.
    pending_heredocs: Vec<usize>,
}

/// Append `ch` to the pending literal, flushing it first when the quoting
/// state changes. A `Part::Lit` carries one `quoted` flag for all of its text,
/// and that flag decides whether glob metacharacters are live — so `'a'*` and
/// `\a*` have to end their quoted run before the `*` joins the word, or the
/// `*` is taken literally.
fn push_lit(parts: &mut Vec<Part>, lit: &mut String, lit_quoted: &mut bool, ch: char, quoted: bool) {
    if !lit.is_empty() && *lit_quoted != quoted {
        parts.push(Part::Lit {
            text: std::mem::take(lit),
            quoted: *lit_quoted,
        });
    }
    *lit_quoted = quoted;
    lit.push(ch);
}

/// Characters that end an unquoted word.
fn is_word_end(c: u8) -> bool {
    matches!(
        c,
        b' ' | b'\t' | b'\n' | b'|' | b'&' | b';' | b'(' | b')' | b'<' | b'>'
    )
}

fn is_name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Tokenize one input. Returns tokens in order; here-doc bodies are attached
/// to their redirections.
pub fn lex(input: &str) -> Result<Vec<Token>, LexError> {
    let mut lx = Lexer {
        src: input.as_bytes(),
        pos: 0,
        in_dbracket: false,
        pending_heredocs: Vec::new(),
    };
    lx.run()
}

impl<'a> Lexer<'a> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn peek_at(&self, off: usize) -> Option<u8> {
        self.src.get(self.pos + off).copied()
    }

    /// Take one whole character, not one byte.
    ///
    /// The scanner compares ASCII operators byte-wise, which is correct because
    /// every shell metacharacter is ASCII. Literal text is not: pushing a byte
    /// as a `char` turned `é` (C3 A9) into `Ã©`, corrupting every non-ASCII
    /// argument that reached a command.
    fn take_utf8(&mut self) -> Option<char> {
        let first = self.peek()?;
        let len = if first < 0x80 {
            1
        } else if first >> 5 == 0b110 {
            2
        } else if first >> 4 == 0b1110 {
            3
        } else if first >> 3 == 0b11110 {
            4
        } else {
            // A stray continuation byte: consume it so the scanner cannot
            // stall, and report it as the replacement character.
            self.pos += 1;
            return Some('\u{FFFD}');
        };
        let end = (self.pos + len).min(self.src.len());
        let slice = &self.src[self.pos..end];
        let c = std::str::from_utf8(slice)
            .ok()
            .and_then(|s| s.chars().next())
            .unwrap_or('\u{FFFD}');
        self.pos = end;
        Some(c)
    }

    fn bump(&mut self) -> Option<u8> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    fn err<T>(&self, message: &str) -> Result<T, LexError> {
        Err(LexError {
            message: message.to_string(),
            at: self.pos,
        })
    }

    fn run(&mut self) -> Result<Vec<Token>, LexError> {
        let mut out: Vec<Token> = Vec::new();

        while let Some(c) = self.peek() {
            match c {
                b' ' | b'\t' => {
                    self.pos += 1;
                }
                b'\\' if self.peek_at(1) == Some(b'\n') => {
                    // Line continuation: not a token at all.
                    self.pos += 2;
                }
                b'\n' => {
                    self.pos += 1;
                    out.push(Token::Newline);
                    // Here-doc bodies start on the line after the operator.
                    self.read_pending_heredocs(&mut out)?;
                }
                b'#' => {
                    while let Some(c) = self.peek() {
                        if c == b'\n' {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                // Inside `[[ ]]` these are part of the test expression.
                b'|' | b'&' if self.in_dbracket => {
                    let word = self.read_operator_word();
                    out.push(Token::Word(word));
                }
                b'|' => {
                    self.pos += 1;
                    match self.peek() {
                        Some(b'|') => {
                            self.pos += 1;
                            out.push(Token::OrIf);
                        }
                        Some(b'&') => {
                            self.pos += 1;
                            out.push(Token::PipeBoth);
                        }
                        _ => out.push(Token::Pipe),
                    }
                }
                b'&' => {
                    self.pos += 1;
                    match self.peek() {
                        Some(b'&') => {
                            self.pos += 1;
                            out.push(Token::AndIf);
                        }
                        Some(b'>') => {
                            // `&>file` — both streams, bash/zsh.
                            self.pos += 1;
                            let append = if self.peek() == Some(b'>') {
                                self.pos += 1;
                                true
                            } else {
                                false
                            };
                            let target = self.read_word()?;
                            out.push(Token::Redirect(Redirect::Out {
                                fd: 1,
                                target,
                                append,
                            }));
                            out.push(Token::Redirect(Redirect::Dup {
                                fd: 2,
                                target_fd: Some(1),
                                write: true,
                            }));
                        }
                        _ => out.push(Token::Amp),
                    }
                }
                b';' => {
                    self.pos += 1;
                    if self.peek() == Some(b';') {
                        self.pos += 1;
                        out.push(Token::DSemi);
                    } else {
                        out.push(Token::Semi);
                    }
                }
                b'(' => {
                    self.pos += 1;
                    out.push(Token::LParen);
                }
                b')' => {
                    self.pos += 1;
                    out.push(Token::RParen);
                }
                // `<(cmd)` is a word, not a redirection — it has to be caught
                // before `<` is read as one.
                b'<' | b'>' if self.peek_at(1) == Some(b'(') => {
                    let reading = c == b'<';
                    self.pos += 2;
                    let src = self.read_balanced(b'(', b')', 1)?;
                    out.push(Token::Word(Word(vec![Part::ProcSubst { src, reading }])));
                }
                b'<' | b'>' => {
                    let redir = self.read_redirect(0, false)?;
                    if let Token::Redirect(Redirect::HereDoc { .. }) = &redir {
                        self.pending_heredocs.push(out.len());
                    }
                    out.push(redir);
                }
                c if c.is_ascii_digit() => {
                    // Possibly an fd prefix: `2>`, `2>>`, `2>&1`.
                    let start = self.pos;
                    let mut n = 0usize;
                    while let Some(d) = self.peek() {
                        if d.is_ascii_digit() {
                            n = n * 10 + (d - b'0') as usize;
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    if matches!(self.peek(), Some(b'<') | Some(b'>')) {
                        let redir = self.read_redirect(n as u32, true)?;
                        if let Token::Redirect(Redirect::HereDoc { .. }) = &redir {
                            self.pending_heredocs.push(out.len());
                        }
                        out.push(redir);
                    } else {
                        // Just a word that happens to start with digits.
                        self.pos = start;
                        out.push(self.read_word_or_assign()?);
                    }
                }
                _ => {
                    let tok = self.read_word_or_assign()?;
                    // Track the bracket depth so the rules above apply only
                    // between them.
                    if let Token::Word(w) = &tok {
                        match w.as_literal().as_deref() {
                            Some("[[") => self.in_dbracket = true,
                            Some("]]") => self.in_dbracket = false,
                            _ => {}
                        }
                    }
                    out.push(tok);
                }
            }
        }

        if !self.pending_heredocs.is_empty() {
            // The body never arrived. Reporting it beats hanging or silently
            // running the command with an empty stdin.
            return self.err("unterminated here-document");
        }
        Ok(out)
    }

    /// `&&`, `||`, `|` or `&` as a literal word, for inside `[[ ]]`.
    fn read_operator_word(&mut self) -> Word {
        let mut text = String::new();
        while let Some(c) = self.peek() {
            if matches!(c, b'&' | b'|') {
                text.push(c as char);
                self.pos += 1;
            } else {
                break;
            }
        }
        Word(vec![Part::Lit {
            text,
            quoted: false,
        }])
    }

    /// Read `<`, `>` and friends. `fd` is an explicit leading number.
    fn read_redirect(&mut self, fd: u32, explicit_fd: bool) -> Result<Token, LexError> {
        let op = self.bump().expect("caller checked");
        match op {
            b'<' => match self.peek() {
                Some(b'<') => {
                    self.pos += 1;
                    if self.peek() == Some(b'<') {
                        // `<<<` here-string
                        self.pos += 1;
                        let target = self.read_word()?;
                        return Ok(Token::Redirect(Redirect::HereString {
                            fd: if explicit_fd { fd } else { 0 },
                            target,
                        }));
                    }
                    let strip_tabs = if self.peek() == Some(b'-') {
                        self.pos += 1;
                        true
                    } else {
                        false
                    };
                    self.skip_blanks();
                    let (delimiter, expand) = self.read_heredoc_delimiter()?;
                    Ok(Token::Redirect(Redirect::HereDoc {
                        fd: if explicit_fd { fd } else { 0 },
                        delimiter,
                        strip_tabs,
                        expand,
                        body: String::new(),
                    }))
                }
                Some(b'&') => {
                    self.pos += 1;
                    let target_fd = self.read_dup_target()?;
                    Ok(Token::Redirect(Redirect::Dup {
                        fd: if explicit_fd { fd } else { 0 },
                        target_fd,
                        write: false,
                    }))
                }
                Some(b'>') => {
                    self.pos += 1;
                    let target = self.read_word()?;
                    Ok(Token::Redirect(Redirect::ReadWrite {
                        fd: if explicit_fd { fd } else { 0 },
                        target,
                    }))
                }
                _ => {
                    let target = self.read_word()?;
                    Ok(Token::Redirect(Redirect::In {
                        fd: if explicit_fd { fd } else { 0 },
                        target,
                    }))
                }
            },
            b'>' => match self.peek() {
                Some(b'>') => {
                    self.pos += 1;
                    let target = self.read_word()?;
                    Ok(Token::Redirect(Redirect::Out {
                        fd: if explicit_fd { fd } else { 1 },
                        target,
                        append: true,
                    }))
                }
                Some(b'&') => {
                    self.pos += 1;
                    let target_fd = self.read_dup_target()?;
                    Ok(Token::Redirect(Redirect::Dup {
                        fd: if explicit_fd { fd } else { 1 },
                        target_fd,
                        write: true,
                    }))
                }
                Some(b'|') => {
                    self.pos += 1;
                    let target = self.read_word()?;
                    Ok(Token::Redirect(Redirect::OutClobber {
                        fd: if explicit_fd { fd } else { 1 },
                        target,
                    }))
                }
                _ => {
                    let target = self.read_word()?;
                    Ok(Token::Redirect(Redirect::Out {
                        fd: if explicit_fd { fd } else { 1 },
                        target,
                        append: false,
                    }))
                }
            },
            _ => self.err("not a redirection"),
        }
    }

    /// `>&1`, `>&-`, or `>&file` (which bash treats as a plain redirect).
    fn read_dup_target(&mut self) -> Result<Option<u32>, LexError> {
        self.skip_blanks();
        if self.peek() == Some(b'-') {
            self.pos += 1;
            return Ok(None); // close the descriptor
        }
        let start = self.pos;
        let mut n = 0u32;
        let mut any = false;
        while let Some(d) = self.peek() {
            if d.is_ascii_digit() {
                n = n * 10 + (d - b'0') as u32;
                self.pos += 1;
                any = true;
            } else {
                break;
            }
        }
        if !any {
            self.pos = start;
            return self.err("expected a file descriptor or '-' after >&");
        }
        Ok(Some(n))
    }

    fn skip_blanks(&mut self) {
        while matches!(self.peek(), Some(b' ') | Some(b'\t')) {
            self.pos += 1;
        }
    }

    /// The delimiter after `<<`. Quoting it turns off expansion in the body.
    fn read_heredoc_delimiter(&mut self) -> Result<(String, bool), LexError> {
        let mut out = String::new();
        let mut expand = true;
        match self.peek() {
            Some(q @ (b'\'' | b'"')) => {
                expand = false;
                self.pos += 1;
                loop {
                    match self.bump() {
                        Some(c) if c == q => break,
                        Some(c) => out.push(c as char),
                        None => return self.err("unterminated here-document delimiter"),
                    }
                }
            }
            _ => {
                while let Some(c) = self.peek() {
                    if is_word_end(c) {
                        break;
                    }
                    if c == b'\\' {
                        // An escaped delimiter also suppresses expansion.
                        expand = false;
                        self.pos += 1;
                        continue;
                    }
                    out.push(c as char);
                    self.pos += 1;
                }
            }
        }
        if out.is_empty() {
            return self.err("here-document needs a delimiter");
        }
        Ok((out, expand))
    }

    /// Consume the body lines for every here-doc opened on the line just ended.
    fn read_pending_heredocs(&mut self, out: &mut [Token]) -> Result<(), LexError> {
        let pending = std::mem::take(&mut self.pending_heredocs);
        for idx in pending {
            let (delim, strip) = match &out[idx] {
                Token::Redirect(Redirect::HereDoc {
                    delimiter,
                    strip_tabs,
                    ..
                }) => (delimiter.clone(), *strip_tabs),
                _ => continue,
            };

            let mut body = String::new();
            loop {
                if self.pos >= self.src.len() {
                    return self.err("unterminated here-document");
                }
                // One line, without its newline.
                let start = self.pos;
                while let Some(c) = self.peek() {
                    if c == b'\n' {
                        break;
                    }
                    self.pos += 1;
                }
                let raw = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                // Step over the newline if there is one.
                if self.peek() == Some(b'\n') {
                    self.pos += 1;
                }

                let line = if strip {
                    raw.trim_start_matches('\t').to_string()
                } else {
                    raw.clone()
                };
                if line == delim {
                    break;
                }
                body.push_str(&line);
                body.push('\n');
            }

            if let Token::Redirect(Redirect::HereDoc { body: slot, .. }) = &mut out[idx] {
                *slot = body;
            }
        }
        Ok(())
    }

    /// A word, or `NAME=value` when it looks like an assignment.
    fn read_word_or_assign(&mut self) -> Result<Token, LexError> {
        let start = self.pos;
        // An assignment is NAME= with a valid name and an unquoted `=`.
        if is_name_start(self.peek().unwrap_or(b'=')) {
            let mut i = self.pos;
            while let Some(c) = self.src.get(i).copied() {
                if is_name_char(c) {
                    i += 1;
                } else {
                    break;
                }
            }
            if self.src.get(i).copied() == Some(b'=') {
                let name = String::from_utf8_lossy(&self.src[self.pos..i]).into_owned();
                self.pos = i + 1;
                // `name=(a b c)` — an array, not a word starting with `(`.
                if self.peek() == Some(b'(') {
                    self.pos += 1;
                    let mut items = Vec::new();
                    loop {
                        self.skip_blanks();
                        while matches!(self.peek(), Some(b'\n')) {
                            self.pos += 1;
                            self.skip_blanks();
                        }
                        match self.peek() {
                            None => return self.err("unterminated array assignment"),
                            Some(b')') => {
                                self.pos += 1;
                                break;
                            }
                            _ => items.push(self.read_word()?),
                        }
                    }
                    return Ok(Token::ArrayAssign { name, items });
                }
                let value = if matches!(self.peek(), None | Some(b' ') | Some(b'\t') | Some(b'\n')) {
                    Word::default()
                } else {
                    self.read_word()?
                };
                return Ok(Token::Assign { name, value });
            }
        }
        self.pos = start;
        Ok(Token::Word(self.read_word()?))
    }

    /// One word, with quoting resolved into parts.
    fn read_word(&mut self) -> Result<Word, LexError> {
        self.skip_blanks();
        let mut parts: Vec<Part> = Vec::new();
        let mut lit = String::new();
        let mut lit_quoted = false;
        let at_start = parts.is_empty() && lit.is_empty();

        // A leading `~` is only a home-directory reference at the start.
        if at_start && self.peek() == Some(b'~') {
            let save = self.pos;
            self.pos += 1;
            let mut user = String::new();
            while let Some(c) = self.peek() {
                if is_name_char(c) || c == b'-' {
                    user.push(c as char);
                    self.pos += 1;
                } else {
                    break;
                }
            }
            // `~` must be followed by `/`, end of word, or nothing — otherwise
            // it is a literal (`~foo` with a weird tail).
            if matches!(self.peek(), None | Some(b'/')) || self.peek().is_some_and(is_word_end) {
                parts.push(Part::Tilde {
                    user: (!user.is_empty()).then_some(user),
                });
            } else {
                self.pos = save;
            }
        }

        loop {
            let Some(c) = self.peek() else { break };
            if is_word_end(c) {
                break;
            }
            match c {
                b'\\' => {
                    self.pos += 1;
                    match self.bump() {
                        // A backslash-newline inside a word disappears.
                        Some(b'\n') => {}
                        Some(e) => {
                            push_lit(&mut parts, &mut lit, &mut lit_quoted, e as char, true);
                        }
                        None => {
                            push_lit(&mut parts, &mut lit, &mut lit_quoted, '\\', false);
                        }
                    }
                }
                b'\'' => {
                    // Single quotes: everything is literal, including `$`.
                    self.pos += 1;
                    // Flush what came before, so quoting is per-part.
                    if !lit.is_empty() {
                        parts.push(Part::Lit {
                            text: std::mem::take(&mut lit),
                            quoted: lit_quoted,
                        });
                    }
                    loop {
                        match self.peek() {
                            Some(b'\'') => {
                                self.pos += 1;
                                break;
                            }
                            Some(_) => {
                                if let Some(ch) = self.take_utf8() {
                                    lit.push(ch);
                                }
                            }
                            None => return self.err("unterminated single quote"),
                        }
                    }
                    // Always emitted, so `''` survives as an empty argument.
                    parts.push(Part::Lit {
                        text: std::mem::take(&mut lit),
                        quoted: true,
                    });
                    lit_quoted = false;
                }
                b'"' => {
                    self.pos += 1;
                    // Flush what came before, so quoting is per-part.
                    if !lit.is_empty() {
                        parts.push(Part::Lit {
                            text: std::mem::take(&mut lit),
                            quoted: lit_quoted,
                        });
                    }
                    // Did this quoted section contribute anything? `""` has to
                    // survive as an empty argument, but `"$x"` must not drag a
                    // trailing empty part along with it.
                    let parts_before = parts.len();
                    loop {
                        match self.peek() {
                            Some(b'"') => {
                                self.pos += 1;
                                break;
                            }
                            Some(b'\\') => {
                                self.pos += 1;
                                match self.bump() {
                                    // Inside double quotes a backslash only
                                    // escapes these; otherwise it stays.
                                    Some(e @ (b'"' | b'\\' | b'$' | b'`')) => {
                                        lit.push(e as char)
                                    }
                                    Some(b'\n') => {}
                                    Some(e) => {
                                        lit.push('\\');
                                        lit.push(e as char);
                                    }
                                    None => return self.err("unterminated double quote"),
                                }
                            }
                            Some(b'$') => {
                                if !lit.is_empty() {
                                    parts.push(Part::Lit {
                                        text: std::mem::take(&mut lit),
                                        quoted: true,
                                    });
                                }
                                let p = self.read_dollar(true)?;
                                parts.push(p);
                            }
                            Some(b'`') => {
                                if !lit.is_empty() {
                                    parts.push(Part::Lit {
                                        text: std::mem::take(&mut lit),
                                        quoted: true,
                                    });
                                }
                                let src = self.read_backticks()?;
                                parts.push(Part::Command { src, quoted: true });
                            }
                            Some(_) => {
                                if let Some(ch) = self.take_utf8() {
                                    lit.push(ch);
                                }
                            }
                            None => return self.err("unterminated double quote"),
                        }
                    }
                    // Keep the tail only when it carries text, or when the
                    // whole quoted section was empty — `""` is an empty
                    // argument, while `"$x"` is just its expansion.
                    if !lit.is_empty() || parts.len() == parts_before {
                        parts.push(Part::Lit {
                            text: std::mem::take(&mut lit),
                            quoted: true,
                        });
                    }
                    lit_quoted = false;
                }
                b'$' => {
                    if !lit.is_empty() {
                        parts.push(Part::Lit {
                            text: std::mem::take(&mut lit),
                            quoted: lit_quoted,
                        });
                        lit_quoted = false;
                    }
                    let p = self.read_dollar(false)?;
                    parts.push(p);
                }
                b'`' => {
                    if !lit.is_empty() {
                        parts.push(Part::Lit {
                            text: std::mem::take(&mut lit),
                            quoted: lit_quoted,
                        });
                        lit_quoted = false;
                    }
                    let src = self.read_backticks()?;
                    parts.push(Part::Command {
                        src,
                        quoted: false,
                    });
                }
                _ => {
                    if let Some(ch) = self.take_utf8() {
                        push_lit(&mut parts, &mut lit, &mut lit_quoted, ch, false);
                    }
                }
            }
        }

        if !lit.is_empty() {
            parts.push(Part::Lit {
                text: lit,
                quoted: lit_quoted,
            });
        }
        Ok(Word(parts))
    }

    /// Everything after a `$`.
    fn read_dollar(&mut self, in_quotes: bool) -> Result<Part, LexError> {
        self.pos += 1; // the '$'
        match self.peek() {
            Some(b'(') => {
                if self.peek_at(1) == Some(b'(') {
                    self.pos += 2;
                    let src = self.read_balanced(b'(', b')', 2)?;
                    Ok(Part::Arith { src })
                } else {
                    self.pos += 1;
                    let src = self.read_balanced(b'(', b')', 1)?;
                    Ok(Part::Command {
                        src,
                        quoted: in_quotes,
                    })
                }
            }
            Some(b'{') => {
                self.pos += 1;
                self.read_braced_param(in_quotes)
            }
            Some(c) if is_name_start(c) => {
                let mut name = String::new();
                while let Some(c) = self.peek() {
                    if is_name_char(c) {
                        name.push(c as char);
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                Ok(Part::Param {
                    name,
                    modifier: None,
                    quoted: in_quotes,
                    index: None,
                })
            }
            // Positional and special parameters: $1, $?, $$, $#, $@, $*, $!, $0, $-
            Some(c @ (b'0'..=b'9' | b'?' | b'$' | b'#' | b'@' | b'*' | b'!' | b'-')) => {
                self.pos += 1;
                Ok(Part::Param {
                    name: (c as char).to_string(),
                    modifier: None,
                    quoted: in_quotes,
                    index: None,
                })
            }
            // A bare `$` is a literal dollar.
            _ => Ok(Part::Lit {
                text: "$".to_string(),
                quoted: in_quotes,
            }),
        }
    }

    /// `${...}` with its modifier.
    fn read_braced_param(&mut self, in_quotes: bool) -> Result<Part, LexError> {
        // `${#name}` is a length.
        if self.peek() == Some(b'#') && self.peek_at(1) != Some(b'}') {
            self.pos += 1;
            let name = self.read_param_name()?;
            let index = self.read_subscript()?;
            if self.bump() != Some(b'}') {
                return self.err("expected '}' after ${#name");
            }
            return Ok(Part::Param {
                name,
                modifier: Some(ParamModifier::Length),
                quoted: in_quotes,
                index,
            });
        }

        let name = self.read_param_name()?;
        let index = self.read_subscript()?;
        let modifier = match self.peek() {
            Some(b'}') => {
                self.pos += 1;
                None
            }
            Some(b':') => {
                self.pos += 1;
                let op = self.bump();
                let word = self.read_until_brace(in_quotes)?;
                match op {
                    Some(b'-') => Some(ParamModifier::DefaultIfEmpty(word)),
                    Some(b'=') => Some(ParamModifier::AssignIfEmpty(word)),
                    Some(b'+') => Some(ParamModifier::AlternateIfSet(word)),
                    Some(b'?') => Some(ParamModifier::ErrorIfEmpty(word)),
                    _ => return self.err("unsupported ${name:...} modifier"),
                }
            }
            Some(b'-') => {
                self.pos += 1;
                Some(ParamModifier::DefaultIfUnset(
                    self.read_until_brace(in_quotes)?,
                ))
            }
            Some(b'#') => {
                self.pos += 1;
                let longest = if self.peek() == Some(b'#') {
                    self.pos += 1;
                    true
                } else {
                    false
                };
                Some(ParamModifier::StripPrefix {
                    pattern: self.read_until_brace(in_quotes)?,
                    longest,
                })
            }
            Some(b'%') => {
                self.pos += 1;
                let longest = if self.peek() == Some(b'%') {
                    self.pos += 1;
                    true
                } else {
                    false
                };
                Some(ParamModifier::StripSuffix {
                    pattern: self.read_until_brace(in_quotes)?,
                    longest,
                })
            }
            _ => return self.err("unsupported parameter expansion"),
        };
        Ok(Part::Param {
            name,
            modifier,
            quoted: in_quotes,
            index,
        })
    }

    /// `[1]`, `[@]`, `[*]` after a parameter name.
    ///
    /// Returned as written; the index is evaluated at expansion time so
    /// `${arr[i+1]}` works.
    fn read_subscript(&mut self) -> Result<Option<String>, LexError> {
        if self.peek() != Some(b'[') {
            return Ok(None);
        }
        self.pos += 1;
        let mut out = String::new();
        let mut depth = 1usize;
        loop {
            match self.peek() {
                None => return self.err("unterminated array subscript"),
                Some(b'[') => {
                    depth += 1;
                    out.push('[');
                    self.pos += 1;
                }
                Some(b']') => {
                    depth -= 1;
                    self.pos += 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(']');
                }
                Some(_) => {
                    if let Some(c) = self.take_utf8() {
                        out.push(c);
                    }
                }
            }
        }
        Ok(Some(out))
    }

    fn read_param_name(&mut self) -> Result<String, LexError> {
        let mut name = String::new();
        match self.peek() {
            Some(c) if is_name_start(c) => {
                while let Some(c) = self.peek() {
                    if is_name_char(c) {
                        name.push(c as char);
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
            Some(c @ (b'0'..=b'9' | b'?' | b'$' | b'#' | b'@' | b'*' | b'!' | b'-')) => {
                name.push(c as char);
                self.pos += 1;
            }
            _ => return self.err("expected a parameter name"),
        }
        Ok(name)
    }

    /// The word part of a `${name:-word}`, up to the matching brace.
    fn read_until_brace(&mut self, in_quotes: bool) -> Result<Vec<Part>, LexError> {
        let mut parts = Vec::new();
        let mut lit = String::new();
        let mut depth = 1usize;
        loop {
            match self.peek() {
                None => return self.err("unterminated parameter expansion"),
                Some(b'}') => {
                    depth -= 1;
                    self.pos += 1;
                    if depth == 0 {
                        break;
                    }
                    lit.push('}');
                }
                Some(b'{') => {
                    depth += 1;
                    lit.push('{');
                    self.pos += 1;
                }
                Some(b'\\') => {
                    self.pos += 1;
                    if let Some(e) = self.bump() {
                        lit.push(e as char);
                    }
                }
                Some(b'\'') => {
                    self.pos += 1;
                    loop {
                        match self.bump() {
                            Some(b'\'') => break,
                            Some(ch) => lit.push(ch as char),
                            None => return self.err("unterminated single quote"),
                        }
                    }
                }
                Some(b'$') => {
                    if !lit.is_empty() {
                        parts.push(Part::Lit {
                            text: std::mem::take(&mut lit),
                            quoted: in_quotes,
                        });
                    }
                    let p = self.read_dollar(in_quotes)?;
                    parts.push(p);
                }
                Some(_) => {
                    if let Some(ch) = self.take_utf8() {
                        lit.push(ch);
                    }
                }
            }
        }
        if !lit.is_empty() {
            parts.push(Part::Lit {
                text: lit,
                quoted: in_quotes,
            });
        }
        Ok(parts)
    }

    /// Inner text of a `$( ... )` or `$(( ... ))`, honouring nesting and
    /// quotes so `$(echo ")")` does not end early.
    fn read_balanced(&mut self, open: u8, close: u8, closers: usize) -> Result<String, LexError> {
        let mut depth = 1usize;
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return self.err("unterminated command substitution");
            };
            if c == b'\'' || c == b'"' {
                let q = c;
                out.push(c as char);
                self.pos += 1;
                loop {
                    match self.bump() {
                        Some(b'\\') if q == b'"' => {
                            out.push('\\');
                            if let Some(e) = self.bump() {
                                out.push(e as char);
                            }
                        }
                        Some(ch) if ch == q => {
                            out.push(ch as char);
                            break;
                        }
                        Some(ch) => out.push(ch as char),
                        None => return self.err("unterminated quote in substitution"),
                    }
                }
                continue;
            }
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    self.pos += 1;
                    // `$((` needs a second `)`.
                    if closers == 2 {
                        if self.peek() == Some(close) {
                            self.pos += 1;
                        } else {
                            return self.err("expected '))' to close arithmetic");
                        }
                    }
                    break;
                }
            }
            if let Some(ch) = self.take_utf8() {
                out.push(ch);
            }
        }
        Ok(out)
    }

    /// Backtick substitution. Kept because real scripts still use it.
    fn read_backticks(&mut self) -> Result<String, LexError> {
        self.pos += 1; // opening backtick
        let mut out = String::new();
        loop {
            match self.peek() {
                Some(b'`') => {
                    self.pos += 1;
                    break;
                }
                Some(b'\\') => {
                    self.pos += 1;
                    // Inside backticks a backslash escapes the next character.
                    if let Some(e) = self.bump() {
                        if e != b'`' {
                            out.push('\\');
                        }
                        out.push(e as char);
                    }
                }
                Some(_) => {
                    if let Some(ch) = self.take_utf8() {
                        out.push(ch);
                    }
                }
                None => return self.err("unterminated backtick substitution"),
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(s: &str) -> Vec<Token> {
        lex(s).unwrap_or_else(|e| panic!("lex {s:?}: {e}"))
    }

    fn words(s: &str) -> Vec<String> {
        toks(s)
            .into_iter()
            .filter_map(|t| match t {
                Token::Word(w) => Some(w.as_literal().unwrap_or_else(|| format!("{w:?}"))),
                _ => None,
            })
            .collect()
    }

    fn lit(text: &str, quoted: bool) -> Part {
        Part::Lit {
            text: text.to_string(),
            quoted,
        }
    }

    #[test]
    fn splits_a_simple_command() {
        assert_eq!(words("ls -la /tmp"), ["ls", "-la", "/tmp"]);
        // Runs of blanks and tabs are one separator.
        assert_eq!(words("  ls \t  -la  "), ["ls", "-la"]);
        assert!(toks("").is_empty());
        assert!(toks("   \t ").is_empty());
    }

    #[test]
    fn single_quotes_are_literal_all_the_way_down() {
        // The classic: nothing expands inside single quotes, not even `$`.
        let t = toks("echo '$HOME `date` \"x\" \\n *'");
        match &t[1] {
            Token::Word(w) => {
                assert_eq!(w.0, vec![lit("$HOME `date` \"x\" \\n *", true)]);
                assert!(!w.has_unquoted(), "a quoted word must not glob");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn double_quotes_expand_but_do_not_split() {
        let t = toks(r#"echo "hi $USER and $(date)""#);
        match &t[1] {
            Token::Word(w) => {
                assert_eq!(w.0.len(), 4, "{:?}", w.0);
                assert_eq!(w.0[0], lit("hi ", true));
                assert!(matches!(
                    &w.0[1],
                    Part::Param { name, quoted: true, .. } if name == "USER"
                ));
                assert_eq!(w.0[2], lit(" and ", true));
                assert!(matches!(
                    &w.0[3],
                    Part::Command { src, quoted: true } if src == "date"
                ));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn backslash_escaping_follows_the_quoting_context() {
        // Unquoted: a backslash escapes anything, and the result is quoted so
        // `\*` does not glob.
        let t = toks(r"echo a\ b \* \$HOME");
        let w: Vec<String> = t
            .iter()
            .filter_map(|x| match x {
                Token::Word(w) => w.as_literal(),
                _ => None,
            })
            .collect();
        assert_eq!(w, ["echo", "a b", "*", "$HOME"]);

        // Inside double quotes only `" \ $ \`` are escapable; anything else
        // keeps the backslash, which is what breaks naive implementations.
        let t = toks(r#"echo "a\"b" "c\nd" "e\\f" "g\$h""#);
        let w: Vec<String> = t
            .iter()
            .filter_map(|x| match x {
                Token::Word(w) => w.as_literal(),
                _ => None,
            })
            .collect();
        assert_eq!(w, ["echo", "a\"b", "c\\nd", "e\\f", "g$h"]);
    }

    #[test]
    fn an_empty_quoted_string_is_still_an_argument() {
        // `cmd ""` passes one empty argument; losing it changes argc.
        let t = toks(r#"cmd "" '' x"#);
        let count = t
            .iter()
            .filter(|x| matches!(x, Token::Word(_)))
            .count();
        assert_eq!(count, 4, "{t:?}");
        match &t[1] {
            Token::Word(w) => {
                assert_eq!(w.0, vec![lit("", true)]);
                assert!(!w.is_empty(), "an empty quoted word is not an absent word");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_quoted_expansion_does_not_drag_an_empty_part_along() {
        // `"$x"` is one part, not an expansion plus a stray empty literal —
        // the difference shows up as a spurious empty field after splitting.
        let t = toks(r#"echo "$x""#);
        match &t[1] {
            Token::Word(w) => {
                assert_eq!(w.0.len(), 1, "{:?}", w.0);
                assert!(matches!(&w.0[0], Part::Param { name, .. } if name == "x"));
            }
            other => panic!("{other:?}"),
        }
        // But a genuinely empty quoted word keeps its part.
        let t = toks(r#"echo """#);
        match &t[1] {
            Token::Word(w) => assert_eq!(w.0, vec![lit("", true)]),
            other => panic!("{other:?}"),
        }
        // And a trailing literal inside the quotes is kept.
        let t = toks(r#"echo "$x-suffix""#);
        match &t[1] {
            Token::Word(w) => {
                assert_eq!(w.0.len(), 2, "{:?}", w.0);
                assert_eq!(w.0[1], lit("-suffix", true));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn adjacent_quoting_concatenates_into_one_word() {
        // `"a"b'c'` is a single argument `abc`.
        let t = toks(r#"echo "a"b'c'"#);
        match &t[1] {
            Token::Word(w) => assert_eq!(w.as_literal().as_deref(), Some("abc")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parameters_in_all_their_spellings() {
        let t = toks("echo $HOME ${HOME} $1 $? $$ $# $@ $*");
        let names: Vec<String> = t
            .iter()
            .filter_map(|x| match x {
                Token::Word(w) => match w.0.first() {
                    Some(Part::Param { name, .. }) => Some(name.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(names, ["HOME", "HOME", "1", "?", "$", "#", "@", "*"]);
    }

    #[test]
    fn parameter_modifiers_parse() {
        let cases: Vec<(&str, fn(&ParamModifier) -> bool)> = vec![
            ("${v:-d}", |m| matches!(m, ParamModifier::DefaultIfEmpty(_))),
            ("${v-d}", |m| matches!(m, ParamModifier::DefaultIfUnset(_))),
            ("${v:=d}", |m| matches!(m, ParamModifier::AssignIfEmpty(_))),
            ("${v:+d}", |m| matches!(m, ParamModifier::AlternateIfSet(_))),
            ("${v:?msg}", |m| matches!(m, ParamModifier::ErrorIfEmpty(_))),
            ("${#v}", |m| matches!(m, ParamModifier::Length)),
            ("${v#p}", |m| {
                matches!(m, ParamModifier::StripPrefix { longest: false, .. })
            }),
            ("${v##p}", |m| {
                matches!(m, ParamModifier::StripPrefix { longest: true, .. })
            }),
            ("${v%p}", |m| {
                matches!(m, ParamModifier::StripSuffix { longest: false, .. })
            }),
            ("${v%%p}", |m| {
                matches!(m, ParamModifier::StripSuffix { longest: true, .. })
            }),
        ];
        for (src, check) in cases {
            let t = toks(&format!("echo {src}"));
            match &t[1] {
                Token::Word(w) => match &w.0[0] {
                    Part::Param { modifier: Some(m), .. } => {
                        assert!(check(m), "{src} gave {m:?}")
                    }
                    other => panic!("{src} gave {other:?}"),
                },
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_default_value_may_itself_expand() {
        let t = toks("echo ${EDITOR:-$FALLBACK}");
        match &t[1] {
            Token::Word(w) => match &w.0[0] {
                Part::Param {
                    modifier: Some(ParamModifier::DefaultIfEmpty(parts)),
                    ..
                } => {
                    assert!(matches!(&parts[0], Part::Param { name, .. } if name == "FALLBACK"));
                }
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn command_substitution_handles_nesting_and_quotes() {
        // The parenthesis inside the string must not end the substitution.
        let t = toks(r#"echo $(echo "a)b")"#);
        match &t[1] {
            Token::Word(w) => match &w.0[0] {
                Part::Command { src, .. } => assert_eq!(src, r#"echo "a)b""#),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }

        // Nested substitutions.
        let t = toks("echo $(dirname $(which ls))");
        match &t[1] {
            Token::Word(w) => match &w.0[0] {
                Part::Command { src, .. } => assert_eq!(src, "dirname $(which ls)"),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn backticks_still_work_because_real_scripts_use_them() {
        let t = toks("echo `uname -a`");
        match &t[1] {
            Token::Word(w) => match &w.0[0] {
                Part::Command { src, quoted: false } => assert_eq!(src, "uname -a"),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn arithmetic_is_its_own_part() {
        let t = toks("echo $((1 + 2 * (3 - 1)))");
        match &t[1] {
            Token::Word(w) => match &w.0[0] {
                Part::Arith { src } => assert_eq!(src, "1 + 2 * (3 - 1)"),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn tilde_only_counts_at_the_start_of_a_word() {
        let t = toks("cd ~ ; ls ~/src ; echo a~b");
        let parts: Vec<&Part> = t
            .iter()
            .filter_map(|x| match x {
                Token::Word(w) => w.0.first(),
                _ => None,
            })
            .collect();
        assert!(matches!(parts[1], Part::Tilde { user: None }));
        assert!(matches!(parts[3], Part::Tilde { user: None }));
        // `a~b` is literal — a tilde in the middle is not a home directory.
        assert!(matches!(parts[5], Part::Lit { text, .. } if text == "a~b"));

        let t = toks("ls ~alice/docs");
        match &t[1] {
            Token::Word(w) => assert!(
                matches!(&w.0[0], Part::Tilde { user: Some(u) } if u == "alice"),
                "{:?}", w.0
            ),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn operators_are_distinguished_from_their_doubles() {
        let t = toks("a | b || c && d ; e ;; f &");
        assert_eq!(
            t.iter()
                .filter(|x| !matches!(x, Token::Word(_)))
                .cloned()
                .collect::<Vec<_>>(),
            vec![
                Token::Pipe,
                Token::OrIf,
                Token::AndIf,
                Token::Semi,
                Token::DSemi,
                Token::Amp,
            ]
        );
        // `|&` is bash/zsh for "pipe both streams".
        assert!(toks("a |& b").contains(&Token::PipeBoth));
    }

    #[test]
    fn redirections_cover_the_forms_people_use() {
        let r: Vec<Redirect> = toks("cmd < in > out 2>> log 2>&1 >| force <> rw <<< here")
            .into_iter()
            .filter_map(|t| match t {
                Token::Redirect(r) => Some(r),
                _ => None,
            })
            .collect();

        assert!(matches!(&r[0], Redirect::In { fd: 0, .. }));
        assert!(matches!(&r[1], Redirect::Out { fd: 1, append: false, .. }));
        assert!(matches!(&r[2], Redirect::Out { fd: 2, append: true, .. }));
        assert!(matches!(
            &r[3],
            Redirect::Dup { fd: 2, target_fd: Some(1), write: true }
        ));
        assert!(matches!(&r[4], Redirect::OutClobber { fd: 1, .. }));
        assert!(matches!(&r[5], Redirect::ReadWrite { fd: 0, .. }));
        assert!(matches!(&r[6], Redirect::HereString { fd: 0, .. }));
    }

    #[test]
    fn and_redirect_sends_both_streams() {
        // `&>file` is one token in the source but two redirections in effect.
        let r: Vec<Redirect> = toks("cmd &> out")
            .into_iter()
            .filter_map(|t| match t {
                Token::Redirect(r) => Some(r),
                _ => None,
            })
            .collect();
        assert_eq!(r.len(), 2);
        assert!(matches!(&r[0], Redirect::Out { fd: 1, append: false, .. }));
        assert!(matches!(
            &r[1],
            Redirect::Dup { fd: 2, target_fd: Some(1), write: true }
        ));

        // `&>>` appends.
        let r: Vec<Redirect> = toks("cmd &>> out")
            .into_iter()
            .filter_map(|t| match t {
                Token::Redirect(r) => Some(r),
                _ => None,
            })
            .collect();
        assert!(matches!(&r[0], Redirect::Out { append: true, .. }));
    }

    #[test]
    fn closing_a_descriptor_parses() {
        let r: Vec<Redirect> = toks("cmd 2>&-")
            .into_iter()
            .filter_map(|t| match t {
                Token::Redirect(r) => Some(r),
                _ => None,
            })
            .collect();
        assert!(matches!(&r[0], Redirect::Dup { fd: 2, target_fd: None, .. }));
    }

    #[test]
    fn a_number_is_only_an_fd_when_a_redirection_follows() {
        // `echo 2` must not lose the `2`.
        assert_eq!(words("echo 2"), ["echo", "2"]);
        assert_eq!(words("echo 2x"), ["echo", "2x"]);
        // But `2>` is a descriptor.
        assert!(toks("cmd 2> log")
            .iter()
            .any(|t| matches!(t, Token::Redirect(Redirect::Out { fd: 2, .. }))));
    }

    #[test]
    fn here_documents_capture_their_body() {
        let src = "cat <<EOF\nline one\nline two\nEOF\necho after";
        let r: Vec<Redirect> = toks(src)
            .into_iter()
            .filter_map(|t| match t {
                Token::Redirect(r) => Some(r),
                _ => None,
            })
            .collect();
        match &r[0] {
            Redirect::HereDoc {
                delimiter,
                body,
                expand,
                strip_tabs,
                ..
            } => {
                assert_eq!(delimiter, "EOF");
                assert_eq!(body, "line one\nline two\n");
                assert!(*expand, "an unquoted delimiter expands the body");
                assert!(!*strip_tabs);
            }
            other => panic!("{other:?}"),
        }
        // Tokens after the here-doc still lex.
        assert!(words(src).contains(&"after".to_string()));
    }

    #[test]
    fn a_quoted_heredoc_delimiter_turns_off_expansion() {
        for src in ["cat <<'EOF'\n$HOME\nEOF\n", "cat <<\"EOF\"\n$HOME\nEOF\n"] {
            let r: Vec<Redirect> = toks(src)
                .into_iter()
                .filter_map(|t| match t {
                    Token::Redirect(r) => Some(r),
                    _ => None,
                })
                .collect();
            match &r[0] {
                Redirect::HereDoc { expand, body, .. } => {
                    assert!(!*expand, "{src:?}");
                    assert_eq!(body, "$HOME\n");
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_dash_heredoc_strips_leading_tabs() {
        // `<<-` exists so a here-doc can be indented with the code around it.
        let src = "cat <<-EOF\n\t\tindented\n\tEOF\n";
        let r: Vec<Redirect> = toks(src)
            .into_iter()
            .filter_map(|t| match t {
                Token::Redirect(r) => Some(r),
                _ => None,
            })
            .collect();
        match &r[0] {
            Redirect::HereDoc { body, strip_tabs, .. } => {
                assert!(*strip_tabs);
                assert_eq!(body, "indented\n");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn two_here_documents_on_one_line_read_in_order() {
        let src = "cmd <<A <<B\nfirst\nA\nsecond\nB\n";
        let bodies: Vec<String> = toks(src)
            .into_iter()
            .filter_map(|t| match t {
                Token::Redirect(Redirect::HereDoc { body, .. }) => Some(body),
                _ => None,
            })
            .collect();
        assert_eq!(bodies, ["first\n", "second\n"]);
    }

    #[test]
    fn assignments_are_recognised_only_with_a_valid_name() {
        match &toks("FOO=bar cmd")[0] {
            Token::Assign { name, value } => {
                assert_eq!(name, "FOO");
                assert_eq!(value.as_literal().as_deref(), Some("bar"));
            }
            other => panic!("{other:?}"),
        }
        // Empty value.
        match &toks("FOO= cmd")[0] {
            Token::Assign { name, value } => {
                assert_eq!(name, "FOO");
                assert!(value.is_empty());
            }
            other => panic!("{other:?}"),
        }
        // Expansion on the right-hand side.
        match &toks("PATH=$HOME/bin:$PATH cmd")[0] {
            Token::Assign { value, .. } => assert!(value.0.len() >= 3, "{:?}", value.0),
            other => panic!("{other:?}"),
        }
        // Not assignments: an invalid name, or a comparison.
        assert!(matches!(&toks("1FOO=bar")[0], Token::Word(_)));
        assert!(matches!(&toks("a-b=c")[0], Token::Word(_)));
        assert!(matches!(&toks("=bare")[0], Token::Word(_)));
    }

    #[test]
    fn comments_run_to_end_of_line_only() {
        assert_eq!(words("ls # this is a comment"), ["ls"]);
        let t = toks("ls # comment\necho hi");
        assert!(words("ls # comment\necho hi").contains(&"hi".to_string()));
        assert!(t.contains(&Token::Newline));
        // A `#` inside a word is not a comment — `#` is only special at the
        // start of a word.
        assert_eq!(words("echo a#b"), ["echo", "a#b"]);
        assert_eq!(words("echo '#notacomment'"), ["echo", "#notacomment"]);
    }

    #[test]
    fn line_continuations_disappear() {
        assert_eq!(words("ls \\\n  -la"), ["ls", "-la"]);
        assert!(!toks("ls \\\n -la").contains(&Token::Newline));
        // Inside a word too.
        assert_eq!(words("echo ab\\\ncd"), ["echo", "abcd"]);
    }

    #[test]
    fn newlines_are_tokens_because_they_terminate_commands() {
        let t = toks("ls\npwd\n");
        assert_eq!(t.iter().filter(|x| **x == Token::Newline).count(), 2);
    }

    #[test]
    fn parentheses_are_tokens_for_subshells() {
        let t = toks("(cd /tmp && ls)");
        assert_eq!(t.first(), Some(&Token::LParen));
        assert_eq!(t.last(), Some(&Token::RParen));
    }

    #[test]
    fn unterminated_constructs_are_errors_with_a_position() {
        for bad in [
            "echo 'unclosed",
            "echo \"unclosed",
            "echo $(unclosed",
            "echo `unclosed",
            "echo ${unclosed",
            "cat <<EOF\nno delimiter\n",
            "cat <<\n",
        ] {
            let e = lex(bad).unwrap_err();
            assert!(!e.message.is_empty(), "{bad:?}");
            // The position is what lets an editor point at the problem.
            assert!(e.at <= bad.len(), "{bad:?} reported byte {}", e.at);
        }
    }

    #[test]
    fn a_real_command_line_lexes_end_to_end() {
        // Nothing exotic — just everything at once, which is where interactions
        // between the rules show up.
        let src = r#"FOO=1 grep -r "$pattern" src/ 2>/dev/null | head -20 && echo "found ${n:-0}" || echo 'none' #done"#;
        let t = toks(src);
        assert!(t.contains(&Token::Pipe));
        assert!(t.contains(&Token::AndIf));
        assert!(t.contains(&Token::OrIf));
        assert!(matches!(&t[0], Token::Assign { name, .. } if name == "FOO"));
        assert!(t
            .iter()
            .any(|x| matches!(x, Token::Redirect(Redirect::Out { fd: 2, .. }))));
    }

    #[test]
    fn non_ascii_text_survives_every_quoting_context() {
        // The scanner compares ASCII operators byte-wise, which is correct, but
        // literal text is not ASCII. Pushing a byte as a `char` turned `é`
        // (C3 A9) into `Ã©` and corrupted every non-ASCII argument.
        assert_eq!(words("echo héllo"), ["echo", "héllo"]);
        assert_eq!(words("echo 'héllo wörld'"), ["echo", "héllo wörld"]);
        assert_eq!(words(r#"echo "héllo 🚀""#), ["echo", "héllo 🚀"]);
        assert_eq!(words("echo ../café/naïve.txt"), ["echo", "../café/naïve.txt"]);

        // Inside a substitution and a `${...}` default too.
        let t = toks("echo $(echo café)");
        match &t[1] {
            Token::Word(w) => match &w.0[0] {
                Part::Command { src, .. } => assert_eq!(src, "echo café"),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
        let t = toks("echo `echo café`");
        match &t[1] {
            Token::Word(w) => match &w.0[0] {
                Part::Command { src, .. } => assert_eq!(src, "echo café"),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
        // And in a `${...}` default word.
        let t = toks("echo ${x:-café}");
        match &t[1] {
            Token::Word(w) => match &w.0[0] {
                Part::Param {
                    modifier: Some(ParamModifier::DefaultIfEmpty(parts)),
                    ..
                } => assert_eq!(parts[0], lit("café", false)),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn globs_stay_unquoted_so_they_can_expand_later() {
        // The distinction the whole part-with-quoting design exists for.
        let t = toks("ls *.rs '*.rs'");
        match (&t[1], &t[2]) {
            (Token::Word(unquoted), Token::Word(quoted)) => {
                assert!(unquoted.has_unquoted(), "*.rs must be able to glob");
                assert!(!quoted.has_unquoted(), "'*.rs' must stay literal");
            }
            other => panic!("{other:?}"),
        }
    }
}
