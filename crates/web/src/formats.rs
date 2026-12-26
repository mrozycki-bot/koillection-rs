//! Dates, prices and countries in the language, timezone and date format of the signed-in user.
//! The browser knows the currencies, countries and timezones (`Intl`). Its functions throw an error
//! for values that they do not know, so all calls here catch it and the stored text is shown.

use std::cmp::Ordering;

use js_sys::wasm_bindgen::{JsCast, JsValue};
use js_sys::{Array, Date, Function, Object, Reflect};
use koillection_shared::{UserSummary, DEFAULT_DATE_FORMAT};
use yew::prelude::*;

use crate::auth::AuthContext;
use crate::i18n::{count_text, Counted};
use crate::logic::countries::{country_codes, flag};
use crate::logic::format::{format_day, is_midnight, price_decimals};

const DEFAULT_LOCALE: &str = "en";
const DEFAULT_TIMEZONE: &str = "UTC";

#[derive(Debug, Clone, PartialEq)]
pub struct Formats {
    locale: String,
    timezone: String,
    date_format: String,
}

/// The formats of the signed-in user. Visitors without an account get the defaults of Legacy PHP.
#[hook]
pub fn use_formats() -> Formats {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    Formats::new(auth.user.as_ref())
}

impl Formats {
    fn new(user: Option<&UserSummary>) -> Self {
        let or_default = |value: Option<&String>, default: &str| {
            value.map_or(default, |value| value.trim()).to_string()
        };
        Self {
            // Legacy PHP writes `pt_BR`
            locale: or_default(user.map(|u| &u.locale), DEFAULT_LOCALE).replace('_', "-"),
            timezone: or_default(user.map(|u| &u.timezone), DEFAULT_TIMEZONE),
            date_format: or_default(user.map(|u| &u.date_format), DEFAULT_DATE_FORMAT),
        }
    }

    /// A date that was entered as a day, also if it is stored with a time. It is the same day in
    /// every timezone.
    pub fn day(&self, value: &str) -> String {
        format_day(value, &self.date_format).unwrap_or_else(|| value.to_string())
    }

    /// The day of a timestamp in the user's timezone.
    pub fn timestamp_day(&self, value: &str) -> String {
        match self.local_time(value) {
            Some((day, _)) => self.day(&day),
            None => value.to_string(),
        }
    }

    /// A timestamp with its time in the user's timezone.
    pub fn timestamp(&self, value: &str) -> String {
        match self.local_time(value) {
            Some((day, time)) => format!("{} {time}", self.day(&day)),
            None => value.to_string(),
        }
    }

    /// The day of a timestamp as `YYYY-MM-DD` and its time as `HH:MM`, in the user's timezone.
    pub fn day_and_time(&self, value: &str) -> Option<(String, String)> {
        let (day, mut time) = self.local_time(value)?;
        time.truncate("HH:MM".len());
        Some((day, time))
    }

    /// The day of a value that is either a timestamp or, at midnight, a day that was entered.
    pub fn day_or_timestamp(&self, value: &str) -> String {
        if is_midnight(value) {
            self.day(value)
        } else {
            self.timestamp_day(value)
        }
    }

    /// Today in the user's timezone as `YYYY-MM-DD`, the value of a date input.
    pub fn today(&self) -> String {
        self.day_of(Date::new_0())
    }

    pub fn yesterday(&self) -> String {
        let date = Date::new_0();
        date.set_utc_date(date.get_utc_date().wrapping_sub(1));
        self.day_of(date)
    }

    fn day_of(&self, date: Date) -> String {
        self.local_time(&String::from(date.to_iso_string()))
            .map_or_else(String::new, |(day, _)| day)
    }

    /// The day as `YYYY-MM-DD` and the time as `HH:MM:SS`.
    fn local_time(&self, value: &str) -> Option<(String, String)> {
        let date = Date::new(&value.into());
        if date.get_time().is_nan() {
            return None;
        }
        // The server also uses UTC for unknown timezones
        let parts = [self.timezone.as_str(), DEFAULT_TIMEZONE]
            .iter()
            .find_map(|timezone| {
                let options = options(&[
                    ("timeZone", (*timezone).into()),
                    ("hourCycle", "h23".into()),
                    ("year", "numeric".into()),
                    ("month", "2-digit".into()),
                    ("day", "2-digit".into()),
                    ("hour", "2-digit".into()),
                    ("minute", "2-digit".into()),
                    ("second", "2-digit".into()),
                ]);
                let format = intl("DateTimeFormat", DEFAULT_LOCALE, &options)?;
                call(&format, "formatToParts", &[&date])?
                    .dyn_into::<Array>()
                    .ok()
            })?;
        let part = |name: &str| {
            parts
                .iter()
                .find(|part| get(part, "type").is_some_and(|kind| kind == *name))
                .and_then(|part| get(&part, "value")?.as_string())
        };
        Some((
            format!("{:0>4}-{}-{}", part("year")?, part("month")?, part("day")?),
            format!("{}:{}:{}", part("hour")?, part("minute")?, part("second")?),
        ))
    }

    pub fn count(&self, counted: Counted, count: i64) -> String {
        count_text(&self.locale, counted, count)
    }

    /// A price in its own currency. No digits are rounded away.
    pub fn price(&self, value: &str, currency: Option<&str>) -> String {
        match currency.map(str::trim).filter(|c| !c.is_empty()) {
            Some(currency) => self
                .currency(value, currency)
                .unwrap_or_else(|| format!("{value} {currency}")),
            None => value.to_string(),
        }
    }

    fn currency(&self, value: &str, currency: &str) -> Option<String> {
        let decimals = price_decimals(value)? as f64;
        let options = options(&[("style", "currency".into()), ("currency", currency.into())]);
        let mut format = intl("NumberFormat", &self.locale, &options)?;
        let usual_decimals = get(
            &call(&format, "resolvedOptions", &[])?,
            "maximumFractionDigits",
        )?
        .as_f64()?;
        if decimals > usual_decimals {
            set(&options, "maximumFractionDigits", &decimals.into());
            format = intl("NumberFormat", &self.locale, &options)?;
        }
        // As text, because a JavaScript number has only about 16 digits
        call(&format, "format", &[&value.into()])?.as_string()
    }

    /// The flag and the name of a country.
    pub fn country(&self, code: &str) -> String {
        match self.country_names().and_then(|names| name_of(&names, code)) {
            Some(name) => format!("{} {name}", flag(code)),
            None => code.to_string(),
        }
    }

    /// The codes of all countries with their flags and names, sorted by name.
    pub fn countries(&self) -> Vec<(&'static str, String)> {
        let names = self.country_names();
        let mut countries: Vec<(&str, String)> = country_codes()
            .map(|code| {
                let name = names.as_ref().and_then(|names| name_of(names, code));
                (code, name.unwrap_or_else(|| code.to_string()))
            })
            .collect();
        let collator = intl("Collator", &self.locale, &Object::new());
        let compare = |a: &str, b: &str| -> Option<Ordering> {
            let result = call(collator.as_ref()?, "compare", &[&a.into(), &b.into()])?;
            result.as_f64()?.partial_cmp(&0.0)
        };
        countries.sort_by(|(_, a), (_, b)| compare(a, b).unwrap_or_else(|| a.cmp(b)));
        for (code, name) in &mut countries {
            *name = format!("{} {name}", flag(code));
        }
        countries
    }

    fn country_names(&self) -> Option<JsValue> {
        let options = options(&[("type", "region".into()), ("fallback", "none".into())]);
        intl("DisplayNames", &self.locale, &options)
    }
}

fn name_of(names: &JsValue, code: &str) -> Option<String> {
    // `Intl` also knows regions with three digits
    if code.len() != 2 {
        return None;
    }
    call(names, "of", &[&code.into()])?.as_string()
}

/// Creates an object of `Intl` for the locale, or for English if the browser rejects the locale.
fn intl(class: &str, locale: &str, options: &Object) -> Option<JsValue> {
    let class: Function = get(&get(&js_sys::global(), "Intl")?, class)?
        .dyn_into()
        .ok()?;
    [locale, DEFAULT_LOCALE]
        .iter()
        .find_map(|locale| Reflect::construct(&class, &Array::of2(&(*locale).into(), options)).ok())
}

fn options(entries: &[(&str, JsValue)]) -> Object {
    let options = Object::new();
    for (name, value) in entries {
        set(&options, name, value);
    }
    options
}

/// Cannot fail, because the objects here are plain ones of our own.
fn set(object: &Object, name: &str, value: &JsValue) {
    let _ = Reflect::set(object, &name.into(), value);
}

fn get(object: &JsValue, name: &str) -> Option<JsValue> {
    Reflect::get(object, &name.into()).ok()
}

fn call(object: &JsValue, method: &str, arguments: &[&JsValue]) -> Option<JsValue> {
    let method: Function = get(object, method)?.dyn_into().ok()?;
    let arguments: Array = arguments.iter().copied().collect();
    method.apply(object, &arguments).ok()
}
