// SPDX-License-Identifier: MIT OR Apache-2.0

//! Dynamic (map-fed) events (ROADMAP row 14, DESIGN section 3): an [`Event`] built field by field at
//! run time, for a caller whose fields are not known at compile time. The body has the same shape as
//! a typed event's (`{"fields": {"<path>": {"d": ...}}}`), so a reader treats both alike.
//!
//! Every field is added by naming its disposition: [`DynamicEvent::redact`] (no value is passed at
//! all), [`DynamicEvent::fingerprint`] (a keyed tag, or redacted when the context holds no key) or
//! [`DynamicEvent::keep`] (the value is stored as given: the one deliberate way a value enters the
//! body). There is no call that stores a value without saying so. Unlike a derive, nothing checks
//! that a field is safe to keep: that is the caller's decision at each `keep`.

use crate::chain::{Error, Event};
use redactant::{Context, Disposition};
use serde::Serialize;
use serde_json::{Map, Value, json};

/// A builder for an [`Event`] whose fields are chosen at run time.
pub struct DynamicEvent<'c, 'k> {
    cx: &'c Context<'k>,
    schema: String,
    fields: Map<String, Value>,
    error: Option<Error>,
}

impl<'c, 'k> DynamicEvent<'c, 'k> {
    /// Start an event of the caller's `schema` (a stable name such as `login/1`; must not be empty).
    /// `cx` supplies the fingerprint key and `key_id`, as for [`typed_event`](crate::typed_event).
    pub fn new(schema: impl Into<String>, cx: &'c Context<'k>) -> Self {
        let schema = schema.into();
        let error = schema
            .is_empty()
            .then(|| Error::Canonical("dynamic event: schema must not be empty".into()));
        DynamicEvent {
            cx,
            schema,
            fields: Map::new(),
            error,
        }
    }

    fn put(&mut self, path: &str, entry: Value) {
        if path.is_empty() {
            self.error
                .get_or_insert(Error::Canonical("dynamic event: empty field path".into()));
        } else if self.fields.insert(path.to_string(), entry).is_some() {
            self.error.get_or_insert(Error::Canonical(format!(
                "dynamic event: field {path:?} given twice"
            )));
        }
    }

    /// Record that `path` existed and was withheld. No value is taken.
    pub fn redact(mut self, path: &str) -> Self {
        self.put(path, json!({"d": "redacted"}));
        self
    }

    /// Record a keyed tag of `data` (the same value gives the same tag, the value is not stored).
    /// Without a key in the context this is recorded as redacted (fails closed).
    pub fn fingerprint(mut self, path: &str, data: &[u8]) -> Self {
        let entry = match self.cx.fingerprint(data) {
            Disposition::Fingerprint(f) => json!({"d": "fp", "v": f.to_string()}),
            // `Disposition` is non-exhaustive: anything else fails closed.
            _ => json!({"d": "redacted"}),
        };
        self.put(path, entry);
        self
    }

    /// Store `value` as given. Only call this for a value that is safe to keep in an audit trail.
    pub fn keep<V: Serialize + ?Sized>(mut self, path: &str, value: &V) -> Self {
        match serde_json::to_value(value) {
            Ok(v) => self.put(path, json!({"d": "kept", "v": v})),
            Err(e) => {
                self.error.get_or_insert(Error::Canonical(e.to_string()));
            }
        }
        self
    }

    /// Finish: the [`Event`] at the caller's `time`, or the first error met while adding fields.
    pub fn build(self, time: impl Into<String>) -> Result<Event, Error> {
        if let Some(e) = self.error {
            return Err(e);
        }
        let mut body = Map::new();
        body.insert("fields".into(), Value::Object(self.fields));
        Ok(Event {
            time: time.into(),
            schema: self.schema,
            key_id: self.cx.key_id().map(String::from),
            body: Value::Object(body),
        })
    }
}
