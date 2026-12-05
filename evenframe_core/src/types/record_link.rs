//! A link from one record to another: the linked record's id, or the record
//! itself where a query fetched it. `RecordLink` holds a fetched record inline,
//! `BoxedRecordLink` on the heap; they read, write and map alike.

use crate::traits::EvenframeTable;
use crate::types::record_id::parse_record_id;
use crate::validator::validate::{Validate, ValidationErrors};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned, de::Error};
use serde_json::Value;
use surrealdb_types::{Kind, RecordId, SurrealValue};

/// The id half writes as the SDK's `RecordId` does, `{ table, key }` with the
/// key tagged by kind, and the record half as the record does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum RecordLink<T: EvenframeTable> {
    Id(RecordId),
    Object(T),
}

/// A `RecordLink` whose fetched record is on the heap, for a link back to its
/// own type, which an inline record would make infinitely large, or to a record
/// large enough to bloat every struct holding the link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum BoxedRecordLink<T: EvenframeTable> {
    Id(RecordId),
    Object(Box<T>),
}

/// The two halves a link is built from, so both links share one reader.
trait LinkParts<T>: Sized {
    fn id(id: RecordId) -> Self;
    fn object(record: T) -> Self;
}

impl<T: EvenframeTable> LinkParts<T> for RecordLink<T> {
    fn id(id: RecordId) -> Self {
        RecordLink::Id(id)
    }

    fn object(record: T) -> Self {
        RecordLink::Object(record)
    }
}

impl<T: EvenframeTable> LinkParts<T> for BoxedRecordLink<T> {
    fn id(id: RecordId) -> Self {
        BoxedRecordLink::Id(id)
    }

    fn object(record: T) -> Self {
        BoxedRecordLink::Object(Box::new(record))
    }
}

/// A fetched record is checked as the record; an id has nothing to check.
impl<T: EvenframeTable + Validate> Validate for RecordLink<T> {
    fn validate(&self) -> Result<(), ValidationErrors> {
        match self {
            RecordLink::Id(_) => Ok(()),
            RecordLink::Object(record) => record.validate(),
        }
    }
}

impl<T: EvenframeTable + Validate> Validate for BoxedRecordLink<T> {
    fn validate(&self) -> Result<(), ValidationErrors> {
        match self {
            BoxedRecordLink::Id(_) => Ok(()),
            BoxedRecordLink::Object(record) => record.validate(),
        }
    }
}

impl<'de, T> Deserialize<'de> for RecordLink<T>
where
    T: EvenframeTable + DeserializeOwned,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        read_json(Value::deserialize(deserializer)?)
    }
}

impl<'de, T> Deserialize<'de> for BoxedRecordLink<T>
where
    T: EvenframeTable + DeserializeOwned,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        read_json(Value::deserialize(deserializer)?)
    }
}

/// Reads the id as the SDK writes it or as `table:key` text, and an object as
/// the linked record. A fetched record with fields `T` does not have falls back
/// to its `id`.
fn read_json<T, Link, E>(value: Value) -> Result<Link, E>
where
    T: EvenframeTable + DeserializeOwned,
    Link: LinkParts<T>,
    E: Error,
{
    let link_type = std::any::type_name::<T>();
    match &value {
        Value::String(text) => parse_record_id(text)
            .map(Link::id)
            .map_err(|error| E::custom(format!("RecordLink<{link_type}>: {error}"))),
        Value::Object(fields) => {
            let record_error = match T::deserialize(&value) {
                Ok(record) => return Ok(Link::object(record)),
                Err(error) => error,
            };
            let id_error = match RecordId::deserialize(&value) {
                Ok(id) => return Ok(Link::id(id)),
                Err(error) => error,
            };
            let fetched_id = match fields.get("id") {
                Some(Value::String(text)) => {
                    parse_record_id(text).map_err(|error| error.to_string())
                }
                Some(id @ Value::Object(_)) => {
                    RecordId::deserialize(id).map_err(|error| error.to_string())
                }
                _ => {
                    return Err(E::custom(format!(
                        "RecordLink<{link_type}>: the object is neither the record \
                         ({record_error}) nor a record id ({id_error})"
                    )));
                }
            };
            fetched_id.map(Link::id).map_err(|error| {
                E::custom(format!(
                    "RecordLink<{link_type}>: the object is not the record \
                     ({record_error}), and its id is not a record id: {error}"
                ))
            })
        }
        other => Err(E::custom(format!(
            "RecordLink<{link_type}> must be a record id or the record, got {other}"
        ))),
    }
}

impl<T> SurrealValue for RecordLink<T>
where
    T: EvenframeTable + SurrealValue,
{
    fn kind_of() -> Kind {
        Kind::Either(vec![Kind::Record(Vec::new()), T::kind_of()])
    }

    fn is_value(value: &surrealdb_types::Value) -> bool {
        matches!(value, surrealdb_types::Value::RecordId(_)) || T::is_value(value)
    }

    fn into_value(self) -> surrealdb_types::Value {
        match self {
            RecordLink::Id(id) => surrealdb_types::Value::RecordId(id),
            RecordLink::Object(record) => record.into_value(),
        }
    }

    fn from_value(value: surrealdb_types::Value) -> Result<Self, surrealdb_types::Error> {
        read_surreal(value)
    }
}

impl<T> SurrealValue for BoxedRecordLink<T>
where
    T: EvenframeTable + SurrealValue,
{
    fn kind_of() -> Kind {
        RecordLink::<T>::kind_of()
    }

    fn is_value(value: &surrealdb_types::Value) -> bool {
        RecordLink::<T>::is_value(value)
    }

    fn into_value(self) -> surrealdb_types::Value {
        match self {
            BoxedRecordLink::Id(id) => surrealdb_types::Value::RecordId(id),
            BoxedRecordLink::Object(record) => (*record).into_value(),
        }
    }

    fn from_value(value: surrealdb_types::Value) -> Result<Self, surrealdb_types::Error> {
        read_surreal(value)
    }
}

/// Reads a record id as the id and anything else as the record; an object that
/// is not the record but carries a record id reads as that id.
fn read_surreal<T, Link>(value: surrealdb_types::Value) -> Result<Link, surrealdb_types::Error>
where
    T: EvenframeTable + SurrealValue,
    Link: LinkParts<T>,
{
    match value {
        surrealdb_types::Value::RecordId(id) => Ok(Link::id(id)),
        surrealdb_types::Value::Object(object) => {
            match T::from_value(surrealdb_types::Value::Object(object.clone())) {
                Ok(record) => Ok(Link::object(record)),
                Err(record_error) => match object.get("id") {
                    Some(surrealdb_types::Value::RecordId(id)) => Ok(Link::id(id.clone())),
                    _ => Err(record_error),
                },
            }
        }
        record => T::from_value(record).map(Link::object),
    }
}

#[cfg(test)]
mod tests {
    use super::{BoxedRecordLink, RecordLink};
    use crate::traits::EvenframeTable;
    use serde::{Deserialize, Serialize};
    use serde_json::json;
    use surrealdb_types::{RecordId, SurrealValue, Value};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SurrealValue)]
    #[serde(deny_unknown_fields)]
    #[surreal(crate = "surrealdb_types")]
    struct Author {
        id: RecordId,
        name: String,
    }

    impl EvenframeTable for Author {}

    fn read(value: serde_json::Value) -> Result<RecordLink<Author>, serde_json::Error> {
        serde_json::from_value(value)
    }

    #[test]
    fn the_id_writes_as_the_sdk_does() {
        let link: RecordLink<Author> = RecordLink::Id(RecordId::new("author", 7_i64));
        assert_eq!(
            serde_json::to_value(&link).expect("serializes"),
            json!({ "table": "author", "key": { "Number": 7 } })
        );
        assert_eq!(
            read(json!({ "table": "author", "key": { "String": "ada" } })).expect("reads"),
            RecordLink::Id(RecordId::new("author", "ada"))
        );
    }

    #[test]
    fn text_ids_keep_their_key_type() {
        assert_eq!(
            read(json!("author:7")).expect("reads"),
            RecordLink::Id(RecordId::new("author", 7_i64))
        );
        assert_eq!(
            read(json!("author:`7`")).expect("reads"),
            RecordLink::Id(RecordId::new("author", "7"))
        );
        assert!(read(json!("author")).is_err());
        assert!(read(json!("")).is_err());
        assert!(read(json!(null)).is_err());
    }

    #[test]
    fn a_fetched_record_is_the_record() {
        let fetched = json!({
            "id": { "table": "author", "key": { "String": "ada" } },
            "name": "Ada",
        });
        assert_eq!(
            read(fetched).expect("reads"),
            RecordLink::Object(Author {
                id: RecordId::new("author", "ada"),
                name: "Ada".to_string(),
            })
        );
    }

    #[test]
    fn a_partly_fetched_record_is_its_id() {
        assert_eq!(
            read(json!({ "id": "author:ada", "bio": "…" })).expect("reads"),
            RecordLink::Id(RecordId::new("author", "ada"))
        );
        assert!(read(json!({ "bio": "…" })).is_err());
    }

    #[test]
    fn surreal_values_carry_the_id_or_the_record() {
        let id = RecordId::new("author", "ada");
        let link: RecordLink<Author> = RecordLink::Id(id.clone());
        assert_eq!(link.into_value(), Value::RecordId(id.clone()));
        assert_eq!(
            RecordLink::<Author>::from_value(Value::RecordId(id.clone())).expect("reads"),
            RecordLink::Id(id.clone())
        );
        let author = Author {
            id,
            name: "Ada".to_string(),
        };
        let record = RecordLink::Object(author.clone()).into_value();
        assert_eq!(
            RecordLink::<Author>::from_value(record).expect("reads"),
            RecordLink::Object(author)
        );

        let partial = Value::Object(
            [
                (
                    "id".to_owned(),
                    Value::RecordId(RecordId::new("author", "ada")),
                ),
                ("bio".to_owned(), Value::String("Mathematician".to_owned())),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(
            RecordLink::<Author>::from_value(partial).expect("a partial record reads by its id"),
            RecordLink::Id(RecordId::new("author", "ada"))
        );
    }

    /// A link back to its own type, which an inline `RecordLink` cannot hold.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SurrealValue)]
    #[surreal(crate = "surrealdb_types")]
    struct Seat {
        id: RecordId,
        reports_to: Option<BoxedRecordLink<Seat>>,
    }

    impl EvenframeTable for Seat {}

    #[test]
    fn a_boxed_link_reads_and_writes_as_a_link_does() {
        let lead = Seat {
            id: RecordId::new("seat", "lead"),
            reports_to: None,
        };
        let fetched = BoxedRecordLink::Object(Box::new(lead.clone()));
        let written = serde_json::to_value(&fetched).expect("serializes");
        assert_eq!(
            written,
            serde_json::to_value(RecordLink::Object(lead.clone())).expect("serializes")
        );
        assert_eq!(
            serde_json::from_value::<BoxedRecordLink<Seat>>(written).expect("reads"),
            fetched
        );
        assert_eq!(
            serde_json::from_value::<BoxedRecordLink<Seat>>(json!("seat:lead")).expect("reads"),
            BoxedRecordLink::Id(RecordId::new("seat", "lead"))
        );
        assert!(serde_json::from_value::<BoxedRecordLink<Seat>>(json!(7)).is_err());

        assert_eq!(
            BoxedRecordLink::<Seat>::from_value(fetched.clone().into_value()).expect("reads"),
            fetched
        );
        assert_eq!(
            BoxedRecordLink::<Seat>::from_value(Value::RecordId(lead.id.clone())).expect("reads"),
            BoxedRecordLink::Id(lead.id)
        );
    }
}
