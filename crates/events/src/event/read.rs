//! Reading an event without a copy of its fields: the type comes first in every journal, so the rest
//! of the object goes straight into the kind it names.

use std::fmt;
use std::marker::PhantomData;

use fl_base::json::JsonObject;
use serde::de::value::{
    BorrowedStrDeserializer, MapAccessDeserializer, MapDeserializer, StrDeserializer,
};
use serde::de::{
    DeserializeSeed, EnumAccess, Error, IgnoredAny, IntoDeserializer, MapAccess, VariantAccess,
    Visitor,
};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::kind::{FieldsDef, known_type};
use super::{Event, EventKind};
use crate::prompt_stamp::PromptStamp;
use crate::run_result::BudgetView;

impl<'de> Deserialize<'de> for Event {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(EventVisitor)
    }
}

struct EventVisitor;

impl<'de> Visitor<'de> for EventVisitor {
    type Value = Event;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an event")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Event, A::Error> {
        let mut object = JsonObject::new();
        if let Some(key) = map.next_key::<String>()? {
            if key == "type" {
                match map.next_value()? {
                    TypeName::Known(name) => return known(name, map),
                    TypeName::Other(name) => object.insert(key, name),
                };
            } else {
                object.insert(key, map.next_value()?);
            }
        }
        while let Some((key, value)) = map.next_entry()? {
            object.insert(key, value);
        }
        from_object(object).map_err(Error::custom)
    }
}

enum TypeName {
    Known(&'static str),
    Other(Value),
}

impl<'de> Deserialize<'de> for TypeName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NameVisitor;
        impl Visitor<'_> for NameVisitor {
            type Value = TypeName;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an event type")
            }

            fn visit_str<E: Error>(self, name: &str) -> Result<TypeName, E> {
                Ok(known_type(name).map_or_else(|| TypeName::Other(name.into()), TypeName::Known))
            }
        }
        deserializer.deserialize_str(NameVisitor)
    }
}

/// An event whose type is unknown or did not come first.
fn from_object(mut object: JsonObject) -> Result<Event, serde_json::Error> {
    let Some(name) = object.get("type").and_then(Value::as_str) else {
        return Err(Error::missing_field("type"));
    };
    if let Some(name) = known_type(name) {
        object.shift_remove("type");
        return known(name, MapDeserializer::new(object.into_iter()));
    }
    let session_id = object
        .get("sessionId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Ok(Event {
        session_id,
        kind: EventKind::Unknown(object),
    })
}

fn known<'de, A: MapAccess<'de>>(name: &'static str, map: A) -> Result<Event, A::Error> {
    let mut session_id = None;
    let kind = FieldsDef::deserialize(Named {
        name,
        fields: Fields {
            map,
            session_id: &mut session_id,
        },
    })?;
    match session_id {
        Some(session_id) => Ok(Event { session_id, kind }),
        None if matches!(kind, EventKind::Error(_)) => Ok(Event {
            session_id: String::new(),
            kind,
        }),
        None => Err(Error::missing_field("sessionId")),
    }
}

/// Presents a type and the fields after it as the enum variant of that name.
struct Named<'a, A> {
    name: &'static str,
    fields: Fields<'a, A>,
}

impl<'de, A: MapAccess<'de>> Deserializer<'de> for Named<'_, A> {
    type Error = A::Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, A::Error> {
        visitor.visit_enum(self)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit
        unit_struct newtype_struct seq tuple tuple_struct map struct enum identifier ignored_any
    }
}

impl<'de, 'a, A: MapAccess<'de>> EnumAccess<'de> for Named<'a, A> {
    type Error = A::Error;
    type Variant = Fields<'a, A>;

    fn variant_seed<S: DeserializeSeed<'de>>(
        self,
        seed: S,
    ) -> Result<(S::Value, Self::Variant), A::Error> {
        let name: StrDeserializer<'_, A::Error> = self.name.into_deserializer();
        Ok((seed.deserialize(name)?, self.fields))
    }
}

/// The fields of an event. The session is taken out on the way.
struct Fields<'a, A> {
    map: A,
    session_id: &'a mut Option<String>,
}

impl<'de, A: MapAccess<'de>> VariantAccess<'de> for Fields<'_, A> {
    type Error = A::Error;

    fn unit_variant(mut self) -> Result<(), A::Error> {
        while self.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(())
    }

    fn newtype_variant_seed<S: DeserializeSeed<'de>>(self, seed: S) -> Result<S::Value, A::Error> {
        seed.deserialize(MapAccessDeserializer::new(self))
    }

    fn tuple_variant<V: Visitor<'de>>(self, _: usize, _: V) -> Result<V::Value, A::Error> {
        Err(Error::custom("an event is an object"))
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, A::Error> {
        visitor.visit_map(self)
    }
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for Fields<'_, A> {
    type Error = A::Error;

    fn next_key_seed<S: DeserializeSeed<'de>>(
        &mut self,
        seed: S,
    ) -> Result<Option<S::Value>, A::Error> {
        let mut seed = Some(seed);
        loop {
            match self.map.next_key_seed(Key {
                seed: &mut seed,
                error: PhantomData::<A::Error>,
            })? {
                Some(None) => *self.session_id = Some(self.map.next_value()?),
                Some(key) => return Ok(key),
                None => return Ok(None),
            }
        }
    }

    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<S::Value, A::Error> {
        self.map.next_value_seed(seed)
    }

    fn size_hint(&self) -> Option<usize> {
        self.map.size_hint()
    }
}

/// A key for `seed`, or nothing when it is the session.
struct Key<'a, S, E> {
    seed: &'a mut Option<S>,
    error: PhantomData<E>,
}

impl<'de, S: DeserializeSeed<'de>, E> DeserializeSeed<'de> for Key<'_, S, E> {
    type Value = Option<S::Value>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_str(self)
    }
}

impl<'de, S: DeserializeSeed<'de>, E> Key<'_, S, E> {
    fn take<D: Deserializer<'de>>(self, name: &str, key: D) -> Result<Option<S::Value>, D::Error> {
        match self.seed.take_if(|_| name != "sessionId") {
            Some(seed) => seed.deserialize(key).map(Some),
            None => Ok(None),
        }
    }
}

impl<'de, S: DeserializeSeed<'de>, E> Visitor<'de> for Key<'_, S, E> {
    type Value = Option<S::Value>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a field name")
    }

    fn visit_str<X: Error>(self, name: &str) -> Result<Self::Value, X> {
        self.take(name, StrDeserializer::new(name))
    }

    fn visit_borrowed_str<X: Error>(self, name: &'de str) -> Result<Self::Value, X> {
        self.take(name, BorrowedStrDeserializer::new(name))
    }
}

/// Takes any object of the type and gives nothing for another value, which old journals can hold.
fn object_or_none<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    struct ObjectVisitor<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
        type Value = Option<T>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Option<T>, A::Error> {
            T::deserialize(MapAccessDeserializer::new(map)).map(Some)
        }

        fn visit_unit<E: Error>(self) -> Result<Option<T>, E> {
            Ok(None)
        }
    }
    deserializer.deserialize_any(ObjectVisitor(PhantomData))
}

pub(super) fn stamp<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Box<PromptStamp>>, D::Error> {
    object_or_none(deserializer)
}

pub(super) fn opt_budget<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<BudgetView>, D::Error> {
    object_or_none(deserializer)
}

pub(super) fn budget<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Box<BudgetView>, D::Error> {
    Ok(object_or_none(deserializer)?.unwrap_or_default())
}
