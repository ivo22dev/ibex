//! ICU data used by the embedded Intl constructors.
use icu_calendar::week::WeekInformation;
use icu_collator::{
    Collator, CollatorPreferences,
    options::{AlternateHandling, CaseLevel, CollatorOptions, Strength},
    preferences::{CollationCaseFirst, CollationNumericOrdering},
};
use icu_locale::{Locale, LocaleExpander};

pub fn language(tag: &str, transform: &str) -> Result<Locale, String> {
    let mut locale = tag
        .parse::<Locale>()
        .map_err(|_| "Invalid locale".to_owned())?;
    let expander = LocaleExpander::new_extended();
    match transform {
        "maximize" => {
            expander.maximize(&mut locale.id);
        }
        "minimize" => {
            expander.minimize(&mut locale.id);
        }
        _ => {}
    }
    Ok(locale)
}

pub fn week(tag: &str) -> Result<(u8, Vec<u8>), String> {
    let locale = language(tag, "maximize")?;
    let info = WeekInformation::try_new(locale.into()).map_err(|e| e.to_string())?;
    let mut days: Vec<_> = info.weekend().map(|day| day as u8).collect();
    days.sort_unstable();
    Ok((info.first_weekday as u8, days))
}

pub use icu_collator::CollatorBorrowed;
pub fn collator(key: &str) -> Result<CollatorBorrowed<'static>, String> {
    let fields: Vec<_> = key.split('|').collect();
    let [tag, sensitivity, numeric, first, ignore] = fields.as_slice() else {
        return Err("Invalid collator".into());
    };
    let mut prefs = CollatorPreferences::from(language(tag, "")?);
    prefs.numeric_ordering = Some(if *numeric == "true" {
        CollationNumericOrdering::True
    } else {
        CollationNumericOrdering::False
    });
    prefs.case_first = Some(match *first {
        "upper" => CollationCaseFirst::Upper,
        "lower" => CollationCaseFirst::Lower,
        _ => CollationCaseFirst::False,
    });
    let mut opts = CollatorOptions::default();
    opts.strength = Some(match *sensitivity {
        "base" => Strength::Primary,
        "case" => {
            opts.case_level = Some(CaseLevel::On);
            Strength::Primary
        }
        "accent" => Strength::Secondary,
        _ => Strength::Tertiary,
    });
    if *ignore == "true" {
        opts.alternate_handling = Some(AlternateHandling::Shifted)
    }
    Collator::try_new(prefs, opts).map_err(|e| e.to_string())
}
