//! Grammar for the bundled shell: tokens in, executable tree out.
//!
//! Recursive descent over the POSIX `sh` grammar, with the precedence that
//! actually matters at a prompt:
//!
//! ```text
//! list      := and_or (( ';' | '&' | '\n' ) and_or)*
//! and_or    := pipeline (( '&&' | '||' ) pipeline)*     // left-associative
//! pipeline  := ['!'] command ('|' command)*
//! command   := simple | subshell | group | if | while | until | for | case | function
//! ```
//!
//! `&&` and `||` bind tighter than `;` and are *left*-associative with equal
//! precedence between themselves: `a || b && c` is `(a || b) && c`, not
//! `a || (b && c)`. Getting that backwards silently changes what a build script
//! does, which is why it has its own test.
//!
//! Reserved words are recognised only in command position, because `echo if`
//! has to print `if`.

use super::lexer::{Redirect, Token, Word};

/// A command with its redirections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Simple {
    /// `NAME=(a b c)` prefixes, kept separate because an array is not a word.
    pub array_assignments: Vec<(String, Vec<Word>)>,
    /// `FOO=bar` prefixes. With no command they set shell variables; with one
    /// they apply to that command's environment only.
    pub assignments: Vec<(String, Word)>,
    pub words: Vec<Word>,
    pub redirects: Vec<Redirect>,
}

/// One `case` branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseArm {
    /// `a|b|*.rs)` — alternatives are matched as glob patterns.
    pub patterns: Vec<Word>,
    pub body: List,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Simple(Simple),
    /// `( ... )` — runs in a subshell, so its `cd` and variables do not escape.
    Subshell { body: List, redirects: Vec<Redirect> },
    /// `{ ...; }` — grouping in the current shell.
    Group { body: List, redirects: Vec<Redirect> },
    If {
        /// `if`/`elif` conditions with their bodies, in order.
        branches: Vec<(List, List)>,
        otherwise: Option<List>,
        redirects: Vec<Redirect>,
    },
    While {
        condition: List,
        body: List,
        /// `until` is `while` with the condition inverted.
        until: bool,
        redirects: Vec<Redirect>,
    },
    For {
        var: String,
        /// `for x; do` with no `in` iterates the positional parameters.
        items: Option<Vec<Word>>,
        body: List,
        redirects: Vec<Redirect>,
    },
    Case {
        subject: Word,
        arms: Vec<CaseArm>,
        redirects: Vec<Redirect>,
    },
    /// `name() { ... }`
    Function { name: String, body: Box<Command> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pipeline {
    /// `! cmd` inverts the exit status.
    pub negated: bool,
    pub commands: Vec<Command>,
    /// Per-stage: whether stderr joins the pipe (`|&`).
    pub both_streams: Vec<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    And,
    Or,
}

/// A pipeline, plus the `&&`/`||` chain hanging off it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AndOr {
    pub first: Pipeline,
    pub rest: Vec<(Operator, Pipeline)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terminator {
    /// `;` or a newline — run and wait.
    Sequential,
    /// `&` — run in the background.
    Background,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct List {
    pub items: Vec<(AndOr, Terminator)>,
}

impl List {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ParseError {}

/// Words that are only reserved in command position.
const RESERVED: &[&str] = &[
    "if", "then", "elif", "else", "fi", "while", "until", "for", "do", "done", "case", "esac",
    "in", "function", "!", "{", "}",
];

fn is_reserved(w: &Word) -> Option<String> {
    w.as_literal().filter(|s| RESERVED.contains(&s.as_str()))
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
}

/// Parse a complete input.
pub fn parse(tokens: Vec<Token>) -> Result<List, ParseError> {
    let mut p = Parser { toks: tokens, pos: 0 };
    let list = p.parse_list(&[])?;
    if p.pos < p.toks.len() {
        return Err(ParseError {
            message: format!("unexpected {:?}", p.toks[p.pos]),
        });
    }
    Ok(list)
}

/// Lex and parse in one step.
pub fn parse_str(src: &str) -> Result<List, ParseError> {
    let toks = super::lexer::lex(src).map_err(|e| ParseError {
        message: e.to_string(),
    })?;
    parse(toks)
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.toks.get(self.pos)
    }

    fn err<T>(&self, message: impl Into<String>) -> Result<T, ParseError> {
        Err(ParseError {
            message: message.into(),
        })
    }

    /// Skip newlines, which are insignificant inside a construct.
    fn skip_newlines(&mut self) {
        while matches!(self.peek(), Some(Token::Newline)) {
            self.pos += 1;
        }
    }

    fn skip_separators(&mut self) {
        while matches!(self.peek(), Some(Token::Newline) | Some(Token::Semi)) {
            self.pos += 1;
        }
    }

    /// Is the next token a reserved word from `stop`? Used to end a body.
    fn at_any(&self, stop: &[&str]) -> bool {
        match self.peek() {
            Some(Token::Word(w)) => is_reserved(w).is_some_and(|k| stop.contains(&k.as_str())),
            Some(Token::RBrace) => stop.contains(&"}"),
            Some(Token::RParen) => stop.contains(&")"),
            Some(Token::DSemi) => stop.contains(&";;"),
            None => true,
            _ => false,
        }
    }

    fn eat_keyword(&mut self, kw: &str) -> bool {
        if let Some(Token::Word(w)) = self.peek() {
            if is_reserved(w).as_deref() == Some(kw) {
                self.pos += 1;
                return true;
            }
        }
        false
    }

    fn expect_keyword(&mut self, kw: &str) -> Result<(), ParseError> {
        if self.eat_keyword(kw) {
            Ok(())
        } else {
            self.err(format!("expected `{kw}`, found {:?}", self.peek()))
        }
    }

    /// `list` — and-or chains separated by `;`, `&` or newlines.
    fn parse_list(&mut self, stop: &[&str]) -> Result<List, ParseError> {
        let mut items = Vec::new();
        loop {
            self.skip_separators();
            if self.peek().is_none() || self.at_any(stop) {
                break;
            }
            let and_or = self.parse_and_or()?;
            // Whether a separator was consumed decides whether another command
            // may follow: checking `peek()` *after* consuming it looked at the
            // next command's first word and stopped the list every time.
            let (terminator, separated) = match self.peek() {
                Some(Token::Amp) => {
                    self.pos += 1;
                    (Terminator::Background, true)
                }
                Some(Token::Semi) | Some(Token::Newline) => {
                    self.pos += 1;
                    (Terminator::Sequential, true)
                }
                _ => (Terminator::Sequential, false),
            };
            items.push((and_or, terminator));
            if !separated {
                break;
            }
        }
        Ok(List { items })
    }

    /// `and_or` — left-associative `&&` / `||`.
    fn parse_and_or(&mut self) -> Result<AndOr, ParseError> {
        let first = self.parse_pipeline()?;
        let mut rest = Vec::new();
        loop {
            let op = match self.peek() {
                Some(Token::AndIf) => Operator::And,
                Some(Token::OrIf) => Operator::Or,
                _ => break,
            };
            self.pos += 1;
            // A newline after the operator is allowed, so a long chain can be
            // written across lines.
            self.skip_newlines();
            rest.push((op, self.parse_pipeline()?));
        }
        Ok(AndOr { first, rest })
    }

    fn parse_pipeline(&mut self) -> Result<Pipeline, ParseError> {
        let mut negated = false;
        while let Some(Token::Word(w)) = self.peek() {
            if is_reserved(w).as_deref() == Some("!") {
                negated = !negated;
                self.pos += 1;
                self.skip_newlines();
            } else {
                break;
            }
        }

        let mut commands = vec![self.parse_command()?];
        let mut both_streams = Vec::new();
        loop {
            let both = match self.peek() {
                Some(Token::Pipe) => false,
                Some(Token::PipeBoth) => true,
                _ => break,
            };
            self.pos += 1;
            self.skip_newlines();
            both_streams.push(both);
            commands.push(self.parse_command()?);
        }
        Ok(Pipeline {
            negated,
            commands,
            both_streams,
        })
    }

    fn parse_command(&mut self) -> Result<Command, ParseError> {
        match self.peek() {
            Some(Token::LParen) => {
                self.pos += 1;
                let body = self.parse_list(&[")"])?;
                if !matches!(self.peek(), Some(Token::RParen)) {
                    return self.err("expected `)` to close the subshell");
                }
                self.pos += 1;
                let redirects = self.parse_trailing_redirects();
                Ok(Command::Subshell { body, redirects })
            }
            Some(Token::LBrace) => {
                self.pos += 1;
                let body = self.parse_list(&["}"])?;
                if !matches!(self.peek(), Some(Token::RBrace)) {
                    return self.err("expected `}` to close the group");
                }
                self.pos += 1;
                let redirects = self.parse_trailing_redirects();
                Ok(Command::Group { body, redirects })
            }
            Some(Token::Word(w)) => {
                // `{` arrives as a word when it is written `{ cmd; }`, since
                // the lexer only knows it as a character.
                match is_reserved(w).as_deref() {
                    Some("if") => self.parse_if(),
                    Some("while") => self.parse_while(false),
                    Some("until") => self.parse_while(true),
                    Some("for") => self.parse_for(),
                    Some("case") => self.parse_case(),
                    Some("function") => self.parse_function_keyword(),
                    Some("{") => {
                        self.pos += 1;
                        let body = self.parse_list(&["}"])?;
                        self.expect_keyword("}")?;
                        let redirects = self.parse_trailing_redirects();
                        Ok(Command::Group { body, redirects })
                    }
                    Some(other) => self.err(format!("unexpected `{other}`")),
                    None => self.parse_simple(),
                }
            }
            Some(Token::Assign { .. })
            | Some(Token::ArrayAssign { .. })
            | Some(Token::Redirect(_)) => self.parse_simple(),
            other => self.err(format!("expected a command, found {other:?}")),
        }
    }

    /// Redirections written after a compound command: `done > log`.
    fn parse_trailing_redirects(&mut self) -> Vec<Redirect> {
        let mut out = Vec::new();
        while let Some(Token::Redirect(r)) = self.peek() {
            out.push(r.clone());
            self.pos += 1;
        }
        out
    }

    fn parse_simple(&mut self) -> Result<Command, ParseError> {
        let mut assignments = Vec::new();
        let mut array_assignments = Vec::new();
        let mut words: Vec<Word> = Vec::new();
        let mut redirects = Vec::new();

        loop {
            match self.peek() {
                Some(Token::Assign { name, value }) => {
                    // Only a prefix: `cmd FOO=bar` passes it as an argument.
                    if words.is_empty() {
                        assignments.push((name.clone(), value.clone()));
                    } else {
                        let mut w = Word(vec![super::lexer::Part::Lit {
                            text: format!("{name}="),
                            quoted: false,
                        }]);
                        w.0.extend(value.0.clone());
                        words.push(w);
                    }
                    self.pos += 1;
                }
                Some(Token::ArrayAssign { name, items }) => {
                    array_assignments.push((name.clone(), items.clone()));
                    self.pos += 1;
                }
                Some(Token::Redirect(r)) => {
                    redirects.push(r.clone());
                    self.pos += 1;
                }
                Some(Token::Word(w)) => {
                    // Reserved only in command position: once there is a
                    // command name, every following word is an argument, so
                    // `echo done` prints `done`. A body's terminator is found
                    // by `parse_list` before the next command starts.
                    if words.is_empty() && is_reserved(w).is_some() {
                        break;
                    }
                    // `name()` is a function definition, not a command.
                    if words.is_empty()
                        && matches!(self.toks.get(self.pos + 1), Some(Token::LParen))
                        && matches!(self.toks.get(self.pos + 2), Some(Token::RParen))
                    {
                        let name = w.as_literal().ok_or_else(|| ParseError {
                            message: "a function name cannot be an expansion".into(),
                        })?;
                        self.pos += 3;
                        self.skip_newlines();
                        let body = self.parse_command()?;
                        return Ok(Command::Function {
                            name,
                            body: Box::new(body),
                        });
                    }
                    words.push(w.clone());
                    self.pos += 1;
                }
                _ => break,
            }
        }

        if assignments.is_empty()
            && array_assignments.is_empty()
            && words.is_empty()
            && redirects.is_empty()
        {
            return self.err("empty command");
        }
        Ok(Command::Simple(Simple {
            array_assignments,
            assignments,
            words,
            redirects,
        }))
    }

    fn parse_if(&mut self) -> Result<Command, ParseError> {
        self.expect_keyword("if")?;
        let mut branches = Vec::new();
        let condition = self.parse_list(&["then"])?;
        if condition.is_empty() {
            return self.err("`if` needs a condition");
        }
        self.expect_keyword("then")?;
        let body = self.parse_list(&["elif", "else", "fi"])?;
        branches.push((condition, body));

        let mut otherwise = None;
        loop {
            if self.eat_keyword("elif") {
                let c = self.parse_list(&["then"])?;
                if c.is_empty() {
                    return self.err("`elif` needs a condition");
                }
                self.expect_keyword("then")?;
                let b = self.parse_list(&["elif", "else", "fi"])?;
                branches.push((c, b));
                continue;
            }
            if self.eat_keyword("else") {
                otherwise = Some(self.parse_list(&["fi"])?);
            }
            break;
        }
        self.expect_keyword("fi")?;
        Ok(Command::If {
            branches,
            otherwise,
            redirects: self.parse_trailing_redirects(),
        })
    }

    fn parse_while(&mut self, until: bool) -> Result<Command, ParseError> {
        self.expect_keyword(if until { "until" } else { "while" })?;
        let condition = self.parse_list(&["do"])?;
        if condition.is_empty() {
            return self.err("a loop needs a condition");
        }
        self.expect_keyword("do")?;
        let body = self.parse_list(&["done"])?;
        self.expect_keyword("done")?;
        Ok(Command::While {
            condition,
            body,
            until,
            redirects: self.parse_trailing_redirects(),
        })
    }

    fn parse_for(&mut self) -> Result<Command, ParseError> {
        self.expect_keyword("for")?;
        let var = match self.peek() {
            Some(Token::Word(w)) => {
                let name = w.as_literal().ok_or_else(|| ParseError {
                    message: "a loop variable cannot be an expansion".into(),
                })?;
                self.pos += 1;
                name
            }
            other => return self.err(format!("expected a loop variable, found {other:?}")),
        };

        // `in` is optional: without it the loop walks "$@".
        let items = if self.eat_keyword("in") {
            let mut list = Vec::new();
            while let Some(Token::Word(w)) = self.peek() {
                if is_reserved(w).is_some() {
                    break;
                }
                list.push(w.clone());
                self.pos += 1;
            }
            Some(list)
        } else {
            None
        };

        self.skip_separators();
        self.expect_keyword("do")?;
        let body = self.parse_list(&["done"])?;
        self.expect_keyword("done")?;
        Ok(Command::For {
            var,
            items,
            body,
            redirects: self.parse_trailing_redirects(),
        })
    }

    fn parse_case(&mut self) -> Result<Command, ParseError> {
        self.expect_keyword("case")?;
        let subject = match self.peek() {
            Some(Token::Word(w)) => {
                let w = w.clone();
                self.pos += 1;
                w
            }
            other => return self.err(format!("expected a word after `case`, found {other:?}")),
        };
        self.skip_newlines();
        self.expect_keyword("in")?;
        self.skip_newlines();

        let mut arms = Vec::new();
        loop {
            self.skip_newlines();
            if self.eat_keyword("esac") {
                break;
            }
            if self.peek().is_none() {
                return self.err("expected `esac`");
            }
            // An optional leading `(` before the pattern list.
            if matches!(self.peek(), Some(Token::LParen)) {
                self.pos += 1;
            }

            let mut patterns = Vec::new();
            loop {
                match self.peek() {
                    Some(Token::Word(w)) => {
                        patterns.push(w.clone());
                        self.pos += 1;
                    }
                    other => {
                        return self.err(format!("expected a case pattern, found {other:?}"))
                    }
                }
                match self.peek() {
                    Some(Token::Pipe) => {
                        self.pos += 1;
                        continue;
                    }
                    Some(Token::RParen) => {
                        self.pos += 1;
                        break;
                    }
                    other => {
                        return self.err(format!(
                            "expected `|` or `)` after a case pattern, found {other:?}"
                        ))
                    }
                }
            }

            let body = self.parse_list(&[";;", "esac"])?;
            if matches!(self.peek(), Some(Token::DSemi)) {
                self.pos += 1;
            }
            arms.push(CaseArm { patterns, body });
        }

        Ok(Command::Case {
            subject,
            arms,
            redirects: self.parse_trailing_redirects(),
        })
    }

    /// `function name { ... }` — the ksh/bash spelling.
    fn parse_function_keyword(&mut self) -> Result<Command, ParseError> {
        self.expect_keyword("function")?;
        let name = match self.peek() {
            Some(Token::Word(w)) => {
                let n = w.as_literal().ok_or_else(|| ParseError {
                    message: "a function name cannot be an expansion".into(),
                })?;
                self.pos += 1;
                n
            }
            other => return self.err(format!("expected a function name, found {other:?}")),
        };
        // The parentheses are optional in this form.
        if matches!(self.peek(), Some(Token::LParen)) {
            self.pos += 1;
            if matches!(self.peek(), Some(Token::RParen)) {
                self.pos += 1;
            }
        }
        self.skip_newlines();
        let body = self.parse_command()?;
        Ok(Command::Function {
            name,
            body: Box::new(body),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(src: &str) -> List {
        parse_str(src).unwrap_or_else(|e| panic!("parse {src:?}: {e}"))
    }

    fn only(src: &str) -> Command {
        let list = p(src);
        assert_eq!(list.items.len(), 1, "{src:?} -> {list:?}");
        let ao = &list.items[0].0;
        assert!(ao.rest.is_empty(), "{src:?}");
        assert_eq!(ao.first.commands.len(), 1, "{src:?}");
        ao.first.commands[0].clone()
    }

    fn argv(c: &Command) -> Vec<String> {
        match c {
            Command::Simple(s) => s
                .words
                .iter()
                .map(|w| w.as_literal().unwrap_or_else(|| format!("{w:?}")))
                .collect(),
            other => panic!("not a simple command: {other:?}"),
        }
    }

    #[test]
    fn parses_a_simple_command_with_arguments() {
        assert_eq!(argv(&only("ls -la /tmp")), ["ls", "-la", "/tmp"]);
    }

    #[test]
    fn assignment_prefixes_are_separated_from_arguments() {
        match only("FOO=1 BAR=2 env") {
            Command::Simple(s) => {
                assert_eq!(s.assignments.len(), 2);
                assert_eq!(s.assignments[0].0, "FOO");
                assert_eq!(argv(&Command::Simple(s.clone())), ["env"]);
            }
            other => panic!("{other:?}"),
        }
        // After the command name an assignment is just an argument.
        match only("env FOO=1") {
            Command::Simple(s) => {
                assert!(s.assignments.is_empty());
                assert_eq!(argv(&Command::Simple(s)), ["env", "FOO=1"]);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_bare_assignment_is_a_command_on_its_own() {
        match only("FOO=bar") {
            Command::Simple(s) => {
                assert_eq!(s.assignments.len(), 1);
                assert!(s.words.is_empty());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn pipelines_keep_their_stages_in_order() {
        let list = p("ls | grep rs | wc -l");
        let pipe = &list.items[0].0.first;
        assert_eq!(pipe.commands.len(), 3);
        assert_eq!(argv(&pipe.commands[0]), ["ls"]);
        assert_eq!(argv(&pipe.commands[2]), ["wc", "-l"]);
        assert!(!pipe.negated);
        assert_eq!(pipe.both_streams, vec![false, false]);
    }

    #[test]
    fn pipe_both_is_recorded_per_stage() {
        let list = p("build |& tee log | grep error");
        let pipe = &list.items[0].0.first;
        assert_eq!(pipe.both_streams, vec![true, false]);
    }

    #[test]
    fn a_negated_pipeline_is_marked() {
        let list = p("! grep -q TODO file");
        assert!(list.items[0].0.first.negated);
        // Double negation cancels, as in bash.
        assert!(!p("! ! true").items[0].0.first.negated);
    }

    #[test]
    fn and_or_is_left_associative() {
        // `a || b && c` is `(a || b) && c`. Reading it the other way silently
        // changes what a build script does.
        let ao = &p("a || b && c").items[0].0;
        assert_eq!(argv(&ao.first.commands[0]), ["a"]);
        assert_eq!(ao.rest.len(), 2);
        assert_eq!(ao.rest[0].0, Operator::Or);
        assert_eq!(ao.rest[1].0, Operator::And);
    }

    #[test]
    fn semicolons_and_newlines_separate_commands_equally() {
        for src in ["a; b; c", "a\nb\nc", "a; b\nc"] {
            let list = p(src);
            assert_eq!(list.items.len(), 3, "{src:?}");
            assert!(list
                .items
                .iter()
                .all(|(_, t)| *t == Terminator::Sequential));
        }
    }

    #[test]
    fn a_trailing_ampersand_marks_a_background_job() {
        let list = p("sleep 10 & echo next");
        assert_eq!(list.items.len(), 2);
        assert_eq!(list.items[0].1, Terminator::Background);
        assert_eq!(list.items[1].1, Terminator::Sequential);
    }

    #[test]
    fn redirections_attach_to_their_command() {
        match only("grep x < in > out 2>&1") {
            Command::Simple(s) => {
                assert_eq!(s.redirects.len(), 3, "{:?}", s.redirects);
                assert_eq!(argv(&Command::Simple(s)), ["grep", "x"]);
            }
            other => panic!("{other:?}"),
        }
        // A redirection may come before the command name.
        match only("> out echo hi") {
            Command::Simple(s) => {
                assert_eq!(s.redirects.len(), 1);
                assert_eq!(argv(&Command::Simple(s)), ["echo", "hi"]);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_subshell_is_distinct_from_a_group() {
        // The difference is real: a `cd` inside `( )` does not escape.
        match only("(cd /tmp && ls)") {
            Command::Subshell { body, .. } => {
                assert_eq!(body.items.len(), 1);
                assert_eq!(body.items[0].0.rest.len(), 1);
            }
            other => panic!("{other:?}"),
        }
        match only("{ cd /tmp; ls; }") {
            Command::Group { body, .. } => assert_eq!(body.items.len(), 2),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn compound_commands_take_trailing_redirections() {
        match only("(echo a; echo b) > out") {
            Command::Subshell { redirects, .. } => assert_eq!(redirects.len(), 1),
            other => panic!("{other:?}"),
        }
        match only("while read l; do echo $l; done < in") {
            Command::While { redirects, .. } => assert_eq!(redirects.len(), 1),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn if_then_elif_else_fi() {
        match only("if test -f a; then echo one; elif test -f b; then echo two; else echo three; fi")
        {
            Command::If {
                branches,
                otherwise,
                ..
            } => {
                assert_eq!(branches.len(), 2, "if plus elif");
                assert!(otherwise.is_some());
                assert_eq!(argv(&branches[0].1.items[0].0.first.commands[0]), ["echo", "one"]);
                assert_eq!(
                    argv(&otherwise.unwrap().items[0].0.first.commands[0]),
                    ["echo", "three"]
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_if_without_else_has_none() {
        match only("if true; then echo y; fi") {
            Command::If { branches, otherwise, .. } => {
                assert_eq!(branches.len(), 1);
                assert!(otherwise.is_none());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn while_and_until_differ_only_by_a_flag() {
        match only("while true; do echo x; done") {
            Command::While { until, .. } => assert!(!until),
            other => panic!("{other:?}"),
        }
        match only("until false; do echo x; done") {
            Command::While { until, .. } => assert!(until),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn for_loops_with_and_without_a_word_list() {
        match only("for f in a b c; do echo $f; done") {
            Command::For { var, items, body, .. } => {
                assert_eq!(var, "f");
                assert_eq!(items.unwrap().len(), 3);
                assert_eq!(body.items.len(), 1);
            }
            other => panic!("{other:?}"),
        }
        // No `in` means the positional parameters.
        match only("for f; do echo $f; done") {
            Command::For { items, .. } => assert!(items.is_none()),
            other => panic!("{other:?}"),
        }
        // An empty list is not the same as no list.
        match only("for f in; do echo $f; done") {
            Command::For { items, .. } => assert_eq!(items.unwrap().len(), 0),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn case_with_alternatives_and_a_default() {
        match only("case $x in a|b) echo ab;; *.rs) echo rust;; *) echo other;; esac") {
            Command::Case { arms, .. } => {
                assert_eq!(arms.len(), 3);
                assert_eq!(arms[0].patterns.len(), 2, "a|b");
                assert_eq!(
                    arms[1].patterns[0].as_literal().as_deref(),
                    Some("*.rs")
                );
                assert_eq!(arms[2].patterns[0].as_literal().as_deref(), Some("*"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_last_case_arm_may_omit_its_double_semicolon() {
        // POSIX allows dropping the final `;;`, but a separator is still
        // needed: without one, `esac` is an argument to the previous command.
        // Verified against bash and zsh — both reject the separator-less form,
        // so matching them matters more than being lenient.
        match only("case $x in a) echo a;; b) echo b; esac") {
            Command::Case { arms, .. } => assert_eq!(arms.len(), 2),
            other => panic!("{other:?}"),
        }
        match only("case $x in a) echo a;; b) echo b\nesac") {
            Command::Case { arms, .. } => assert_eq!(arms.len(), 2),
            other => panic!("{other:?}"),
        }
        assert!(
            parse_str("case $x in x) echo hi esac").is_err(),
            "bash and zsh both reject this"
        );
    }

    #[test]
    fn a_leading_paren_on_a_case_pattern_is_allowed() {
        match only("case $x in (a) echo a;; esac") {
            Command::Case { arms, .. } => assert_eq!(arms.len(), 1),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn functions_in_both_spellings() {
        match only("greet() { echo hi; }") {
            Command::Function { name, body } => {
                assert_eq!(name, "greet");
                assert!(matches!(*body, Command::Group { .. }));
            }
            other => panic!("{other:?}"),
        }
        match only("function greet { echo hi; }") {
            Command::Function { name, .. } => assert_eq!(name, "greet"),
            other => panic!("{other:?}"),
        }
        match only("function greet() { echo hi; }") {
            Command::Function { name, .. } => assert_eq!(name, "greet"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn reserved_words_are_only_reserved_in_command_position() {
        // `echo if` has to print `if`.
        assert_eq!(argv(&only("echo if then fi done")), ["echo", "if", "then", "fi", "done"]);
        assert_eq!(argv(&only("echo in")), ["echo", "in"]);
        // And a file named `case` is addressable.
        assert_eq!(argv(&only("cat case")), ["cat", "case"]);
        // `echo done` is the case that caught this: a reserved word after a
        // command name is an argument, and a body's terminator is recognised
        // by the list parser before a command starts, not by bailing out of
        // one half-way through.
        assert_eq!(argv(&only("echo done")), ["echo", "done"]);
    }

    #[test]
    fn newlines_inside_constructs_are_insignificant() {
        let src = "if true\nthen\n  echo a\n  echo b\nfi";
        match only(src) {
            Command::If { branches, .. } => assert_eq!(branches[0].1.items.len(), 2),
            other => panic!("{other:?}"),
        }
        // A newline after `&&` continues the chain.
        let ao = &p("a &&\n  b").items[0].0;
        assert_eq!(ao.rest.len(), 1);
    }

    #[test]
    fn nested_constructs_parse() {
        let src = "for f in *.rs; do if grep -q TODO $f; then echo $f; fi; done";
        match only(src) {
            Command::For { body, .. } => {
                assert_eq!(body.items.len(), 1);
                assert!(matches!(
                    body.items[0].0.first.commands[0],
                    Command::If { .. }
                ));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_pipeline_may_contain_compound_commands() {
        let list = p("(echo a; echo b) | sort | head -1");
        let pipe = &list.items[0].0.first;
        assert_eq!(pipe.commands.len(), 3);
        assert!(matches!(pipe.commands[0], Command::Subshell { .. }));
    }

    #[test]
    fn unbalanced_constructs_are_reported_rather_than_guessed() {
        for bad in [
            "if true; then echo x",
            "while true; do echo x",
            "for f in a; do echo $f",
            "case $x in a) echo a;;",
            "(echo a",
            "{ echo a;",
            "if; then echo x; fi",
            "for; do echo x; done",
            "| grep x",
            "echo a &&",
        ] {
            assert!(parse_str(bad).is_err(), "{bad:?} should not parse");
        }
    }

    #[test]
    fn an_empty_input_is_an_empty_list() {
        assert!(p("").is_empty());
        assert!(p("\n\n").is_empty());
        assert!(p("# just a comment").is_empty());
        assert!(p("   ;  ").is_empty());
    }

    #[test]
    fn a_realistic_script_parses_end_to_end() {
        let src = r#"
#!/bin/sh
set -e
BUILD_DIR=target/release

if [ ! -d "$BUILD_DIR" ]; then
    mkdir -p "$BUILD_DIR"
fi

for crate in core cli ui; do
    echo "building $crate"
    cargo build -p "$crate" --release 2>&1 | tee "$BUILD_DIR/$crate.log" || {
        echo "failed: $crate" >&2
        exit 1
    }
done

case "$(uname -s)" in
    Darwin) strip -x "$BUILD_DIR"/* ;;
    Linux)  strip --strip-all "$BUILD_DIR"/* ;;
    *)      echo "unknown platform, not stripping" ;;
esac

echo done
"#;
        let list = p(src);
        // set, BUILD_DIR=, if, for, case, echo
        assert_eq!(list.items.len(), 6, "{:#?}", list.items.len());
        assert!(matches!(
            list.items[2].0.first.commands[0],
            Command::If { .. }
        ));
        assert!(matches!(
            list.items[3].0.first.commands[0],
            Command::For { .. }
        ));
        assert!(matches!(
            list.items[4].0.first.commands[0],
            Command::Case { .. }
        ));
    }
}

