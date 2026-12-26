//! The one deserializer behind every type that is read from a value. serde writes the code of a
//! type anew for each deserializer, so the size of the program grows with their number.

use std::fmt::{self, Display};
use std::vec;

use serde::de::{
    self, DeserializeSeed, Deserializer, Expected, MapAccess, SeqAccess, Unexpected, Visitor,
};
use serde_json::{Error, Value, map};

mod variant;

use variant::{Key, Variant};

/// Why a value was refused. The steps to the place are added on the way out.
#[derive(Debug)]
pub(super) struct Refusal(Box<(Error, Vec<String>)>);

impl Refusal {
    /// The keys and indexes from the whole value to the place, and the reason.
    pub(super) fn into_parts(self) -> (Vec<String>, Error) {
        let (error, mut steps) = *self.0;
        steps.reverse();
        (steps, error)
    }

    fn below(mut self, step: impl ToString) -> Self {
        self.0.1.push(step.to_string());
        self
    }
}

impl From<Error> for Refusal {
    fn from(error: Error) -> Self {
        Self(Box::new((error, Vec::new())))
    }
}

impl Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.0.fmt(f)
    }
}

impl std::error::Error for Refusal {}

impl de::Error for Refusal {
    fn custom<T: Display>(message: T) -> Self {
        <Error as de::Error>::custom(message).into()
    }

    fn invalid_type(unexpected: Unexpected<'_>, expected: &dyn Expected) -> Self {
        <Error as de::Error>::invalid_type(unexpected, expected).into()
    }

    fn invalid_value(unexpected: Unexpected<'_>, expected: &dyn Expected) -> Self {
        <Error as de::Error>::invalid_value(unexpected, expected).into()
    }
}

pub(super) struct Reader(pub(super) Value);

impl Reader {
    fn refuse<T>(&self, expected: &dyn Expected) -> Result<T, Refusal> {
        let found = match &self.0 {
            Value::Null => Unexpected::Unit,
            Value::Bool(value) => Unexpected::Bool(*value),
            Value::Number(number) => match (number.as_u64(), number.as_i64()) {
                (Some(value), _) => Unexpected::Unsigned(value),
                (None, Some(value)) => Unexpected::Signed(value),
                (None, None) => Unexpected::Float(number.as_f64().unwrap_or_default()),
            },
            Value::String(text) => Unexpected::Str(text),
            Value::Array(_) => Unexpected::Seq,
            Value::Object(_) => Unexpected::Map,
        };
        Err(de::Error::invalid_type(found, expected))
    }
}

/// Passes on the kinds of value that a type can be made of and refuses the others.
macro_rules! only {
    ($($method:ident($($argument:ty),*) => $kinds:pat,)*) => {$(
        fn $method<V: Visitor<'de>>(self, $(_: $argument,)* visitor: V) -> Result<V::Value, Refusal> {
            match self.0 {
                $kinds => self.deserialize_any(visitor),
                _ => self.refuse(&visitor),
            }
        }
    )*};
}

impl<'de> Deserializer<'de> for Reader {
    type Error = Refusal;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Refusal> {
        match self.0 {
            Value::Null => visitor.visit_unit(),
            Value::Bool(value) => visitor.visit_bool(value),
            Value::Number(number) => Ok(number.deserialize_any(visitor)?),
            Value::String(text) => visitor.visit_string(text),
            Value::Array(items) => {
                let count = items.len();
                let mut items = Items(items.into_iter().enumerate());
                let read = visitor.visit_seq(&mut items)?;
                if items.0.len() == 0 {
                    return Ok(read);
                }
                Err(de::Error::invalid_length(count, &"fewer elements in array"))
            }
            Value::Object(fields) => {
                let count = fields.len();
                let mut fields = Fields(fields.into_iter(), None);
                let read = visitor.visit_map(&mut fields)?;
                if fields.0.len() == 0 {
                    return Ok(read);
                }
                Err(de::Error::invalid_length(count, &"fewer elements in map"))
            }
        }
    }

    only! {
        deserialize_bool() => Value::Bool(_),
        deserialize_i8() => Value::Number(_),
        deserialize_i16() => Value::Number(_),
        deserialize_i32() => Value::Number(_),
        deserialize_i64() => Value::Number(_),
        deserialize_i128() => Value::Number(_),
        deserialize_u8() => Value::Number(_),
        deserialize_u16() => Value::Number(_),
        deserialize_u32() => Value::Number(_),
        deserialize_u64() => Value::Number(_),
        deserialize_u128() => Value::Number(_),
        deserialize_f32() => Value::Number(_),
        deserialize_f64() => Value::Number(_),
        deserialize_char() => Value::String(_),
        deserialize_str() => Value::String(_),
        deserialize_string() => Value::String(_),
        deserialize_identifier() => Value::String(_),
        deserialize_bytes() => Value::String(_) | Value::Array(_),
        deserialize_byte_buf() => Value::String(_) | Value::Array(_),
        deserialize_unit() => Value::Null,
        deserialize_unit_struct(&'static str) => Value::Null,
        deserialize_seq() => Value::Array(_),
        deserialize_tuple(usize) => Value::Array(_),
        deserialize_tuple_struct(&'static str, usize) => Value::Array(_),
        deserialize_map() => Value::Object(_),
        deserialize_struct(&'static str, &'static [&'static str]) => Value::Array(_) | Value::Object(_),
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Refusal> {
        match self.0 {
            Value::Null => visitor.visit_none(),
            _ => visitor.visit_some(self),
        }
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Refusal> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Refusal> {
        match self.0 {
            Value::String(variant) => visitor.visit_enum(Variant(variant, None)),
            Value::Object(fields) if fields.len() == 1 => match fields.into_iter().next() {
                Some((variant, content)) => visitor.visit_enum(Variant(variant, Some(content))),
                None => Err(de::Error::custom("expected a variant")),
            },
            Value::Object(_) => Err(de::Error::invalid_value(
                Unexpected::Map,
                &"map with a single key",
            )),
            _ => self.refuse(&"string or map"),
        }
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Refusal> {
        visitor.visit_unit()
    }
}

struct Items(std::iter::Enumerate<vec::IntoIter<Value>>);

impl<'de> SeqAccess<'de> for Items {
    type Error = Refusal;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Refusal> {
        let Some((index, item)) = self.0.next() else {
            return Ok(None);
        };
        let read = seed.deserialize(Reader(item));
        read.map(Some).map_err(|refusal| refusal.below(index))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.0.len())
    }
}

/// The fields that are left, and the one whose key was read last.
struct Fields(map::IntoIter, Option<(String, Value)>);

impl<'de> MapAccess<'de> for Fields {
    type Error = Refusal;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Refusal> {
        let Some((key, value)) = self.0.next() else {
            return Ok(None);
        };
        let read = seed.deserialize(Key(key.clone()));
        let read = read.map(Some).map_err(|refusal| refusal.below(&key))?;
        self.1 = Some((key, value));
        Ok(read)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Refusal> {
        let Some((key, value)) = self.1.take() else {
            return Err(de::Error::custom("value is missing"));
        };
        let read = seed.deserialize(Reader(value));
        read.map_err(|refusal| refusal.below(key))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.0.len())
    }
}
