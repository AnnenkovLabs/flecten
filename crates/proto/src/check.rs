//! Validation shared by all protocol types. Lengths count whole characters.

use serde::{Deserialize, Deserializer};

pub use fl_base::json::{Issue, join, js_f64 as number, js_f64_opt as opt_number, read};
pub use fl_base::strings::{is_space, trim as js_trim};
pub use fl_base::utf16::len as utf16_len;

/// Checks bounds that the shape alone does not express and applies trimming.
pub trait Validate {
    /// `path` is where this value sits inside the parsed document.
    fn validate(&mut self, path: &str) -> Result<(), Issue>;
}

impl<T: Validate> Validate for Option<T> {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.as_mut().map_or(Ok(()), |value| value.validate(path))
    }
}

impl<T: Validate> Validate for Vec<T> {
    fn validate(&mut self, path: &str) -> Result<(), Issue> {
        self.iter_mut()
            .enumerate()
            .try_for_each(|(i, value)| value.validate(&join(path, &i.to_string())))
    }
}

/// Gives each type `parse(serde_json::Value)`: deserialize, then validate.
#[macro_export]
macro_rules! parsed {
    ($($type:ty),+ $(,)?) => {$(
        impl $type {
            /// Reads and validates an untrusted value.
            pub fn parse(value: serde_json::Value) -> Result<Self, $crate::Issue> {
                let mut parsed: Self = $crate::check::read(value)?;
                $crate::Validate::validate(&mut parsed, "")?;
                Ok(parsed)
            }
        }
    )+};
}

/// A closed set of strings: the enum, `ALL` in declaration order and `as_str`.
#[macro_export]
macro_rules! str_enum {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
        pub enum $name {
            $($(#[$vmeta])* #[serde(rename = $text)] $variant),+
        }

        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The wire spelling.
            pub fn as_str(self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }
        }
    };
}

/// Requires `ok`, else reports `message`.
pub fn ensure(ok: bool, path: &str, key: &str, message: &str) -> Result<(), Issue> {
    if ok {
        Ok(())
    } else {
        Err(Issue::at(path, key, message))
    }
}

/// String length bounds.
pub fn len(text: &str, min: usize, max: usize, path: &str, key: &str) -> Result<(), Issue> {
    let length = text.chars().count();
    if length < min {
        Err(Issue::at(
            path,
            key,
            format!("Too short: expected at least {min} characters"),
        ))
    } else if length > max {
        Err(Issue::at(
            path,
            key,
            format!("Too long: expected at most {max} characters"),
        ))
    } else {
        Ok(())
    }
}

/// String length bounds on an optional field.
pub fn opt_len(
    text: &Option<String>,
    min: usize,
    max: usize,
    path: &str,
    key: &str,
) -> Result<(), Issue> {
    text.as_deref()
        .map_or(Ok(()), |text| len(text, min, max, path, key))
}

/// Trims in place, then checks the length.
pub fn trimmed(
    text: &mut String,
    min: usize,
    max: usize,
    path: &str,
    key: &str,
) -> Result<(), Issue> {
    let kept = js_trim(text);
    if kept.len() != text.len() {
        *text = kept.to_owned();
    }
    len(text, min, max, path, key)
}

/// `trimmed` on an optional field.
pub fn opt_trimmed(
    text: &mut Option<String>,
    min: usize,
    max: usize,
    path: &str,
    key: &str,
) -> Result<(), Issue> {
    text.as_mut()
        .map_or(Ok(()), |text| trimmed(text, min, max, path, key))
}

/// List size bounds.
pub fn count(items: usize, min: usize, max: usize, path: &str, key: &str) -> Result<(), Issue> {
    if items < min {
        Err(Issue::at(
            path,
            key,
            format!("Too small: expected at least {min} items"),
        ))
    } else if items > max {
        Err(Issue::at(
            path,
            key,
            format!("Too big: expected at most {max} items"),
        ))
    } else {
        Ok(())
    }
}

/// Size bound of a list and the length bounds of each of its strings.
pub fn strings(
    items: &[String],
    max_items: usize,
    min: usize,
    max: usize,
    path: &str,
    key: &str,
) -> Result<(), Issue> {
    count(items.len(), 0, max_items, path, key)?;
    items
        .iter()
        .try_for_each(|item| len(item, min, max, path, key))
}

/// Inclusive numeric range.
pub fn range(value: f64, min: f64, max: f64, path: &str, key: &str) -> Result<(), Issue> {
    ensure(
        value >= min && value <= max,
        path,
        key,
        &format!("Expected a number from {min} to {max}"),
    )
}

/// Trims and requires an absolute URL.
pub fn url(text: &mut String, path: &str, key: &str) -> Result<url::Url, Issue> {
    trimmed(text, 0, usize::MAX, path, key)?;
    url::Url::parse(text).map_err(|_| Issue::at(path, key, "Invalid URL"))
}

/// A UTC timestamp such as `2026-01-31T10:20:30.123Z`; seconds are required.
pub fn datetime(text: &str, path: &str, key: &str) -> Result<(), Issue> {
    ensure(is_datetime(text), path, key, "Invalid ISO datetime")
}

fn is_datetime(text: &str) -> bool {
    let Some(body) = text.strip_suffix('Z') else {
        return false;
    };
    let (main, fraction) = match body.split_once('.') {
        Some((main, fraction)) => (main, Some(fraction)),
        None => (body, None),
    };
    if fraction.is_some_and(|f| f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    let shape = b"0000-00-00T00:00:00";
    // Minutes precision is accepted when there is no fraction.
    let full = main.len() == shape.len();
    if !(full || (main.len() == 16 && fraction.is_none())) {
        return false;
    }
    let fits = main.bytes().zip(shape).all(|(b, &s)| match s {
        b'0' => b.is_ascii_digit(),
        _ => b == s,
    });
    if !fits {
        return false;
    }
    let number = |from: usize| main[from..from + 2].parse::<u32>().unwrap_or(99);
    let year: u32 = main[..4].parse().unwrap_or(0);
    let (month, day) = (number(5), number(8));
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    (1..=days).contains(&day) && number(11) < 24 && number(14) < 60 && (!full || number(17) < 60)
}

/// Keeps an explicit `null` as a present value (with `default`).
pub fn some<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}
