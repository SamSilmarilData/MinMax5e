//! Splitting a Bash command line into simple commands and the operators between them.
//!
//! Enough of the shell for the merge guard to find `gh pr merge` and what runs it:
//! single and double quotes, backslash escapes, line continuations, `#` comments, and the
//! operators `&&`, `||`, `;`, `|`, `&` and newline. The `&` of an unquoted redirection
//! (`2>&1`, `>&2`, `<&0`, `&>f`) stays in its word; glued to the word before it (`a&>f`),
//! it stays in that word too. A newline straight after an operator
//! continues the line, as in Bash. A here-document (`<<WORD`, `<<'WORD'`, `<<"WORD"`,
//! `<<-WORD`) is read as Bash reads it: its opener stays word text, and its body, the
//! lines after the opener's line up to the one holding only the delimiter (leading tabs
//! stripped for `<<-`), is skipped as no commands; an unclosed body runs to the end. A
//! here-string (`<<<`) is an ordinary word. Anything else, including `$(…)`, backticks,
//! `( … )` and `bash -c`, is left as word text, so a command inside it is not seen.

use std::iter::Peekable;
use std::str::Chars;

/// An operator that separates two simple commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    And,
    Or,
    Semicolon,
    Newline,
    Pipe,
    Background,
}

impl Op {
    /// How a denial names the operator.
    pub fn describe(self) -> &'static str {
        match self {
            Op::And => "`&&`",
            Op::Or => "`||`",
            Op::Semicolon => "`;`",
            Op::Newline => "a newline",
            Op::Pipe => "`|`",
            Op::Background => "`&`",
        }
    }
}

/// One simple command: its words, unquoted, and the operator that joins it to the
/// command before it (`None` for the first).
#[derive(Debug, PartialEq, Eq)]
pub struct Simple {
    pub after: Option<Op>,
    pub words: Vec<String>,
}

impl Simple {
    /// The words after any leading `NAME=value` assignments.
    pub fn command(&self) -> &[String] {
        let start = self
            .words
            .iter()
            .position(|word| !is_assignment(word))
            .unwrap_or(self.words.len());
        &self.words[start..]
    }
}

/// Whether `word` is a `NAME=value` assignment.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// The simple commands of `line`, in order. Empty commands are dropped; the operator kept
/// for a command is the first one after the command before it.
pub fn split(line: &str) -> Vec<Simple> {
    let mut lexer = Lexer::default();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => lexer.end_word(),
            '\\' => match chars.next() {
                Some('\n') | None => {}
                Some(escaped) => lexer.push(escaped),
            },
            '\'' => {
                lexer.quoted();
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    lexer.push(c);
                }
            }
            '"' => double_quoted(&mut chars, &mut lexer),
            '#' if lexer.at_word_start() => {
                while chars.peek().is_some_and(|&c| c != '\n') {
                    chars.next();
                }
            }
            '<' if chars.peek() == Some(&'<') => {
                chars.next();
                lexer.push_str("<<");
                if chars.peek() == Some(&'<') {
                    // A here-string (`<<<`) is an ordinary word.
                    chars.next();
                    lexer.push('<');
                } else {
                    here_document_opener(&mut chars, &mut lexer);
                }
            }
            // A redirection's `&` (`2>&1`, `>&2`, `&>f`) is part of its word, not an
            // operator.
            '>' | '<' => {
                lexer.push(c);
                if chars.peek() == Some(&'&') {
                    chars.next();
                    lexer.push('&');
                }
            }
            '&' if chars.peek() == Some(&'>') => lexer.push('&'),
            '&' if chars.peek() == Some(&'&') => {
                chars.next();
                lexer.op(Op::And);
            }
            '|' if chars.peek() == Some(&'|') => {
                chars.next();
                lexer.op(Op::Or);
            }
            '&' => lexer.op(Op::Background),
            '|' => lexer.op(Op::Pipe),
            ';' => lexer.op(Op::Semicolon),
            '\n' => {
                lexer.op(Op::Newline);
                for body in std::mem::take(&mut lexer.here_documents) {
                    skip_here_document(&mut chars, &body);
                }
            }
            _ => lexer.push(c),
        }
    }
    lexer.finish()
}

/// A here-document whose body starts at the next newline.
struct HereDocument {
    delimiter: String,
    /// `<<-`: leading tabs are stripped from each body line, so from the delimiter's too.
    strip_tabs: bool,
}

/// The rest of a here-document's opener, after its `<<`: an optional `-`, blanks, then the
/// delimiter word, whose quotes are removed. The opener stays word text; the body is queued
/// for the next newline.
fn here_document_opener(chars: &mut Peekable<Chars<'_>>, lexer: &mut Lexer) {
    let strip_tabs = chars.next_if_eq(&'-').is_some();
    if strip_tabs {
        lexer.push('-');
    }
    while chars.next_if(|&c| c == ' ' || c == '\t').is_some() {}
    let mut delimiter = String::new();
    while let Some(&c) = chars.peek() {
        match c {
            ' ' | '\t' | '\n' | ';' | '&' | '|' | '<' | '>' | '(' | ')' => break,
            '\'' | '"' => {
                chars.next();
                for inner in chars.by_ref() {
                    if inner == c {
                        break;
                    }
                    delimiter.push(inner);
                }
            }
            '\\' => {
                chars.next();
                delimiter.extend(chars.next());
            }
            _ => {
                chars.next();
                delimiter.push(c);
            }
        }
    }
    lexer.push_str(&delimiter);
    lexer.here_documents.push(HereDocument {
        delimiter,
        strip_tabs,
    });
}

/// Skips `body`'s lines up to and including the one holding only its delimiter, or to the
/// end of `chars` when no line closes it.
fn skip_here_document(chars: &mut Peekable<Chars<'_>>, body: &HereDocument) {
    while chars.peek().is_some() {
        let line: String = chars.by_ref().take_while(|&c| c != '\n').collect();
        let line = if body.strip_tabs {
            line.trim_start_matches('\t')
        } else {
            &line
        };
        if line == body.delimiter {
            return;
        }
    }
}

/// The rest of a double-quoted string, after its opening quote: a backslash escapes only
/// `"`, `\`, `$`, `` ` `` and a newline, as in Bash.
fn double_quoted(chars: &mut Peekable<Chars<'_>>, lexer: &mut Lexer) {
    lexer.quoted();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.peek() {
                Some(&next @ ('"' | '\\' | '$' | '`')) => {
                    chars.next();
                    lexer.push(next);
                }
                Some('\n') => {
                    chars.next();
                }
                _ => lexer.push('\\'),
            },
            _ => lexer.push(c),
        }
    }
}

#[derive(Default)]
struct Lexer {
    done: Vec<Simple>,
    words: Vec<String>,
    word: Option<String>,
    /// The first operator since the last non-empty command.
    pending: Option<Op>,
    /// Here-documents opened on the current line, in order; their bodies follow its newline.
    here_documents: Vec<HereDocument>,
}

impl Lexer {
    fn push(&mut self, c: char) {
        self.word.get_or_insert_with(String::new).push(c);
    }

    fn push_str(&mut self, s: &str) {
        self.word.get_or_insert_with(String::new).push_str(s);
    }

    /// A quote starts a word even when it is empty (`''`).
    fn quoted(&mut self) {
        self.word.get_or_insert_with(String::new);
    }

    fn at_word_start(&self) -> bool {
        self.word.is_none()
    }

    fn end_word(&mut self) {
        if let Some(word) = self.word.take() {
            self.words.push(word);
        }
    }

    fn op(&mut self, op: Op) {
        self.end_word();
        if self.words.is_empty() {
            // A newline after an operator continues the line; a blank line is nothing.
            if op != Op::Newline {
                self.pending.get_or_insert(op);
            }
            return;
        }
        self.end_command();
        self.pending = Some(op);
    }

    fn end_command(&mut self) {
        let words = std::mem::take(&mut self.words);
        let after = if self.done.is_empty() {
            None
        } else {
            self.pending
        };
        self.done.push(Simple { after, words });
    }

    fn finish(mut self) -> Vec<Simple> {
        self.end_word();
        if !self.words.is_empty() {
            self.end_command();
        }
        self.done
    }
}

#[cfg(test)]
mod tests {
    use super::{Op, split};

    fn shape(line: &str) -> Vec<(Option<Op>, Vec<String>)> {
        split(line)
            .into_iter()
            .map(|s| (s.after, s.words))
            .collect()
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|w| (*w).to_owned()).collect()
    }

    #[test]
    fn quotes_and_escapes_stay_inside_their_word() {
        assert_eq!(
            shape(r#"git commit -m "a; b \"c\"" 'd && e' f\;g"#),
            [(
                None,
                words(&["git", "commit", "-m", r#"a; b "c""#, "d && e", "f;g"])
            )]
        );
    }

    #[test]
    fn a_redirection_with_an_ampersand_stays_one_word() {
        assert_eq!(
            shape("a > f 2>&1 && b &> f && c >&2 &>>f <&0"),
            [
                (None, words(&["a", ">", "f", "2>&1"])),
                (Some(Op::And), words(&["b", "&>", "f"])),
                (Some(Op::And), words(&["c", ">&2", "&>>f", "<&0"])),
            ]
        );
        // A quoted `>` is no redirection, so the `&` after it still backgrounds.
        assert_eq!(
            shape("a \">\"& b"),
            [
                (None, words(&["a", ">"])),
                (Some(Op::Background), words(&["b"]))
            ]
        );
    }

    #[test]
    fn operators_split_and_are_kept() {
        assert_eq!(
            shape("a && b || c; d | e & f\ng"),
            [
                (None, words(&["a"])),
                (Some(Op::And), words(&["b"])),
                (Some(Op::Or), words(&["c"])),
                (Some(Op::Semicolon), words(&["d"])),
                (Some(Op::Pipe), words(&["e"])),
                (Some(Op::Background), words(&["f"])),
                (Some(Op::Newline), words(&["g"])),
            ]
        );
    }

    #[test]
    fn a_newline_after_an_operator_or_a_backslash_continues_the_line() {
        assert_eq!(
            shape("a &&\n  b \\\n  --flag\n\n# note\nc"),
            [
                (None, words(&["a"])),
                (Some(Op::And), words(&["b", "--flag"])),
                (Some(Op::Newline), words(&["c"])),
            ]
        );
    }

    #[test]
    fn leading_separators_do_not_chain_the_first_command() {
        assert_eq!(shape("\n\na"), [(None, words(&["a"]))]);
    }

    #[test]
    fn a_semicolon_then_a_newline_keeps_the_semicolon() {
        assert_eq!(
            shape("a;\nb"),
            [(None, words(&["a"])), (Some(Op::Semicolon), words(&["b"]))]
        );
    }

    #[test]
    fn a_here_document_body_is_no_commands() {
        assert_eq!(
            shape("gh pr create --body-file - <<'EOF'\na && gh pr merge 1\nb; c\nEOF\nd"),
            [
                (
                    None,
                    words(&["gh", "pr", "create", "--body-file", "-", "<<EOF"])
                ),
                (Some(Op::Newline), words(&["d"])),
            ]
        );
    }

    #[test]
    fn each_opener_form_reads_its_delimiter() {
        for (opener, close) in [
            ("<<EOF", "EOF"),
            ("<< \"EOF\"", "EOF"),
            ("<<E\\OF", "EOF"),
            ("<<-EOF", "\t\tEOF"),
        ] {
            let line = format!("cat {opener}\na | b\n  EOF\n{close}\nd");
            let commands = shape(&line);
            assert_eq!(commands.len(), 2, "{line:?}: {commands:?}");
            assert_eq!(commands[1], (Some(Op::Newline), words(&["d"])), "{line:?}");
        }
    }

    #[test]
    fn two_here_documents_on_one_line_are_read_in_turn() {
        assert_eq!(
            shape("diff <<A <<-B && e\na\nA\nb\n\tB\nc"),
            [
                (None, words(&["diff", "<<A", "<<-B"])),
                (Some(Op::And), words(&["e"])),
                (Some(Op::Newline), words(&["c"])),
            ]
        );
    }

    #[test]
    fn an_unclosed_here_document_runs_to_the_end() {
        assert_eq!(
            shape("cat <<EOF\na; gh pr merge 1\nEOF \nb"),
            [(None, words(&["cat", "<<EOF"]))]
        );
    }

    #[test]
    fn a_here_string_is_an_ordinary_word() {
        assert_eq!(
            shape("cat <<< 'a'\nb"),
            [
                (None, words(&["cat", "<<<", "a"])),
                (Some(Op::Newline), words(&["b"])),
            ]
        );
    }

    #[test]
    fn assignments_are_not_the_command() {
        let simple = split("GH_PROMPT_DISABLED=1 gh pr merge 1").remove(0);
        assert_eq!(simple.command(), words(&["gh", "pr", "merge", "1"]));
    }
}
