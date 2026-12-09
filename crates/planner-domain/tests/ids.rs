//! Unit tests of the typed identifiers (testing.md T1; domain-model.md Primitive and identifier
//! types; database-schema.md D2).

use planner_domain::ids::{
    AuditEntryId, BoardColumnId, BoardId, CommentId, IdOutOfRange, MEDIUMINT_UNSIGNED_MAX,
    ProjectId, ProjectRoleId, ReleaseId, SprintId, TagId, TokenId, UserId, WorkItemId,
};

#[test]
fn d2_mediumint_max_is_16_777_215() {
    assert_eq!(MEDIUMINT_UNSIGNED_MAX, 16_777_215);
    assert_eq!(MEDIUMINT_UNSIGNED_MAX, (1 << 24) - 1);
}

#[test]
fn d2_smallint_ids_accept_the_whole_u16_range() {
    for value in [0, 1, u16::MAX] {
        assert_eq!(ProjectId::new(value).get(), value);
        assert_eq!(SprintId::new(value).get(), value);
        assert_eq!(ReleaseId::new(value).get(), value);
        assert_eq!(BoardId::new(value).get(), value);
        assert_eq!(BoardColumnId::new(value).get(), value);
        assert_eq!(TagId::new(value).get(), value);
    }
}

#[test]
fn d2_int_ids_accept_the_whole_u32_range() {
    for value in [0, 1, MEDIUMINT_UNSIGNED_MAX + 1, u32::MAX] {
        assert_eq!(CommentId::new(value).get(), value);
        // AuditEntryId serves both logs; the central MEDIUMINT range is the data layer's (LA19).
        assert_eq!(AuditEntryId::new(value).get(), value);
    }
}

/// Valid, boundary and refused values of one `MEDIUMINT` id constructor.
fn check_mediumint<T: std::fmt::Debug>(
    name: &str,
    new: impl Fn(u32) -> Result<T, IdOutOfRange>,
    get: impl Fn(&T) -> u32,
) {
    for value in [0, 1, MEDIUMINT_UNSIGNED_MAX - 1, MEDIUMINT_UNSIGNED_MAX] {
        let id = new(value).unwrap_or_else(|e| panic!("{name} {value} refused: {e}"));
        assert_eq!(get(&id), value);
    }
    for value in [MEDIUMINT_UNSIGNED_MAX + 1, u32::MAX] {
        let err = new(value).expect_err("above MEDIUMINT UNSIGNED must be refused");
        assert_eq!(err.id_type(), name);
        assert_eq!(err.value(), value);
        assert_eq!(
            err.to_string(),
            format!("{name} {value} exceeds 16777215 (database-schema.md D2)")
        );
    }
}

#[test]
fn d2_mediumint_ids_accept_0_to_16_777_215_and_refuse_above() {
    check_mediumint("UserId", UserId::new, |id| id.get());
    check_mediumint("ProjectRoleId", ProjectRoleId::new, |id| id.get());
    check_mediumint("TokenId", TokenId::new, |id| id.get());
    check_mediumint("WorkItemId", WorkItemId::new, |id| id.get());
}

#[test]
fn d2_ids_compare_by_value() {
    assert!(TagId::new(1) < TagId::new(2));
    assert_eq!(WorkItemId::new(7), WorkItemId::new(7));
    assert!(UserId::new(3).unwrap() > UserId::new(2).unwrap());
}
