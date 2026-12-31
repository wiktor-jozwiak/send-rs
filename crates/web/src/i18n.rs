use super::*;
use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use unic_langid::LanguageIdentifier;
thread_local! {
    static BUNDLES:RefCell<Vec<FluentBundle<FluentResource>>>=const{RefCell::new(Vec::new())};
}
pub async fn init(locale: &str) -> Result<()> {
    let mut loaded = Vec::new();
    for lang in [locale, locale.split('-').next().unwrap(), "en-US"] {
        let Ok(id) = lang.parse::<LanguageIdentifier>() else {
            continue;
        };
        if !loaded.is_empty() && lang != "en-US" {
            continue;
        }
        let Ok(res) = get(&format!("/locales/{lang}/send.ftl")).await else {
            continue;
        };
        let source = res.text().await.map_err(err)?;
        let resource = FluentResource::try_new(source).unwrap_or_else(|(partial, _)| partial);
        let mut bundle = FluentBundle::new(vec![id]);
        bundle.set_use_isolating(false);
        let _ = bundle.add_resource(resource);
        if loaded.is_empty() {
            LOCALE.set(lang.into());
            let root = doc().document_element().unwrap();
            root.set_attribute("lang", lang)?;
            if matches!(lang.split('-').next(), Some("ar" | "he" | "fa" | "ur")) {
                root.set_attribute("dir", "rtl")?
            }
        }
        loaded.push(bundle);
        if lang == "en-US" {
            break;
        }
    }
    BUNDLES.set(loaded);
    Ok(())
}
fn message(key: &str, args: Option<&FluentArgs>) -> Option<String> {
    BUNDLES.with_borrow(|list| {
        list.iter().find_map(|bundle| {
            let pattern = bundle.get_message(key)?.value()?;
            let mut errors = Vec::new();
            let value = bundle.format_pattern(pattern, args, &mut errors);
            errors.is_empty().then(|| value.into_owned())
        })
    })
}
pub fn tr(key: &str, fallback: &str) -> String {
    message(key, None).unwrap_or_else(|| fallback.into())
}
pub fn count(key: &str, field: &str, num: u64) -> String {
    let mut args = FluentArgs::new();
    args.set(field, num as f64);
    message(key, Some(&args)).unwrap_or_else(|| num.to_string())
}
pub fn format(key: &str, values: &[(&str, &str)]) -> String {
    let mut args = FluentArgs::new();
    for (k, v) in values {
        args.set(*k, *v)
    }
    message(key, Some(&args))
        .unwrap_or_else(|| values.iter().map(|(_, v)| *v).collect::<Vec<_>>().join(" "))
}
pub fn duration(n: u64) -> String {
    for (seconds, key) in [
        (86400, "timespanDays"),
        (3600, "timespanHours"),
        (60, "timespanMinutes"),
    ] {
        if n.is_multiple_of(seconds) {
            return count(key, "num", n / seconds);
        }
    }
    format!("{n} s")
}
pub fn left(ms: u64) -> String {
    let m = ms / 60000;
    let key = if m >= 1440 {
        "expiresDaysHoursMinutes"
    } else if m >= 60 {
        "expiresHoursMinutes"
    } else {
        "expiresMinutes"
    };
    let minutes = if m == 0 {
        "< 1".into()
    } else {
        (m % 60).to_string()
    };
    format(
        key,
        &[
            ("days", &(m / 1440).to_string()),
            ("hours", &(m / 60 % 24).to_string()),
            ("minutes", &minutes),
        ],
    )
}
pub fn expiry(n: u64, ms: u64) -> String {
    format(
        "archiveExpiryInfo",
        &[
            ("downloadCount", &count("downloadCount", "num", n)),
            ("timespan", &left(ms)),
        ],
    )
}
