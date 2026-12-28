//! The lists and the limits that the clients show in their help (`planner_api_types::limits`;
//! layered-architecture.md LA36) are those that the business layer applies.

use planner_api_types::limits;
use planner_business::internal::filter;
use planner_business::internal::input::page_request;
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    DEFAULT_PAGE_LIMIT, FilterInput, FilterMode, FilterView, MAX_BULK_ITEMS, MAX_PAGE_LIMIT,
    MIN_SEARCH_CHARS, PageInput,
};
use planner_domain::entities::{LOGIN_CODE_LIFETIME, MAX_TAG_COLUMNS};
use planner_domain::enums::{CommentKind, Role, WorkItemKind};
use planner_domain::ids::UserId;
use planner_domain::values::{SessionIdHash, TagName, TagValue, Title, WipLimit};

#[test]
fn the_limits_shown_by_the_clients_are_those_applied() {
    assert_eq!(limits::PAGE_LIMIT_DEFAULT, DEFAULT_PAGE_LIMIT);
    assert_eq!(limits::PAGE_LIMIT_MAX, MAX_PAGE_LIMIT);
    assert_eq!(limits::WIP_LIMIT_MAX, WipLimit::MAX);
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
