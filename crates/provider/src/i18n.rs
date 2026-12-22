//! Strings the Depot writes itself (public profile pages, the Discord bot,
//! settings, tests and diagnostics), through Fluent, in English and French.

use std::sync::LazyLock;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

const ENGLISH: &str = include_str!("../locales/en.ftl");
const FRENCH: &str = include_str!("../locales/fr.ftl");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    Fr,
}

impl Locale {
    /// The first of English or French in an `Accept-Language` header, else English.
    pub fn from_accept_language(header: Option<&str>) -> Self {
        let Some(header) = header else {
            return Self::En;
        };
        for part in header.split(',') {
            let tag = part.split(';').next().unwrap_or_default().trim();
            let primary = tag.split('-').next().unwrap_or_default();
            if primary.eq_ignore_ascii_case("fr") {
                return Self::Fr;
            }
            if primary.eq_ignore_ascii_case("en") {
                return Self::En;
            }
        }
        Self::En
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
        }
    }
}

/// An argument: text, or a number Fluent picks a plural form for.
pub enum Argument<'a> {
    Text(&'a str),
    Number(i64),
}

/// The message for `id`, falling back to English, then to the id.
pub fn translate(locale: Locale, id: &str, arguments: &[(&str, Argument<'_>)]) -> String {
    lookup(locale, id, arguments)
        .or_else(|| lookup(Locale::En, id, arguments))
        .unwrap_or_else(|| id.to_owned())
}

pub fn has_message(id: &str) -> bool {
    bundle(Locale::En).has_message(id)
}

type Bundle = FluentBundle<FluentResource>;

/// Read once: the settings page asks for hundreds of messages at a time.
fn bundle(locale: Locale) -> &'static Bundle {
    static ENGLISH_BUNDLE: LazyLock<Bundle> = LazyLock::new(|| load(ENGLISH, "en"));
    static FRENCH_BUNDLE: LazyLock<Bundle> = LazyLock::new(|| load(FRENCH, "fr"));
    match locale {
        Locale::En => &ENGLISH_BUNDLE,
        Locale::Fr => &FRENCH_BUNDLE,
    }
}

/// A mistake in a shipped file costs that message only, never the page.
fn load(source: &str, tag: &str) -> Bundle {
    let language: LanguageIdentifier = tag.parse().unwrap_or_default();
    let mut bundle = FluentBundle::new_concurrent(vec![language]);
    bundle.set_use_isolating(false);
    let resource = FluentResource::try_new(source.to_owned()).unwrap_or_else(|(resource, _)| {
        tracing::error!(tag, "a language file has mistakes");
        resource
    });
    if bundle.add_resource(resource).is_err() {
        tracing::error!(tag, "a language file has the same message twice");
    }
    bundle
}

fn lookup(locale: Locale, id: &str, arguments: &[(&str, Argument<'_>)]) -> Option<String> {
    let bundle = bundle(locale);
    let pattern = bundle.get_message(id)?.value()?;
    let mut fluent_arguments = FluentArgs::new();
    for (name, value) in arguments {
        let value = match value {
            Argument::Text(text) => FluentValue::from(*text),
            Argument::Number(number) => FluentValue::from(*number),
        };
        fluent_arguments.set(*name, value);
    }
    let mut errors = Vec::new();
    Some(
        bundle
            .format_pattern(pattern, Some(&fluent_arguments), &mut errors)
            .into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_french_from_the_header() {
        assert_eq!(
            Locale::from_accept_language(Some("fr-FR,fr;q=0.9,en;q=0.8")),
            Locale::Fr
        );
        assert_eq!(
            Locale::from_accept_language(Some("de-DE,en;q=0.5")),
            Locale::En
        );
        assert_eq!(Locale::from_accept_language(None), Locale::En);
    }

    #[test]
    fn plurals_follow_the_number() {
        let one = translate(
            Locale::En,
            "public-games-beaten",
            &[("count", Argument::Number(1))],
        );
        let many = translate(
            Locale::Fr,
            "public-games-beaten",
            &[("count", Argument::Number(3))],
        );
        assert_eq!(one, "1 game beaten");
        assert_eq!(many, "3 jeux terminés");
    }

    #[test]
    fn every_english_message_exists_in_french() {
        let ids = |source: &str| -> Vec<String> {
            source
                .lines()
                .filter_map(|line| line.split_once(" = ").map(|(id, _)| id.trim().to_owned()))
                .filter(|id| !id.starts_with(['[', '*']))
                .collect()
        };
        assert_eq!(ids(ENGLISH), ids(FRENCH));
    }

    #[test]
    fn the_language_files_have_no_mistakes() {
        for source in [ENGLISH, FRENCH] {
            let resource = FluentResource::try_new(source.to_owned())
                .map_err(|(_, errors)| errors)
                .unwrap();
            let mut bundle = FluentBundle::new_concurrent(Vec::new());
            bundle.add_resource(resource).unwrap();
            assert!(!source.contains(['\u{2013}', '\u{2014}']), "no dashes");
        }
    }
}
