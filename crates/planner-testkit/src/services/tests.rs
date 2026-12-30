//! Tests of the contract fakes: scripted results returned, calls recorded.

use std::sync::Arc;

use crate::clock::now;
use planner_business_contracts::caller::Caller;
use planner_business_contracts::dto::{
    FilterInput, IssuedToken, NewTagInput, PageInput, PlanningListInput, RefreshInput,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind};
use planner_business_contracts::services::authentication::IAuthenticationService;
use planner_business_contracts::services::maintenance::IMaintenanceService;
use planner_business_contracts::services::registry::IServices;
use planner_business_contracts::services::tags::ITagService;
use planner_business_contracts::services::views::IViewService;
use planner_business_contracts::services::work_items::IWorkItemService;
use planner_domain::enums::TokenKind;
use planner_domain::ids::UserId;
use planner_domain::values::{CliDeviceId, SessionIdHash};

use super::*;

fn caller(user: u32) -> Caller {
    Caller::session(
        UserId::new(user).expect("a MEDIUMINT id"),
        SessionIdHash::new([7; 32]),
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(ErrorKind::NotFound, Code::NotFound, "Not found.")
}

fn list() -> PlanningListInput {
    PlanningListInput {
        filter: FilterInput {
            pairs: vec![("type".to_owned(), "scoped".to_owned())],
        },
        page: PageInput {
            limit: Some("20".to_owned()),
            offset: Some("40".to_owned()),
            page: None,
            order: Some("desc".to_owned()),
        },
    }
}

const fn assert_send_sync<T: Send + Sync + 'static>() {}
fn assert_send<T: Send>(value: T) -> T {
    value
}

#[test]
fn every_fake_is_send_sync() {
    assert_send_sync::<FakeServices>();
    assert_send_sync::<FakeAccessService>();
    assert_send_sync::<FakeAuditService>();
    assert_send_sync::<FakeAuthenticationService>();
    assert_send_sync::<FakeBoardService>();
    assert_send_sync::<FakeCommentService>();
    assert_send_sync::<FakeIdentityService>();
    assert_send_sync::<FakeMaintenanceService>();
    assert_send_sync::<FakeProjectService>();
    assert_send_sync::<FakeReleaseService>();
    assert_send_sync::<FakeSprintService>();
    assert_send_sync::<FakeTagService>();
    assert_send_sync::<FakeViewService>();
    assert_send_sync::<FakeWorkItemService>();
}

#[tokio::test]
async fn queued_results_are_returned_in_order_then_the_default() {
    let tags = FakeTagService::new();
    tags.delete_tag.push_ok(());
    tags.delete_tag.push_err(not_found());
    tags.delete_tag.set_default(Ok(()));
    assert_eq!(tags.delete_tag.queued(), 2);

    let who = caller(1);
    assert_eq!(tags.delete_tag(&who, "acme", "1").await, Ok(()));
    assert_eq!(tags.delete_tag(&who, "acme", "2").await, Err(not_found()));
    assert_eq!(tags.delete_tag(&who, "acme", "3").await, Ok(()));
    assert_eq!(tags.delete_tag(&who, "acme", "4").await, Ok(()));
    assert_eq!(tags.delete_tag.queued(), 0);
}

#[tokio::test]
async fn calls_record_their_owned_inputs_and_the_method_order() {
    let tags = FakeTagService::new();
    tags.list_tags.set_default_with(|| Err(not_found()));
    tags.create_tag.push_err(not_found());

    let input = NewTagInput::default();
    let _ = tags.list_tags(&caller(1), "acme", &list()).await;
    let _ = tags.create_tag(&caller(2), "beta", &input).await;
    let _ = tags.list_tags(&caller(3), "gamma", &list()).await;

    assert_eq!(
        tags.list_tags.calls(),
        vec![
            (caller(1), "acme".to_owned(), list()),
            (caller(3), "gamma".to_owned(), list()),
        ]
    );
    assert_eq!(
        tags.create_tag.calls(),
        vec![(caller(2), "beta".to_owned(), input)]
    );
    assert_eq!(tags.create_tag.call_count(), 1);
    assert_eq!(tags.calls(), vec!["list_tags", "create_tag", "list_tags"]);
    assert_eq!(tags.list_tags.name(), "list_tags");
}

#[tokio::test]
async fn optional_text_inputs_are_recorded_owned() {
    let auth = FakeAuthenticationService::new();
    auth.authenticate_token.push_ok(caller(9));

    let result = auth.authenticate_token(Some("plnr_x"), None).await;

    assert_eq!(result, Ok(caller(9)));
    assert_eq!(
        auth.authenticate_token.calls(),
        vec![(Some("plnr_x".to_owned()), None)]
    );
}

#[tokio::test]
async fn a_default_built_for_each_call() {
    let auth = FakeAuthenticationService::new();
    auth.refresh.set_default_with(|| {
        Ok(IssuedToken {
            access_token: format!("plnr_at_{}", "a".repeat(43)),
            refresh_token: Some(format!("plnr_rt_{}", "b".repeat(43))),
            kind: TokenKind::Login,
            access_expiresdt: now(),
            expiresdt: now(),
            expires_in: 28_800,
            deviceid: CliDeviceId::new("AbCdEfGhIjKlMnOpQrStUv01").expect("a device id"),
        })
    });

    let first = auth.refresh(&RefreshInput::default()).await;
    let second = auth.refresh(&RefreshInput::default()).await;

    assert!(first.is_ok() && second.is_ok());
    assert_eq!(auth.refresh.call_count(), 2);

    auth.refresh.clear_default();
    auth.refresh.push_err(not_found());
    assert!(auth.refresh(&RefreshInput::default()).await.is_err());
}

#[tokio::test]
#[should_panic(expected = "FakeWorkItemService::close_work_item called with no scripted result")]
async fn an_unscripted_call_panics_naming_the_method() {
    let work_items = FakeWorkItemService::new();
    let _ = work_items.close_work_item(&caller(1), "acme", 1).await;
}

#[tokio::test]
async fn an_unscripted_call_is_recorded_before_it_panics() {
    let services = Arc::new(FakeServices::new());
    let task = {
        let services = Arc::clone(&services);
        tokio::spawn(async move {
            let _ = services
                .work_items()
                .close_work_item(&caller(1), "acme", 5)
                .await;
        })
    };
    assert!(task.await.is_err_and(|e| e.is_panic()));
    assert_eq!(
        services.work_items().close_work_item.calls(),
        vec![(caller(1), "acme".to_owned(), 5)]
    );
}

#[tokio::test]
async fn the_registry_reaches_each_fake_and_its_futures_are_send() {
    let services = Arc::new(FakeServices::new());
    services.maintenance().readiness.push_ok(true);
    services.views().tag_options.push_err(not_found());

    let ready = tokio::spawn({
        let services = Arc::clone(&services);
        async move { services.maintenance().readiness().await }
    });
    assert_eq!(ready.await.expect("no panic"), Ok(true));

    let who = caller(1);
    let options = assert_send(services.views().tag_options(&who, "acme")).await;
    assert_eq!(options, Err(not_found()));
    assert_eq!(services.views().calls(), vec!["tag_options"]);
    assert_eq!(services.maintenance().calls(), vec!["readiness"]);
}

#[tokio::test]
async fn instance_guard_lost_waits_for_the_loss_unless_scripted() {
    let services = Arc::new(FakeServices::new());

    let waiting = tokio::spawn({
        let services = Arc::clone(&services);
        async move { services.maintenance().instance_guard_lost().await }
    });
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert!(!waiting.is_finished());

    let lost = BusinessError::new(ErrorKind::Internal, Code::Internal, "Lock lost.");
    services.maintenance().lose_instance_guard(lost.clone());
    let result = waiting.await.expect("no panic");
    assert_eq!(result.map(|never| match never {}), Err(lost.clone()));

    // Already lost: a later call completes at once.
    let again = services.maintenance().instance_guard_lost().await;
    assert_eq!(again.map(|never| match never {}), Err(lost));

    // Scripted: completes at once with the scripted error.
    let maintenance = FakeMaintenanceService::new();
    maintenance.instance_guard_lost.push_err(not_found());
    let scripted = maintenance.instance_guard_lost().await;
    assert_eq!(scripted.map(|never| match never {}), Err(not_found()));
    assert_eq!(services.maintenance().instance_guard_lost.call_count(), 2);
}
