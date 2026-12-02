//! Splits a command line into arguments. A double-quoted argument may contain spaces.

use crate::Result;

/// One argument and whether it was written in quotes (`write` requires a quoted string).
#[derive(Debug, PartialEq)]
pub struct Token {
    pub text: String,
    pub quoted: bool,
}

/// Splits on whitespace. Text between quotes is kept exactly, spaces included. Straight
/// quotes and the curly quotes used in the assignment handout are both accepted.
pub fn tokenize(line: &str) -> Result<Vec<Token>> {
    let mut chars = line.trim().chars().peekable();
    let mut tokens = Vec::new();
    while let Some(&first) = chars.peek() {
        if first.is_whitespace() {
            chars.next();
            continue;
        }
        let quoted = first == '"' || first == '\u{201c}';
        let mut text = String::new();
        if quoted {
            chars.next();
            let closing = if first == '"' { '"' } else { '\u{201d}' };
            let mut closed = false;
            for character in chars.by_ref() {
                if character == closing {
                    closed = true;
                    break;
                }
                text.push(character);
            }
            if !closed {
                return Err("Missing closing quotation mark".into());
            }
            if chars.peek().map_or(false, |c| !c.is_whitespace()) {
                return Err("Expected whitespace after the quoted string".into());
            }
        } else {
            while let Some(&character) = chars.peek() {
                if character.is_whitespace() {
                    break;
                }
                if character == '"' || character == '\u{201c}' || character == '\u{201d}' {
                    return Err("A quotation mark must start a separate argument".into());
                }
                text.push(character);
                chars.next();
            }
        }
        tokens.push(Token { text, quoted });
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_keep_spaces_empty_values_and_backslashes() {
        let tokens = tokenize("write FILE \"  a\\b  \"").unwrap();
        assert_eq!(tokens[2].text, "  a\\b  ");
        assert!(tokens[2].quoted);
        assert_eq!(tokenize("write FILE \"\"").unwrap()[2].text, "");
        assert_eq!(
            tokenize("write FILE \u{201c}hello\u{201d}").unwrap()[2].text,
            "hello"
        );
    }

    #[test]
    fn rejects_unclosed_and_joined_quotes() {
        assert!(tokenize("write FILE \"abc").is_err());
        assert!(tokenize("write FILE \"abc\"x").is_err());
        assert!(tokenize("write FILE a\"b\"").is_err());
        assert!(tokenize("  \t ").unwrap().is_empty());
    }
}
