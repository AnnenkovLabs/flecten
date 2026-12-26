use std::io::{self, Write};

use serde::Serialize;
use serde_json::Value;
use serde_json::ser::{CompactFormatter, Formatter, PrettyFormatter, Serializer};

use super::JsonObject;
use super::number::js_number;

/// `value` as `JSON.stringify` writes it: the same numbers, escapes and key order, so texts and
/// hashes agree with those of the shell and with files on disk. Whole numbers keep all digits.
pub fn stringify(value: &Value) -> String {
    write(value, CompactFormatter)
}

/// `stringify` with an indent of two spaces.
pub fn stringify_pretty(value: &Value) -> String {
    write(value, PrettyFormatter::new())
}

/// `text` as a JSON string with its quotes.
pub fn quote(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

fn write<F: Formatter>(value: &Value, formatter: F) -> String {
    let mut output = Vec::new();
    let mut serializer = Serializer::with_formatter(&mut output, JsFormatter(formatter));
    // Writing a value with string keys into memory has no way to fail.
    let _ = Ordered(value).serialize(&mut serializer);
    crate::strings::lossy(output)
}

/// JavaScript objects list keys that are array indexes first, in ascending order.
struct Ordered<'a>(&'a Value);

impl Serialize for Ordered<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Array(items) => serializer.collect_seq(items.iter().map(Ordered)),
            Value::Object(fields) => {
                let indexes = indexes(fields);
                let first = indexes
                    .iter()
                    .filter_map(|(_, key)| fields.get_key_value(*key));
                let rest = fields.iter().filter(|(key, _)| array_index(key).is_none());
                serializer.collect_map(first.chain(rest).map(|(key, value)| (key, Ordered(value))))
            }
            plain => plain.serialize(serializer),
        }
    }
}

fn indexes(fields: &JsonObject) -> Vec<(u32, &String)> {
    let mut indexes: Vec<_> = fields
        .keys()
        .filter_map(|key| Some((array_index(key)?, key)))
        .collect();
    indexes.sort_unstable();
    indexes
}

fn array_index(key: &str) -> Option<u32> {
    let is_plain = crate::strings::is_digits(key) && (key == "0" || !key.starts_with('0'));
    is_plain
        .then(|| key.parse().ok())?
        .filter(|index| *index != u32::MAX)
}

/// Writes fractions as JavaScript does and leaves the layout to the formatter inside.
struct JsFormatter<F>(F);

impl<F: Formatter> Formatter for JsFormatter<F> {
    fn write_f64<W: ?Sized + Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(js_number(value).as_bytes())
    }

    fn begin_array<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_array(writer)
    }

    fn end_array<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_array(writer)
    }

    fn begin_array_value<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.0.begin_array_value(writer, first)
    }

    fn end_array_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_array_value(writer)
    }

    fn begin_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_object(writer)
    }

    fn end_object<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_object(writer)
    }

    fn begin_object_key<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.0.begin_object_key(writer, first)
    }

    fn begin_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_object_value(writer)
    }

    fn end_object_value<W: ?Sized + Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_object_value(writer)
    }
}
