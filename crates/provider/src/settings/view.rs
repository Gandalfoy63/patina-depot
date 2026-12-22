//! What the admin page gets: every setting with its texts, and problems in
//! words. A secret's value never enters here.

use patina_core::depot_settings::{
    LayoutField, SettingField, SettingKind, SettingProblem, SettingProblemReason, SettingService,
    SettingServiceInfo, SettingSource, SettingsView,
};

use super::catalogue::{self, CATALOGUE, Definition, LAYOUT};
use super::store::Loaded;
use super::vault::KEY_FILE;
use super::{Environment, Problem, Values, effective, effective_values, merged, present};
use crate::config;
use crate::i18n::{Argument, Locale, has_message, translate};
use crate::redact;
use crate::routes::discord::CALLBACK_PATH;

const SERVICE_STEPS: usize = 3;

pub fn label(definition: &Definition, locale: Locale) -> String {
    translate(locale, &format!("setting-{}", definition.name), &[])
}

/// Blocking: may read the files the environment names.
pub fn view(
    saved: &Loaded,
    environment: &Environment,
    at_start: &Values,
    locale: Locale,
) -> SettingsView {
    let now = effective_values(&saved.values, environment);
    let settings: Vec<SettingField> = CATALOGUE
        .iter()
        .map(|definition| field(definition, saved, environment, &now, at_start, locale))
        .collect();
    SettingsView {
        needs_restart: settings.iter().any(|setting| setting.needs_restart),
        discord_redirect_url: now
            .get(catalogue::PUBLIC_URL)
            .map(|url| format!("{}{CALLBACK_PATH}", url.trim_end_matches('/'))),
        settings,
        layout: layout(environment, locale),
        services: SettingService::ALL
            .into_iter()
            .map(|service| service_info(service, saved, environment, locale))
            .collect(),
    }
}

fn field(
    definition: &'static Definition,
    saved: &Loaded,
    environment: &Environment,
    now: &Values,
    at_start: &Values,
    locale: Locale,
) -> SettingField {
    let name = definition.name;
    let is_set = now.has(name);
    let source = if saved.values.has(name) {
        SettingSource::Settings
    } else if is_set {
        SettingSource::Environment
    } else {
        SettingSource::None
    };
    let value = now
        .get(name)
        .filter(|_| !definition.is_secret())
        .map(|value| shown(definition, value));
    SettingField {
        name: name.to_owned(),
        group: definition.group,
        service: definition.service,
        kind: definition.kind,
        label: label(definition, locale),
        help: translate(locale, &format!("setting-{name}-help"), &[]),
        value,
        is_set,
        source,
        has_environment_value: effective(definition, &|variable: &str| environment(variable))
            .is_some(),
        environment_variable: definition.variable.to_owned(),
        default_value: definition.default_value.map(str::to_owned),
        min: definition.range.map(|(min, _)| min),
        max: definition.range.map(|(_, max)| max),
        needs_restart: now.get(name) != at_start.get(name),
        is_unreadable: saved.unreadable.contains(name),
    }
}

/// The environment writes some values another way than the page.
fn shown(definition: &Definition, value: &str) -> String {
    match definition.kind {
        SettingKind::FolderList => super::join_folders(value),
        SettingKind::Switch => value.to_ascii_lowercase(),
        SettingKind::WebAddress => redact::without_sign_in(value),
        _ => value.to_owned(),
    }
}

fn layout(environment: &Environment, locale: Locale) -> Vec<LayoutField> {
    LAYOUT
        .iter()
        .map(|(name, variable)| {
            let value = present(environment.as_ref(), variable).or_else(|| {
                let is_key = *variable == config::SETTINGS_KEY_FILE;
                let data_dir = present(environment.as_ref(), config::DATA_DIR)?;
                is_key.then(|| {
                    std::path::Path::new(&data_dir)
                        .join(KEY_FILE)
                        .display()
                        .to_string()
                })
            });
            LayoutField {
                name: (*name).to_owned(),
                label: translate(locale, &format!("layout-{name}"), &[]),
                reason: translate(locale, &format!("layout-{name}-reason"), &[]),
                value,
                environment_variable: (*variable).to_owned(),
            }
        })
        .collect()
}

fn service_info(
    service: SettingService,
    saved: &Loaded,
    environment: &Environment,
    locale: Locale,
) -> SettingServiceInfo {
    let id = service.as_str();
    SettingServiceInfo {
        service,
        name: service.display_name().to_owned(),
        purpose: translate(locale, &format!("service-purpose-{id}"), &[]),
        steps: (1..=SERVICE_STEPS)
            .map(|step| translate(locale, &format!("service-step-{id}-{step}"), &[]))
            .collect(),
        url: catalogue::service_url(service).to_owned(),
        is_configured: is_configured(service, &saved.values, environment),
    }
}

pub fn is_configured(service: SettingService, values: &Values, environment: &Environment) -> bool {
    matches!(
        config::read_service(service, merged(values, environment)),
        Ok(Some(_))
    )
}

fn kind_id(kind: SettingKind) -> &'static str {
    match kind {
        SettingKind::Text => "text",
        SettingKind::WebAddress => "web_address",
        SettingKind::IpAddress => "ip_address",
        SettingKind::Folder => "folder",
        SettingKind::FolderList => "folder_list",
        SettingKind::Number => "number",
        SettingKind::Switch => "switch",
        SettingKind::PathMap => "path_map",
        SettingKind::LogLevel => "log_level",
        SettingKind::Secret => "secret",
        SettingKind::SecretList => "secret_list",
    }
}

/// Says what is expected, never what was typed.
pub fn describe(problem: &Problem, locale: Locale) -> SettingProblem {
    let name = problem.definition.name;
    let conflict = format!("setting-problem-conflict-{name}");
    let missing = format!("setting-problem-missing-{name}");
    let type_again = format!("setting-problem-type_again-{name}");
    let own = format!("setting-expected-{name}");
    let id = match (problem.reason, problem.file_variable) {
        (SettingProblemReason::Missing, _) if has_message(&missing) => missing,
        (SettingProblemReason::Missing, _) => "setting-problem-missing".to_owned(),
        (SettingProblemReason::TypeAgain, _) if has_message(&type_again) => type_again,
        (SettingProblemReason::TypeAgain, _) => "setting-problem-type_again".to_owned(),
        (_, Some(_)) => "setting-problem-file".to_owned(),
        (SettingProblemReason::Conflict, None) if has_message(&conflict) => conflict,
        _ if has_message(&own) => own,
        _ => format!("setting-expected-{}", kind_id(problem.definition.kind)),
    };
    let (min, max) = problem.definition.range.unwrap_or_default();
    SettingProblem {
        name: name.to_owned(),
        reason: problem.reason,
        message: translate(
            locale,
            &id,
            &[
                ("min", Argument::Number(i64::from(min))),
                ("max", Argument::Number(i64::from(max))),
                (
                    "variable",
                    Argument::Text(problem.file_variable.unwrap_or_default()),
                ),
            ],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::test_environment;

    #[test]
    fn every_text_exists() {
        let environment = test_environment(&[]);
        for locale in [Locale::En, Locale::Fr] {
            let view = view(&Loaded::default(), &environment, &Values::default(), locale);
            let texts = view
                .settings
                .iter()
                .flat_map(|setting| [&setting.label, &setting.help])
                .chain(
                    view.layout
                        .iter()
                        .flat_map(|field| [&field.label, &field.reason]),
                )
                .chain(
                    view.services
                        .iter()
                        .flat_map(|service| service.steps.iter().chain([&service.purpose])),
                );
            for text in texts {
                // A missing message comes back as its id.
                assert!(text.contains(' ') || !text.contains(['-', '_']), "{text}");
            }
        }
        for definition in &CATALOGUE {
            for reason in [
                SettingProblemReason::Missing,
                SettingProblemReason::Invalid,
                SettingProblemReason::Conflict,
                SettingProblemReason::TypeAgain,
            ] {
                let problem = Problem {
                    definition,
                    reason,
                    file_variable: None,
                };
                let message = describe(&problem, Locale::Fr).message;
                assert!(message.ends_with('.'), "{message}");
            }
        }
    }
}
