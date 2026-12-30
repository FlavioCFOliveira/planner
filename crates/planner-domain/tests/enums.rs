//! Unit tests of the closed enumerations and the `WorkItemKind` rules (testing.md T1;
//! domain-model.md Enumerations; BR-WI-014, BR-WI-016, FR-SPR-011, FR-REL-007).

use planner_domain::enums::{
    AuditAction, BoardColumnKind, CommentKind, ILiteralEnum, PlatformAuditEntity,
    ProjectAuditEntity, ProjectState, ReleaseState, Role, SprintState, TagType, TokenKind,
    UserState, WorkItemKind,
};
use planner_domain::ids::TagId;

/// Checks that `pairs` round-trip one-to-one, and that the upper-case, lower-case and
/// padded spellings of a literal are not accepted unless they are the literal itself.
fn round_trip<T: Copy + PartialEq + std::fmt::Debug>(
    pairs: &[(T, &str)],
    as_str: impl Fn(T) -> &'static str,
    from_literal: impl Fn(&str) -> Option<T>,
) {
    for &(variant, literal) in pairs {
        assert_eq!(as_str(variant), literal);
        assert_eq!(from_literal(literal), Some(variant), "{literal}");
        for other in [
            literal.to_uppercase(),
            literal.to_lowercase(),
            format!(" {literal}"),
            format!("{literal} "),
        ] {
            if other != literal {
                assert_eq!(from_literal(&other), None, "{other:?}");
            }
        }
    }
    let mut literals: Vec<&str> = pairs.iter().map(|&(_, l)| l).collect();
    literals.sort_unstable();
    literals.dedup();
    assert_eq!(literals.len(), pairs.len(), "literals are one-to-one");
    assert_eq!(from_literal(""), None);
    assert_eq!(from_literal("unknown"), None);
}

const KINDS: [(WorkItemKind, &str); 8] = [
    (WorkItemKind::Epic, "epic"),
    (WorkItemKind::Feature, "feature"),
    (WorkItemKind::UserStory, "userstory"),
    (WorkItemKind::Task, "task"),
    (WorkItemKind::Defect, "defect"),
    (WorkItemKind::Refactoring, "refactoring"),
    (WorkItemKind::Spike, "spike"),
    (WorkItemKind::Issue, "issue"),
];

#[test]
fn fr_wi_001_work_item_kind_literals_round_trip() {
    round_trip(&KINDS, WorkItemKind::as_str, WorkItemKind::from_literal);
    assert_eq!(WorkItemKind::from_literal("user_story"), None);
}

#[test]
fn br_cmt_001_comment_kind_literals_round_trip() {
    round_trip(
        &[
            (CommentKind::Hypothesis, "HYPOTHESIS"),
            (CommentKind::Test, "TEST"),
            (CommentKind::Finding, "FINDING"),
            (CommentKind::Decision, "DECISION"),
            (CommentKind::Progress, "PROGRESS"),
            (CommentKind::Update, "UPDATE"),
            (CommentKind::Note, "NOTE"),
            (CommentKind::Question, "QUESTION"),
            (CommentKind::FollowUp, "FOLLOW-UP"),
            (CommentKind::Blocker, "BLOCKER"),
            (CommentKind::Handoff, "HANDOFF"),
            (CommentKind::Assumption, "ASSUMPTION"),
            (CommentKind::Risk, "RISK"),
            (CommentKind::Review, "REVIEW"),
            (CommentKind::Debt, "DEBT"),
        ],
        CommentKind::as_str,
        CommentKind::from_literal,
    );
    assert_eq!(CommentKind::from_literal("FOLLOWUP"), None);
    assert_eq!(CommentKind::from_literal("FOLLOW_UP"), None);
}

#[test]
fn fr_spr_005_sprint_state_literals_round_trip() {
    round_trip(
        &[
            (SprintState::Planned, "planned"),
            (SprintState::Active, "active"),
            (SprintState::Closed, "closed"),
        ],
        SprintState::as_str,
        SprintState::from_literal,
    );
}

#[test]
fn br_rel_003_release_state_literals_round_trip() {
    round_trip(
        &[
            (ReleaseState::Unreleased, "unreleased"),
            (ReleaseState::Released, "released"),
        ],
        ReleaseState::as_str,
        ReleaseState::from_literal,
    );
}

#[test]
fn br_tag_004_tag_type_literals_round_trip() {
    round_trip(
        &[(TagType::Simple, "simple"), (TagType::Scoped, "scoped")],
        TagType::as_str,
        TagType::from_literal,
    );
}

/// The state of a user is that of its `is_deactivated`.
#[test]
fn user_state_literals_round_trip() {
    round_trip(
        &[
            (UserState::Active, "active"),
            (UserState::Deactivated, "deactivated"),
        ],
        UserState::as_str,
        UserState::from_literal,
    );
    assert!(UserState::Deactivated.is_deactivated());
    assert!(!UserState::Active.is_deactivated());
}

/// The trait gives the literals and the reading of the enumeration itself.
#[test]
fn a_literal_enum_is_read_generically() {
    fn check<T: ILiteralEnum + PartialEq + std::fmt::Debug>(all: &[T]) {
        let read: Vec<T> = T::LITERALS
            .iter()
            .filter_map(|literal| T::from_literal(literal))
            .collect();
        assert_eq!(read, all);
        assert_eq!(T::from_literal("unknown"), None);
    }
    check(&SprintState::ALL);
    check(&ReleaseState::ALL);
    check(&TagType::ALL);
    check(&UserState::ALL);
    check(&AuditAction::ALL);
    check(&Role::ALL);
}

#[test]
fn fr_acc_002_role_literals_round_trip() {
    round_trip(
        &[
            (Role::Owner, "owner"),
            (Role::Member, "member"),
            (Role::Viewer, "viewer"),
        ],
        Role::as_str,
        Role::from_literal,
    );
}

#[test]
fn fr_auth_062_token_kind_literals_round_trip() {
    round_trip(
        &[
            (TokenKind::Login, "login"),
            (TokenKind::SetupToken, "setup-token"),
        ],
        TokenKind::as_str,
        TokenKind::from_literal,
    );
    assert_eq!(TokenKind::from_literal("setup_token"), None);
    assert_eq!(TokenKind::from_literal("Login"), None);
}

#[test]
fn audit_action_literals_round_trip() {
    round_trip(
        &[
            (AuditAction::Create, "create"),
            (AuditAction::Modify, "modify"),
            (AuditAction::Delete, "delete"),
        ],
        AuditAction::as_str,
        AuditAction::from_literal,
    );
}

#[test]
fn fr_aud_009_fr_aud_015_project_audit_entity_literals_round_trip() {
    round_trip(
        &[
            (ProjectAuditEntity::WorkItem, "workitem"),
            (ProjectAuditEntity::Comment, "comment"),
            (ProjectAuditEntity::Tag, "tag"),
            (ProjectAuditEntity::Board, "board"),
            (ProjectAuditEntity::Sprint, "sprint"),
            (ProjectAuditEntity::Release, "release"),
            (ProjectAuditEntity::Project, "project"),
        ],
        ProjectAuditEntity::as_str,
        ProjectAuditEntity::from_literal,
    );
}

#[test]
fn fr_aud_007_platform_audit_entity_literals_round_trip() {
    round_trip(
        &[
            (PlatformAuditEntity::Project, "project"),
            (PlatformAuditEntity::User, "user"),
            (PlatformAuditEntity::Role, "role"),
            (PlatformAuditEntity::Token, "token"),
        ],
        PlatformAuditEntity::as_str,
        PlatformAuditEntity::from_literal,
    );
}

#[test]
fn project_state_literals_round_trip() {
    round_trip(
        &[
            (ProjectState::Provisioning, "provisioning"),
            (ProjectState::Active, "active"),
            (ProjectState::Deleting, "deleting"),
        ],
        ProjectState::as_str,
        ProjectState::from_literal,
    );
}

#[test]
fn fr_kbn_002_fr_kbn_003_board_column_kind_round_trips_with_tag_id() {
    let tag = TagId::new(9);
    for (kind, literal, tag_id) in [
        (BoardColumnKind::Open, "open", None),
        (BoardColumnKind::Tag(tag), "tag", Some(tag)),
        (BoardColumnKind::Closed, "closed", None),
    ] {
        assert_eq!(kind.as_str(), literal);
        assert_eq!(kind.tag_id(), tag_id);
        assert_eq!(BoardColumnKind::from_literal(literal, tag_id), Some(kind));
    }
}

#[test]
fn fr_kbn_002_board_column_kind_refuses_a_tag_id_mismatch() {
    let tag = Some(TagId::new(1));
    assert_eq!(BoardColumnKind::from_literal("open", tag), None);
    assert_eq!(BoardColumnKind::from_literal("closed", tag), None);
    assert_eq!(BoardColumnKind::from_literal("tag", None), None);
    assert_eq!(BoardColumnKind::from_literal("TAG", tag), None);
    assert_eq!(BoardColumnKind::from_literal("", None), None);
}

/// The table of BR-WI-014, written out independently of the implementation: (parent, child).
const BR_WI_014: [(WorkItemKind, WorkItemKind); 6] = [
    (WorkItemKind::Epic, WorkItemKind::Feature),
    (WorkItemKind::Feature, WorkItemKind::UserStory),
    (WorkItemKind::UserStory, WorkItemKind::Task),
    (WorkItemKind::Defect, WorkItemKind::Task),
    (WorkItemKind::Refactoring, WorkItemKind::Task),
    (WorkItemKind::Spike, WorkItemKind::Task),
];

#[test]
fn br_wi_014_may_have_parent_of_matches_the_table_for_all_64_pairs() {
    let mut checked = 0;
    for (child, _) in KINDS {
        for (parent, _) in KINDS {
            let expected = BR_WI_014.contains(&(parent, child));
            assert_eq!(
                child.may_have_parent_of(parent),
                expected,
                "child {child:?}, parent {parent:?}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 64);
}

/// FR-WI-016 (refusal content, 2026-12-08): the allowed parent kinds of each child, in
/// FR-WI-001 order, from the table of BR-WI-014; empty for the kinds of BR-WI-016.
#[test]
fn fr_wi_016_allowed_parent_kinds_follow_br_wi_014_in_fr_wi_001_order() {
    assert_eq!(
        WorkItemKind::ALL.to_vec(),
        KINDS.iter().map(|(kind, _)| *kind).collect::<Vec<_>>()
    );
    assert_eq!(
        WorkItemKind::Task.allowed_parent_kinds(),
        [
            WorkItemKind::UserStory,
            WorkItemKind::Defect,
            WorkItemKind::Refactoring,
            WorkItemKind::Spike
        ]
    );
    assert_eq!(
        WorkItemKind::Feature.allowed_parent_kinds(),
        [WorkItemKind::Epic]
    );
    assert_eq!(
        WorkItemKind::UserStory.allowed_parent_kinds(),
        [WorkItemKind::Feature]
    );
    for child in [
        WorkItemKind::Epic,
        WorkItemKind::Issue,
        WorkItemKind::Defect,
        WorkItemKind::Refactoring,
        WorkItemKind::Spike,
    ] {
        assert!(child.allowed_parent_kinds().is_empty(), "{child:?}");
    }
    for (child, _) in KINDS {
        let expected: Vec<WorkItemKind> = KINDS
            .iter()
            .map(|(parent, _)| *parent)
            .filter(|parent| BR_WI_014.contains(&(*parent, child)))
            .collect();
        assert_eq!(child.allowed_parent_kinds(), expected, "{child:?}");
    }
}

/// FR-VIEW-095, FR-VIEW-076: the parents that several kinds can share, and the children of a kind,
/// follow the table of BR-WI-014.
#[test]
fn br_wi_014_common_parents_and_children_follow_the_table() {
    use WorkItemKind::{Defect, Epic, Feature, Issue, Refactoring, Spike, Task, UserStory};
    let common = WorkItemKind::common_parent_kinds;
    assert_eq!(
        common(&[Task, Task]),
        [UserStory, Defect, Refactoring, Spike]
    );
    assert_eq!(common(&[Feature]), [Epic]);
    for kinds in [vec![Feature, UserStory], vec![Task, Epic], vec![Issue]] {
        assert!(common(&kinds).is_empty(), "{kinds:?}");
    }
    for (parent, _) in KINDS {
        let expected: Vec<WorkItemKind> = KINDS
            .iter()
            .map(|(child, _)| *child)
            .filter(|child| BR_WI_014.contains(&(parent, *child)))
            .collect();
        assert_eq!(parent.allowed_child_kinds(), expected, "{parent:?}");
    }
}

#[test]
fn br_wi_016_epic_issue_defect_refactoring_spike_never_have_a_parent() {
    for child in [
        WorkItemKind::Epic,
        WorkItemKind::Issue,
        WorkItemKind::Defect,
        WorkItemKind::Refactoring,
        WorkItemKind::Spike,
    ] {
        for (parent, _) in KINDS {
            assert!(
                !child.may_have_parent_of(parent),
                "{child:?} under {parent:?}"
            );
        }
    }
}

/// BR-WI-014, BR-WI-016: a kind may have a parent exactly when some kind may be its parent.
#[test]
fn br_wi_016_a_kind_may_have_a_parent_when_a_kind_may_be_it() {
    for kind in WorkItemKind::ALL {
        assert_eq!(
            kind.may_have_parent(),
            !kind.allowed_parent_kinds().is_empty(),
            "{kind:?}"
        );
    }
}

#[test]
fn br_wi_013_an_issue_is_never_a_parent_or_a_child() {
    for (other, _) in KINDS {
        assert!(
            !WorkItemKind::Issue.may_have_parent_of(other),
            "issue under {other:?}"
        );
        assert!(
            !other.may_have_parent_of(WorkItemKind::Issue),
            "{other:?} under issue"
        );
    }
}

#[test]
fn br_wi_015_no_kind_is_its_own_parent() {
    for (kind, _) in KINDS {
        assert!(!kind.may_have_parent_of(kind), "{kind:?}");
    }
}

#[test]
fn fr_spr_011_only_epic_and_feature_may_not_join_a_sprint() {
    for (kind, _) in KINDS {
        let expected = !matches!(kind, WorkItemKind::Epic | WorkItemKind::Feature);
        assert_eq!(kind.may_join_sprint(), expected, "{kind:?}");
    }
}

#[test]
fn fr_rel_007_only_issue_may_not_join_a_release() {
    for (kind, _) in KINDS {
        assert_eq!(
            kind.may_join_release(),
            kind != WorkItemKind::Issue,
            "{kind:?}"
        );
    }
}

/// FR-WI-009, FR-WI-016, BR-WI-014: the kinds that may block, and those that may be a parent.
#[test]
fn the_kinds_that_block_and_the_kinds_that_admit_a_child() {
    assert_eq!(WorkItemKind::blocking_kinds(), [WorkItemKind::Issue]);
    for kind in WorkItemKind::ALL {
        assert_eq!(
            WorkItemKind::blocking_kinds().contains(&kind),
            kind.may_block()
        );
        assert_eq!(
            WorkItemKind::parent_kinds().contains(&kind),
            WorkItemKind::ALL
                .iter()
                .any(|child| child.may_have_parent_of(kind)),
            "{kind:?}"
        );
    }
}
