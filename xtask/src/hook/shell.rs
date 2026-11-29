//! Splitting a Bash command line into simple commands and the operators between them.
//!
//! Enough of the shell for the merge guard to find `gh pr merge` and what runs it:
//! single and double quotes, backslash escapes, line continuations, `#` comments, and the
//! operators `&&`, `||`, `;`, `|`, `&` and newline. The `&` of an unquoted redirection
//! (`2>&1`, `>&2`, `<&0`, `&>f`) stays in its word; glued to the word before it (`a&>f`),
//! it stays in that word too. A newline straight after an operator
//! continues the line, as in Bash. Anything else, including `$(…)`, backticks, `( … )`,
//! here-documents and `bash -c`, is left as word text, so a command inside it is not seen.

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
            '\n' => lexer.op(Op::Newline),
            _ => lexer.push(c),
        }
    }
    lexer.finish()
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
}

impl Lexer {
    fn push(&mut self, c: char) {
        self.word.get_or_insert_with(String::new).push(c);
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
    fn assignments_are_not_the_command() {
        let simple = split("GH_PROMPT_DISABLED=1 gh pr merge 1").remove(0);
        assert_eq!(simple.command(), words(&["gh", "pr", "merge", "1"]));
    }
}
