//! Text the bot sends: escaped so names and titles cannot format, link or
//! mention, and cut to Discord's message limit.

use std::fmt::Write as _;

use crate::i18n::{Argument, Locale, translate};

/// Discord refuses messages longer than this many characters.
const MAX_MESSAGE_CHARACTERS: usize = 2000;
const MINUTES_PER_HOUR: i64 = 60;

/// Escapes Discord markdown in text from people (names, titles, bios).
pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(
            character,
            '\\' | '*'
                | '_'
                | '~'
                | '`'
                | '|'
                | '>'
                | '#'
                | '-'
                | '['
                | ']'
                | '('
                | ')'
                | '<'
                | '@'
                | ':'
        ) {
            escaped.push('\\');
        }
        // A line break in a name or a title would start a new block.
        escaped.push(if character == '\n' { ' ' } else { character });
    }
    escaped
}

/// Cuts a message to Discord's limit on a character boundary.
pub(crate) fn fit(message: String) -> String {
    if message.chars().count() <= MAX_MESSAGE_CHARACTERS {
        return message;
    }
    let mut cut: String = message.chars().take(MAX_MESSAGE_CHARACTERS - 1).collect();
    cut.push('…');
    cut
}

/// "12 h 30 min", "45 min".
pub(crate) fn playtime(locale: Locale, minutes: i64) -> String {
    let hours = minutes / MINUTES_PER_HOUR;
    let rest = minutes % MINUTES_PER_HOUR;
    if hours == 0 {
        return translate(
            locale,
            "bot-minutes",
            &[("minutes", Argument::Number(rest))],
        );
    }
    translate(
        locale,
        "bot-hours",
        &[
            ("hours", Argument::Number(hours)),
            ("minutes", Argument::Number(rest)),
        ],
    )
}

/// Lines under a heading, numbered.
pub(crate) fn ranked(heading: &str, lines: &[String]) -> String {
    let mut text = format!("**{heading}**");
    for (position, line) in lines.iter().enumerate() {
        let _ = write!(text, "\n{}. {line}", position + 1);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_format_or_mention() {
        assert_eq!(escape("**Sam** @everyone"), "\\*\\*Sam\\*\\* \\@everyone");
        assert_eq!(escape("[link](https://x)"), "\\[link\\]\\(https\\://x\\)");
        assert_eq!(escape("a\nb"), "a b");
    }

    #[test]
    fn long_messages_are_cut() {
        let message = fit("a".repeat(3000));
        assert_eq!(message.chars().count(), MAX_MESSAGE_CHARACTERS);
        assert_eq!(fit("short".to_owned()), "short");
    }

    #[test]
    fn playtime_reads_in_hours_and_minutes() {
        assert_eq!(playtime(Locale::En, 45), "45 min");
        assert_eq!(playtime(Locale::En, 150), "2 h 30 min");
    }
}
