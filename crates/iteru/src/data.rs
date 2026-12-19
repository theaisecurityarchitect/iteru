//! A value as in JSON whose objects keep their keys in the order they were
//! written, and the paths that lead to its parts.

use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, MapAccess, SeqAccess, Unexpected, Visitor};
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Number, Value};

/// How the message about a key that is written twice starts.
pub(crate) const TWICE: &str = "the key ";

/// Any value JSON can hold.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Data {
    /// Nothing.
    #[default]
    Null,
    /// True or false.
    Bool(bool),
    /// A number.
    Number(Number),
    /// A text.
    Text(String),
    /// Values in a row.
    List(Vec<Data>),
    /// Values by name, in the order they were written.
    Object(Vec<(String, Data)>),
}

impl Data {
    /// How deep lists and objects are nested.
    pub fn depth(&self) -> usize {
        match self {
            Self::List(a) => 1 + a.iter().map(Self::depth).max().unwrap_or(0),
            Self::Object(o) => 1 + o.iter().map(|(_, v)| v.depth()).max().unwrap_or(0),
            _ => 0,
        }
    }

    /// The number of parts, or nothing if it has no parts.
    pub fn parts(&self) -> Option<usize> {
        match self {
            Self::List(a) => Some(a.len()),
            Self::Object(o) => Some(o.len()),
            _ => None,
        }
    }

    /// The part at a place.
    pub fn part(&self, at: usize) -> Option<&Self> {
        match self {
            Self::List(a) => a.get(at),
            Self::Object(o) => o.get(at).map(|(_, v)| v),
            _ => None,
        }
    }

    /// A value without parts in short, as text. Nothing for lists and
    /// objects that hold something.
    pub fn plain(&self) -> Option<String> {
        Some(match self {
            Self::Null => "null".into(),
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => n.to_string(),
            Self::Text(t) => t.clone(),
            Self::List(a) if a.is_empty() => "[]".into(),
            Self::Object(o) if o.is_empty() => "{}".into(),
            _ => return None,
        })
    }

    fn unexpected(&self) -> Unexpected<'_> {
        match self {
            Self::Null => Unexpected::Unit,
            Self::Bool(b) => Unexpected::Bool(*b),
            Self::Number(n) => n.as_u64().map_or_else(
                || {
                    n.as_i64().map_or_else(
                        || Unexpected::Float(n.as_f64().unwrap_or(f64::NAN)),
                        Unexpected::Signed,
                    )
                },
                Unexpected::Unsigned,
            ),
            Self::Text(t) => Unexpected::Str(t),
            Self::List(_) => Unexpected::Seq,
            Self::Object(_) => Unexpected::Map,
        }
    }
}

impl From<Data> for Value {
    fn from(d: Data) -> Self {
        match d {
            Data::Null => Self::Null,
            Data::Bool(b) => Self::Bool(b),
            Data::Number(n) => Self::Number(n),
            Data::Text(t) => Self::String(t),
            Data::List(a) => Self::Array(a.into_iter().map(Self::from).collect()),
            Data::Object(o) => Self::Object(
                o.into_iter()
                    .map(|(k, v)| (k, Self::from(v)))
                    .collect::<Map<_, _>>(),
            ),
        }
    }
}

impl Serialize for Data {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Null => s.serialize_unit(),
            Self::Bool(b) => s.serialize_bool(*b),
            Self::Number(n) => n.serialize(s),
            Self::Text(t) => s.serialize_str(t),
            Self::List(a) => {
                let mut seq = s.serialize_seq(Some(a.len()))?;
                for v in a {
                    seq.serialize_element(v)?;
                }
                seq.end()
            }
            Self::Object(o) => {
                let mut map = s.serialize_map(Some(o.len()))?;
                for (k, v) in o {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

/// Reads strictly: an object that holds a key twice is an error. A reader
/// that silently keeps the last one would let two readers of the same text
/// see two different things.
impl<'de> Deserialize<'de> for Data {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Data;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON value")
            }
            fn visit_bool<E>(self, v: bool) -> Result<Data, E> {
                Ok(Data::Bool(v))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Data, E> {
                Ok(Data::Number(v.into()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Data, E> {
                Ok(Data::Number(v.into()))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Data, E> {
                Ok(Number::from_f64(v).map_or(Data::Null, Data::Number))
            }
            fn visit_str<E>(self, v: &str) -> Result<Data, E> {
                Ok(Data::Text(v.to_string()))
            }
            fn visit_string<E>(self, v: String) -> Result<Data, E> {
                Ok(Data::Text(v))
            }
            fn visit_unit<E>(self) -> Result<Data, E> {
                Ok(Data::Null)
            }
            fn visit_none<E>(self) -> Result<Data, E> {
                Ok(Data::Null)
            }
            fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Data, D::Error> {
                Data::deserialize(d)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Data, A::Error> {
                let mut out = Vec::new();
                while let Some(v) = a.next_element()? {
                    out.push(v);
                }
                Ok(Data::List(out))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Data, A::Error> {
                let mut out: Vec<(String, Data)> = Vec::new();
                let mut known = std::collections::HashSet::new();
                while let Some(key) = a.next_key::<String>()? {
                    if !known.insert(key.clone()) {
                        let shown: String = key.chars().take(40).collect();
                        return Err(de::Error::custom(format!(
                            "{TWICE}\"{shown}\" is written twice in one object"
                        )));
                    }
                    out.push((key, a.next_value()?));
                }
                Ok(Data::Object(out))
            }
        }
        d.deserialize_any(V)
    }
}

impl JsonSchema for Data {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Data".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"description": "Any value. Objects keep the order of their keys."})
    }
}

type JsonError = serde_json::Error;

struct Items(std::vec::IntoIter<Data>);

impl<'de> SeqAccess<'de> for Items {
    type Error = JsonError;
    fn next_element_seed<T: de::DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, JsonError> {
        self.0.next().map(|v| seed.deserialize(v)).transpose()
    }
    fn size_hint(&self) -> Option<usize> {
        Some(self.0.len())
    }
}

struct Entries(std::vec::IntoIter<(String, Data)>, Option<Data>);

impl<'de> MapAccess<'de> for Entries {
    type Error = JsonError;
    fn next_key_seed<K: de::DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, JsonError> {
        let Some((k, v)) = self.0.next() else {
            return Ok(None);
        };
        self.1 = Some(v);
        seed.deserialize(Data::Text(k)).map(Some)
    }
    fn next_value_seed<V: de::DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, JsonError> {
        match self.1.take() {
            Some(v) => seed.deserialize(v),
            None => Err(de::Error::custom("a value is missing")),
        }
    }
    fn size_hint(&self) -> Option<usize> {
        Some(self.0.len())
    }
}

/// Lets the types of the model be read from a value, in its order.
impl<'de> Deserializer<'de> for Data {
    type Error = JsonError;

    fn deserialize_any<V: Visitor<'de>>(self, v: V) -> Result<V::Value, JsonError> {
        match self {
            Self::Null => v.visit_unit(),
            Self::Bool(b) => v.visit_bool(b),
            Self::Number(n) => n.deserialize_any(v),
            Self::Text(t) => v.visit_string(t),
            Self::List(a) => {
                let mut items = Items(a.into_iter());
                let n = items.0.len();
                let out = v.visit_seq(&mut items)?;
                if items.0.len() > 0 {
                    return Err(de::Error::invalid_length(n, &"fewer values"));
                }
                Ok(out)
            }
            Self::Object(o) => v.visit_map(Entries(o.into_iter(), None)),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, v: V) -> Result<V::Value, JsonError> {
        match self {
            Self::Null => v.visit_none(),
            some => v.visit_some(some),
        }
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        v: V,
    ) -> Result<V::Value, JsonError> {
        v.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        v: V,
    ) -> Result<V::Value, JsonError> {
        match &self {
            Self::Text(_) | Self::Object(_) => {
                Value::from(self).deserialize_enum(name, variants, v)
            }
            other => Err(de::Error::invalid_type(other.unexpected(), &"a text")),
        }
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct seq tuple tuple_struct map struct
        identifier ignored_any
    }
}

/// One step of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    Key(String),
    Place(usize),
}

/// Reads a path such as `a.b[0]["a key"]` or `$` at the start of `text`.
/// Returns the steps and what follows. A key without quotes ends at a blank.
pub(crate) fn read_path(text: &str) -> Option<(Vec<Step>, &str)> {
    let mut steps = Vec::new();
    let mut rest = text;
    let mut start = true;
    if let Some(r) = rest.strip_prefix('$')
        && (r.is_empty()
            || r.starts_with(['.', '[', '@', ','])
            || r.starts_with(char::is_whitespace))
    {
        rest = r;
        start = false;
    }
    loop {
        if let Some(r) = rest.strip_prefix('[') {
            let r = r.trim_start();
            if let Some(quote) = r.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                let mut key = String::new();
                let mut chars = r[1..].char_indices();
                let end = loop {
                    match chars.next()? {
                        (i, c) if c == quote => break i,
                        (_, '\\') => key.push(chars.next()?.1),
                        (_, c) => key.push(c),
                    }
                };
                steps.push(Step::Key(key));
                rest = r[1 + end + 1..].trim_start().strip_prefix(']')?;
            } else {
                let (n, r) = r.split_once(']')?;
                steps.push(Step::Place(n.trim().parse().ok()?));
                rest = r;
            }
        } else {
            let r = match rest.strip_prefix('.') {
                Some(r) if !start => r,
                _ if start => rest,
                _ => break,
            };
            let end = r
                .find(|c: char| {
                    c.is_whitespace()
                        || matches!(c, '.' | '[' | ']' | '@' | ',' | '{' | '}' | '"' | ':')
                })
                .unwrap_or(r.len());
            if end == 0 {
                return None;
            }
            steps.push(Step::Key(r[..end].to_string()));
            rest = &r[end..];
        }
        start = false;
        if steps.len() > 256 {
            return None;
        }
    }
    Some((steps, rest))
}

impl Data {
    /// The places that lead to what a path names, from the outermost in.
    pub(crate) fn find(&self, steps: &[Step]) -> Option<Vec<usize>> {
        let mut here = self;
        let mut out = Vec::with_capacity(steps.len());
        for step in steps {
            let at = match (step, here) {
                (Step::Key(k), Self::Object(o)) => o.iter().position(|(name, _)| name == k)?,
                (Step::Place(i), Self::List(_)) => *i,
                _ => return None,
            };
            here = here.part(at)?;
            out.push(at);
        }
        Some(out)
    }
}

/// `key` as the next step of a path written out.
pub(crate) fn with_key(path: &str, key: &str) -> String {
    let simple = !key.is_empty()
        && !key.starts_with('$')
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '+' | '$'));
    if !simple {
        let key = key.replace('\\', "\\\\").replace('"', "\\\"");
        return format!("{path}[\"{key}\"]");
    }
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_and_paths() {
        let text = r#"{"z":1,"a":{"k k":[true,null,"x"],"10":{},"2":2.5},"b":[]}"#;
        let d: Data = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&d).unwrap(), text);
        assert_eq!(Data::deserialize(d.clone()).unwrap(), d);
        assert_eq!(d.depth(), 3);
        let (steps, rest) = read_path("a[\"k k\"][2] fill:red").unwrap();
        assert_eq!(rest, " fill:red");
        assert_eq!(d.find(&steps), Some(vec![1, 0, 2]));
        assert_eq!(read_path("$").unwrap().0, []);
        assert_eq!(
            read_path("$.a.10@{").unwrap(),
            (read_path("a.10").unwrap().0, "@{")
        );
        assert_eq!(d.find(&read_path("a[0]").unwrap().0), None);
        for bad in ["", "a.", "[", "[x]", "[\"a", "[1", ".a", "a..b"] {
            assert!(read_path(bad).is_none(), "{bad}");
        }
        assert_eq!(with_key("a", "b c\""), "a[\"b c\\\"\"]");
        let twice = serde_json::from_str::<Data>(r#"{"a":1,"a":2}"#).unwrap_err();
        assert!(twice.to_string().starts_with(TWICE));
    }
}
