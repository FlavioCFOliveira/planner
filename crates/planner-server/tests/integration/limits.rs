//! The lists and the limits that the clients show in their help (`planner_api_types::limits`;
//! layered-architecture.md LA36) are those that the business layer applies.

use planner_api_types::limits;
use planner_business::internal::filter;
use planner_business::internal::input::{card_page_request, page_request};
use planner_business::internal::outputs::NAMELESS_PREFIX;
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    CardPageInput, DEFAULT_CARD_LIMIT, DEFAULT_PAGE_LIMIT, FilterField, FilterInput, FilterMode,
    FilterOp, FilterView, MAX_BULK_ITEMS, MAX_PAGE_LIMIT, MAX_PHOTO_BYTES, MIN_SEARCH_CHARS,
    PAGE_SIZES, PageInput, SpecialValue, USER_SEARCH_RESULTS,
};
use planner_domain::entities::{LOGIN_CODE_LIFETIME, MAX_TAG_COLUMNS, REFRESH_LIFETIME};
use planner_domain::enums::{
    AuditAction, CommentKind, ReleaseState, Role, SprintState, TagType, WorkItemKind,
};
use planner_domain::ids::UserId;
use planner_domain::time::UtcDate;
use planner_domain::values::{
    CliDeviceId, Credential, SessionIdHash, TagName, TagValue, Title, WipLimit,
};
use planner_web::templates::filters::user_name;

#[test]
fn the_limits_shown_by_the_clients_are_those_applied() {
    assert_eq!(limits::PAGE_LIMIT_DEFAULT, DEFAULT_PAGE_LIMIT);
    assert_eq!(limits::PAGE_LIMIT_MAX, MAX_PAGE_LIMIT);
    assert_eq!(limits::CARD_LIMIT_DEFAULT, DEFAULT_CARD_LIMIT);
    assert_eq!(limits::DATE_FIRST, UtcDate::MIN.format());
    assert_eq!(limits::DATE_LAST, UtcDate::MAX.format());
    assert_eq!(limits::WIP_LIMIT_MAX, WipLimit::MAX);
    assert_eq!(limits::DEVICE_ID_LEN, CliDeviceId::LEN);
    assert_eq!(limits::CREDENTIAL_BODY_LEN, Credential::BODY_LEN);
    assert_eq!(limits::BOARD_TAG_COLUMNS_MAX, MAX_TAG_COLUMNS);
    assert_eq!(limits::TITLE_MAX, Title::MAX);
    assert_eq!(limits::TAG_TEXT_MAX, TagName::MAX);
    assert_eq!(limits::TAG_TEXT_MAX, TagValue::MAX);
    assert_eq!(limits::SEARCH_TERM_MIN, MIN_SEARCH_CHARS);
    assert_eq!(limits::BULK_ITEMS_MAX, MAX_BULK_ITEMS);
    assert_eq!(limits::FILTER_TOKENS_MAX, filter::MAX_TOKENS);
    assert_eq!(limits::FILTER_VALUES_MAX, filter::MAX_VALUES);
    assert_eq!(
        i64::from(limits::LOGIN_MINUTES),
        LOGIN_CODE_LIFETIME.whole_minutes()
    );
    assert_eq!(limits::USER_SEARCH_RESULTS, USER_SEARCH_RESULTS);
    assert_eq!(
        i64::from(limits::REFRESH_DAYS),
        REFRESH_LIFETIME.whole_days()
    );
    assert_eq!(limits::PHOTO_MIB << 20, MAX_PHOTO_BYTES);
}

/// FR-PLT-024, FR-PLT-033, FR-PLT-039: the defaults, and the page sizes that the WEBSITE offers, are
/// limits that every list accepts.
#[test]
fn the_default_limits_and_the_page_sizes_offered_are_accepted() {
    assert_eq!((DEFAULT_PAGE_LIMIT, DEFAULT_CARD_LIMIT), (100, 50));
    assert_eq!(MAX_PAGE_LIMIT, 1_000);
    assert_eq!(PAGE_SIZES, [50, 100, 500, 1_000]);
    assert!(PAGE_SIZES.contains(&DEFAULT_PAGE_LIMIT));
    let limit = |limit: Option<u16>| {
        page_request(&PageInput {
            limit: limit.map(|limit| limit.to_string()),
            ..PageInput::default()
        })
        .map(|asked| asked.limit)
    };
    assert_eq!(limit(None), Ok(DEFAULT_PAGE_LIMIT));
    for size in PAGE_SIZES {
        assert_eq!(limit(Some(size)), Ok(size));
    }
    let cards = card_page_request(&CardPageInput::default()).expect("the default");
    assert_eq!(cards.limit, DEFAULT_CARD_LIMIT);
}

/// The special values that a client shows for a field and an operator are those that the business
/// layer accepts there, in its order, and no field is left out (FR-VIEW-039, FR-VIEW-042).
#[test]
fn the_special_values_shown_by_the_clients_are_those_accepted() {
    let caller = Caller::session(UserId::new(1).expect("id"), SessionIdHash::new([0; 32]));
    let mut shown = 0;
    for field in FilterField::ALL {
        for op in [FilterOp::Is, FilterOp::IsNot, FilterOp::IsOneOf] {
            let accepted: Vec<&str> = SpecialValue::ALL
                .iter()
                .map(|value| value.as_str())
                .filter(|value| {
                    let input = FilterInput {
                        pairs: vec![(op.key(field), (*value).to_owned())],
                    };
                    filter::parse(&input, FilterView::List, FilterMode::Request, &caller).is_ok()
                })
                .collect();
            let listed = limits::filter_special_values(field.as_str(), op.as_param());
            assert_eq!(listed, accepted, "{}", op.key(field));
            shown += usize::from(!listed.is_empty());
        }
    }
    assert_eq!(
        shown,
        limits::FILTER_SPECIAL_VALUES.len(),
        "an entry of no field"
    );
    assert_eq!(limits::FILTER_NO_ASSIGNEE, SpecialValue::None.as_str());
}

/// FR-IDN-030: a user without a name is shown by the text by which users are ordered and matched.
#[test]
fn a_user_without_a_name_is_shown_as_it_is_ordered() {
    assert_eq!(
        user_name(None, 7).to_string(),
        format!("{NAMELESS_PREFIX}7")
    );
    assert_eq!(user_name(Some("Ana"), 7).to_string(), "Ana");
}

#[test]
fn the_lists_shown_by_the_clients_are_those_of_the_domain() {
    assert_eq!(
        limits::WORK_ITEM_KINDS,
        WorkItemKind::ALL.map(WorkItemKind::as_str)
    );
    assert_eq!(
        limits::COMMENT_KINDS,
        CommentKind::ALL.map(CommentKind::as_str)
    );
    assert_eq!(limits::ROLES, Role::ALL.map(Role::as_str));
    assert_eq!(
        limits::AUDIT_ACTIONS,
        AuditAction::ALL.map(AuditAction::as_str)
    );
    assert_eq!(limits::TAG_TYPES, TagType::ALL.map(TagType::as_str));
    assert_eq!(
        limits::SPRINT_STATES,
        SprintState::ALL.map(SprintState::as_str)
    );
    assert_eq!(
        limits::RELEASE_STATES,
        ReleaseState::ALL.map(ReleaseState::as_str)
    );
}

/// Two lists that no enumeration of the domain holds. The other two, `CARD_SIDES` and
/// `COLUMN_ENDS`, are compared in `rules_tags_boards.rs`, by the operations that take them.
#[test]
fn the_orders_and_the_states_shown_by_the_clients_are_those_accepted() {
    let order = |order: &str| {
        page_request(&PageInput {
            order: Some(order.to_owned()),
            ..PageInput::default()
        })
    };
    let default = page_request(&PageInput::default())
        .expect("the default")
        .order;
    assert_eq!(order(limits::ORDERS[0]).expect("asc").order, default);
    assert_ne!(order(limits::ORDERS[1]).expect("desc").order, default);
    assert!(order("newest").is_err());

    let state = |state: &str| {
        filter::parse(
            &FilterInput {
                pairs: vec![("state".to_owned(), state.to_owned())],
            },
            FilterView::List,
            FilterMode::Request,
            &Caller::session(UserId::new(1).expect("id"), SessionIdHash::new([0; 32])),
        )
        .is_ok()
    };
    assert!(limits::WORK_ITEM_STATES.into_iter().all(state));
    assert!(!state("done"));
}
