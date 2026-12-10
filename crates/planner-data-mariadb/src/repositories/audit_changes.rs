//! The `changes` column of both audit logs (database-schema.md D31): the JSON array of
//! web-api.md Audit entries, written from and read back into the domain `AuditChange` values
//! (domain-model.md `AuditEntry`, DM9).
//!
//! Each change object carries `field` and, by kind: `before` and `after` (both always present,
//! `null` for an absent value) for a field with values; nothing more for a long-text field;
//! `column` for the card order of a column; `board`, `before` and `after` for the board column
//! of a moved card; `tag`, `before` and `after` (numbers or `null`) for the WIP limit of a tag
//! column (FR-KBN-039). Values are in the field's API form: ids as numbers, sets and lists as
//! arrays of numbers, dates `YYYY-MM-DD`, date-times per W4 and W15, colours `#RRGGBB`.
//!
//! A stored value is read back through the entity's field table (`AuditEntity::audit_fields`):
//! the field name gives the kind of its values. A value that does not fit means the database
//! drifted from what this layer writes, reported as `DataError::Other` (LA13).

use planner_data::error::DataError;
use planner_domain::entities::{
    AuditChange, AuditEntity, AuditFieldKind, AuditValue, ChangeDetail,
};
use planner_domain::ids::{BoardColumnId, BoardId, TagId};
use planner_domain::time::{UtcDate, UtcDateTime, UtcDateTimeMs};
use planner_domain::values::{Color, WipLimit};
use serde_json::{Map, Value};

/// The JSON text of `changes`, the value of the `changes` column.
pub(crate) fn to_json(changes: &[AuditChange]) -> String {
    Value::Array(changes.iter().map(change_json).collect()).to_string()
}

/// Whether `text` is valid JSON: the hand-written check of `ck_audit_log_changes` (CG9).
pub(crate) fn is_valid_json(text: &str) -> bool {
    serde_json::from_str::<Value>(text).is_ok()
}

/// The changes stored in `text` for an entry on `entity` of `table`.
///
/// # Errors
///
/// `DataError::Other` when `text` is not the array this module writes for `entity`.
pub(crate) fn from_json<E: AuditEntity>(
    table: &'static str,
    entity: E,
    text: &str,
) -> Result<Vec<AuditChange>, DataError> {
    let corrupt = |detail: &str| {
        DataError::Other(format!("{table}.changes: stored value {detail}: {text:.200}").into())
    };
    let value: Value = serde_json::from_str(text).map_err(|_| corrupt("is not JSON"))?;
    let Value::Array(items) = value else {
        return Err(corrupt("is not an array"));
    };
    items
        .iter()
        .map(|item| change(entity, item).ok_or_else(|| corrupt("has an unknown change")))
        .collect()
}

fn change_json(change: &AuditChange) -> Value {
    let mut object = Map::new();
    object.insert("field".to_owned(), Value::from(change.field()));
    match change.detail() {
        ChangeDetail::Values { before, after } => {
            object.insert("before".to_owned(), value_json(before));
            object.insert("after".to_owned(), value_json(after));
        }
        ChangeDetail::NameOnly => {}
        ChangeDetail::CardOrder { column } => {
            object.insert("column".to_owned(), Value::from(column.get()));
        }
        ChangeDetail::BoardColumn {
            board,
            before,
            after,
        } => {
            object.insert("board".to_owned(), Value::from(board.get()));
            object.insert("before".to_owned(), Value::from(before.get()));
            object.insert("after".to_owned(), Value::from(after.get()));
        }
        ChangeDetail::WipLimit { tag, before, after } => {
            let limit = |l: &Option<WipLimit>| l.map_or(Value::Null, |l| Value::from(l.get()));
            object.insert("tag".to_owned(), Value::from(tag.get()));
            object.insert("before".to_owned(), limit(before));
            object.insert("after".to_owned(), limit(after));
        }
    }
    Value::Object(object)
}

fn value_json(value: &AuditValue) -> Value {
    match value {
        AuditValue::Absent => Value::Null,
        AuditValue::Bool(b) => Value::from(*b),
        AuditValue::Id(id) => Value::from(*id),
        AuditValue::Ids(ids) => Value::from(ids.clone()),
        AuditValue::Text(text) => Value::from(text.as_str()),
        AuditValue::Literal(literal) => Value::from(*literal),
        AuditValue::Date(date) => Value::from(date.format()),
        AuditValue::DateTime(at) => Value::from(at.format()),
        AuditValue::DateTimeMs(at) => Value::from(at.format()),
        AuditValue::Color(color) => Value::from(color.to_string()),
    }
}

/// The change of one stored object, or `None` when it does not fit `entity`'s fields.
fn change<E: AuditEntity>(entity: E, item: &Value) -> Option<AuditChange> {
    let object = item.as_object()?;
    let field = entity.audit_field(object.get("field")?.as_str()?)?;
    let u16_member = |name: &str| -> Option<u16> {
        object
            .get(name)?
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
    };
    match field.kind {
        AuditFieldKind::NameOnly => Some(AuditChange::name_only(field.name)),
        AuditFieldKind::CardOrder => Some(AuditChange::card_order(BoardColumnId::new(u16_member(
            "column",
        )?))),
        AuditFieldKind::BoardColumn => Some(AuditChange::board_column(
            BoardId::new(u16_member("board")?),
            BoardColumnId::new(u16_member("before")?),
            BoardColumnId::new(u16_member("after")?),
        )),
        AuditFieldKind::WipLimit => {
            let limit = |name: &str| -> Option<Option<WipLimit>> {
                let member = object.get(name)?;
                if member.is_null() {
                    return Some(None);
                }
                let number = u16::try_from(member.as_u64()?).ok()?;
                WipLimit::new(number).ok().map(Some)
            };
            Some(AuditChange::wip_limit(
                TagId::new(u16_member("tag")?),
                limit("before")?,
                limit("after")?,
            ))
        }
        kind => Some(AuditChange::values(
            field.name,
            value(kind, object.get("before")?)?,
            value(kind, object.get("after")?)?,
        )),
    }
}

/// A stored value of a field of `kind`; `null` is an absent value.
fn value(kind: AuditFieldKind, value: &Value) -> Option<AuditValue> {
    if value.is_null() {
        return Some(AuditValue::Absent);
    }
    let id = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    Some(match kind {
        AuditFieldKind::Bool => AuditValue::Bool(value.as_bool()?),
        AuditFieldKind::Id => AuditValue::Id(id(value)?),
        AuditFieldKind::Ids => AuditValue::Ids(
            value
                .as_array()?
                .iter()
                .map(id)
                .collect::<Option<Vec<u32>>>()?,
        ),
        AuditFieldKind::Text => AuditValue::Text(value.as_str()?.to_owned()),
        AuditFieldKind::Literal(literals) => {
            let text = value.as_str()?;
            AuditValue::Literal(literals.iter().copied().find(|l| *l == text)?)
        }
        AuditFieldKind::Date => AuditValue::Date(UtcDate::parse(value.as_str()?)?),
        AuditFieldKind::DateTime => AuditValue::DateTime(UtcDateTime::parse(value.as_str()?)?),
        AuditFieldKind::DateTimeMs => {
            AuditValue::DateTimeMs(UtcDateTimeMs::parse(value.as_str()?).ok()?)
        }
        AuditFieldKind::Color => AuditValue::Color(Color::new(value.as_str()?).ok()?),
        AuditFieldKind::NameOnly
        | AuditFieldKind::CardOrder
        | AuditFieldKind::BoardColumn
        | AuditFieldKind::WipLimit => {
            return None;
        }
    })
}

#[cfg(test)]
mod tests {
    use planner_domain::enums::{PlatformAuditEntity, ProjectAuditEntity};

    use super::*;

    fn ms(text: &str) -> UtcDateTimeMs {
        UtcDateTimeMs::parse(text).expect("test date-time")
    }

    #[test]
    fn every_change_kind_round_trips() {
        let changes = vec![
            AuditChange::values(
                "title",
                AuditValue::Text("Old \"one\"".to_owned()),
                AuditValue::Text("New".to_owned()),
            ),
            AuditChange::name_only("desc"),
            AuditChange::values("parent", AuditValue::Absent, AuditValue::Id(7)),
            AuditChange::values(
                "planstart",
                AuditValue::Date(UtcDate::parse("2026-12-07").expect("date")),
                AuditValue::Absent,
            ),
            AuditChange::values(
                "closeddt",
                AuditValue::Absent,
                AuditValue::DateTimeMs(ms("2026-12-07T10:15:30.120Z")),
            ),
            AuditChange::values("tags", AuditValue::Ids(vec![1, 3]), AuditValue::Ids(vec![])),
            AuditChange::board_column(
                BoardId::new(2),
                BoardColumnId::new(5),
                BoardColumnId::new(6),
            ),
        ];
        let json = to_json(&changes);
        assert!(is_valid_json(&json));
        let back = from_json("audit_log", ProjectAuditEntity::WorkItem, &json).expect("read");
        assert_eq!(back, changes);
    }

    #[test]
    fn the_api_form_of_each_kind_is_written() {
        let json = to_json(&[
            AuditChange::name_only("desc"),
            AuditChange::card_order(BoardColumnId::new(4)),
            AuditChange::values(
                "color",
                AuditValue::Absent,
                AuditValue::Color(Color::new("#1e90ff").expect("colour")),
            ),
        ]);
        let value: Value = serde_json::from_str(&json).expect("json");
        assert_eq!(
            value,
            serde_json::json!([
                {"field": "desc"},
                {"field": "card_order", "column": 4},
                {"field": "color", "before": null, "after": "#1E90FF"},
            ])
        );
    }

    #[test]
    fn literals_and_booleans_of_central_entities_round_trip() {
        let changes = vec![
            AuditChange::values("admin", AuditValue::Bool(false), AuditValue::Bool(true)),
            AuditChange::values(
                "state",
                AuditValue::Literal("active"),
                AuditValue::Literal("deactivated"),
            ),
        ];
        let json = to_json(&changes);
        assert_eq!(
            from_json("audit_log", PlatformAuditEntity::User, &json).expect("read"),
            changes
        );
    }

    #[test]
    fn a_change_that_does_not_fit_its_entity_is_corrupt() {
        for text in [
            "not json",
            "{}",
            r#"[{"field": "nope"}]"#,
            r#"[{"field": "title", "before": 1, "after": 2}]"#,
            r#"[{"field": "state", "before": "planned", "after": "gone"}]"#,
        ] {
            assert!(
                matches!(
                    from_json("audit_log", ProjectAuditEntity::Sprint, text),
                    Err(DataError::Other(_))
                ),
                "{text}"
            );
        }
    }
}
