//! What a request did: what it asked the business layer, or how it was refused.
//!
//! Each request has its own fakes. The method of the operation always **refuses** first, so the
//! handler stops there: whatever else was asked was asked before the operation, and the refusal
//! must come back unchanged. The cases marked `answered` are sent again with the operation
//! accepted, to compare the answer.

use planner_business_contracts::caller::Caller;
use planner_business_contracts::error::{BusinessError, Code, ErrorKind, FieldCode, FieldError};
use planner_business_contracts::services::registry::IServices;
use planner_testkit::services::FakeServices;
use std::fmt::Debug;

use crate::cases::{Case, Refusal, Sent};
use crate::common::World;
use crate::differences::Aspect;
use crate::harness::{App, Req, Resp, script_all};
use crate::operations::Operation;

/// What one application did with a case, in the words of the failure messages.
#[derive(Debug)]
pub struct Outcome {
    before: String,
    operation: String,
    answer: String,
}

impl Outcome {
    /// What it did in `aspect`.
    pub fn of(&self, aspect: Aspect) -> &str {
        match aspect {
            Aspect::Before => &self.before,
            Aspect::Operation => &self.operation,
            Aspect::Answer => &self.answer,
        }
    }
}

/// The outcome of `case` on the WEBSITE.
pub async fn website_outcome(world: &World, operation: &Operation, case: &Case) -> Outcome {
    let request = || {
        let sent = &case.website;
        let request = Req::new(sent.method.parse().expect("method"), &sent.address);
        match (sent.method, &sent.body) {
            ("GET", _) => request.session(),
            ("DELETE", _) => request.web_write(),
            // htmx sends a form with every other write, an empty one too.
            (_, body) => request.web_write().form(body.clone().unwrap_or_default()),
        }
    };
    outcome(world, operation.website, case, request, website_refusal).await
}

/// The outcome of `case` on the WEB API.
pub async fn web_api_outcome(world: &World, operation: &Operation, case: &Case) -> Outcome {
    let request = || {
        let sent = &case.web_api;
        let request = Req::new(sent.method.parse().expect("method"), &sent.address).bearer();
        match &sent.body {
            Some(body) => request.json(body.clone()),
            None => request,
        }
    };
    outcome(world, operation.web_api, case, request, web_api_refusal).await
}

/// Sends `request` with the business method `asked` refused, then, for an answered case, with it
/// accepted; `refusal` reads the refusal of a response.
async fn outcome(
    world: &World,
    asked: &str,
    case: &Case,
    request: impl Fn() -> Req,
    refusal: impl Fn(&Resp) -> String,
) -> Outcome {
    let app = App::bare();
    script_all(&app.services, world);
    refuse(&app.services, asked, &business_refusal(case.refusal));
    let response = app.send(request()).await;
    let (of_operation, before): (Vec<_>, Vec<_>) = recorded(&app.services)
        .into_iter()
        .partition(|(method, _)| *method == asked);

    let answered = if response.status.is_success() || response.status.is_redirection() {
        format!("answers {}", response.status.as_u16())
    } else {
        refusal(&response)
    };
    let operation = if of_operation.is_empty() {
        format!("never asks business; {answered}")
    } else {
        let inputs: Vec<String> = of_operation.into_iter().map(|(_, input)| input).collect();
        format!("asks business ({}); {answered}", inputs.join(") and ("))
    };
    let before = if before.is_empty() {
        "nothing".to_owned()
    } else {
        let calls: Vec<String> = before
            .into_iter()
            .map(|(method, input)| format!("{method}({input})"))
            .collect();
        calls.join(", ")
    };
    let answer = if case.answered {
        let app = App::bare();
        script_all(&app.services, world);
        accepted(&case.website, &app.send(request()).await, refusal)
    } else {
        "not compared".to_owned()
    };
    Outcome {
        before,
        operation,
        answer,
    }
}

/// The answer to an accepted operation: whether it succeeded, and whether it shows another page
/// than the one asked for. The bodies are the matter of each application.
fn accepted(sent: &Sent, response: &Resp, refusal: impl Fn(&Resp) -> String) -> String {
    let page = |address: &str| {
        address
            .split(['?', '&'])
            .find_map(|pair| pair.strip_prefix("page="))
            .unwrap_or("1")
            .to_owned()
    };
    if response.status.is_redirection() {
        let shown = page(response.header("location").expect("Location"));
        if shown != page(&sent.address) {
            return format!("shows page {shown} instead");
        }
    } else if !response.status.is_success() {
        return refusal(response);
    }
    "succeeds".to_owned()
}

/// The refusal of the business layer in a case.
fn business_refusal(refusal: Refusal) -> BusinessError {
    match refusal {
        Refusal::Fields => BusinessError::validation(
            "One or more fields are invalid.",
            vec![
                FieldError::new("title", FieldCode::Required, "FR-WI-003"),
                FieldError::new("parent", FieldCode::Malformed, "FR-WI-015"),
            ],
        ),
        Refusal::Permission => BusinessError::new(
            ErrorKind::Forbidden,
            Code::Forbidden,
            "The operation was refused.",
        )
        .with_requirement("FR-ACC-024"),
        Refusal::NoPhoto => BusinessError::new(ErrorKind::NotFound, Code::IdnNoPhoto, "No photo.")
            .with_requirement("FR-IDN-032"),
    }
}

/// One refusal, written the same way for both applications.
fn refusal_text(
    status: u16,
    code: Option<&str>,
    requirement: Option<&str>,
    fields: &[String],
) -> String {
    let mut text = format!("refused {status} {}", code.unwrap_or("without a code"));
    if let Some(requirement) = requirement {
        text = format!("{text} ({requirement})");
    }
    if !fields.is_empty() {
        text = format!("{text} [{}]", fields.join(", "));
    }
    text
}

/// The refusal of a problem document.
pub fn web_api_refusal(response: &Resp) -> String {
    let problem = response.problem();
    let fields: Vec<String> = problem["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|field| {
            let member = |name: &str| field[name].as_str().unwrap_or_default().to_owned();
            format!(
                "{} {} {}",
                member("field"),
                member("code"),
                member("requirement")
            )
        })
        .collect();
    refusal_text(
        response.status.as_u16(),
        problem["code"].as_str(),
        problem["requirement"].as_str(),
        &fields,
    )
}

/// The refusal that `fragments/error.html` carries in its `data-` attributes.
pub fn website_refusal(response: &Resp) -> String {
    let tags: Vec<&str> = response.text().split('<').collect();
    let attribute = |tag: &str, name: &str| {
        tag.split_once(&format!(" {name}=\""))
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(value, _)| value.to_owned())
    };
    let alert = tags
        .iter()
        .find(|tag| tag.contains("data-status="))
        .copied()
        .unwrap_or_default();
    let fields: Vec<String> = tags
        .iter()
        .filter(|tag| tag.starts_with("li data-field="))
        .map(|tag| {
            ["data-field", "data-code", "data-requirement"]
                .map(|name| attribute(tag, name).unwrap_or_default())
                .join(" ")
        })
        .collect();
    refusal_text(
        response.status.as_u16(),
        attribute(alert, "data-code").as_deref(),
        attribute(alert, "data-requirement").as_deref(),
        &fields,
    )
}

/// The arguments of a recorded call without its `Caller`, which is a session on the WEBSITE and a
/// token on the WEB API.
trait Arguments {
    fn without_caller(&self) -> String;
}

macro_rules! arguments {
    ($($name:ident)*) => {
        impl<$($name: Debug),*> Arguments for (Caller, $($name,)*) {
            #[allow(non_snake_case, reason = "each value is named as its type")]
            fn without_caller(&self) -> String {
                let (_, $($name,)*) = self;
                let arguments: Vec<String> = vec![$(format!("{:?}", $name)),*];
                arguments.join(", ")
            }
        }
    };
}
arguments!();
arguments!(A);
arguments!(A B);
arguments!(A B C);
arguments!(A B C D);
arguments!(A B C D E);

/// The business methods the shared routes reach, by unit. A call of a method that is not here
/// fails the test, which then says to add it.
macro_rules! business {
    ($($unit:ident: $($method:ident)*;)*) => {
        /// Every recorded call: `unit.method` and its input.
        fn recorded(services: &FakeServices) -> Vec<(&'static str, String)> {
            let mut calls = Vec::new();
            $({
                let unit = services.$unit();
                let before = calls.len();
                $(calls.extend(unit.$method.calls().iter().map(|arguments| (
                    concat!(stringify!($unit), ".", stringify!($method)),
                    arguments.without_caller(),
                )));)*
                assert_eq!(
                    calls.len() - before,
                    unit.calls().len(),
                    "add the method to `business!` in tests/parity/outcome.rs: {:?}",
                    unit.calls()
                );
            })*
            let sign_in = services.authentication().calls();
            assert!(
                sign_in.iter().all(|method| method.starts_with("authenticate_")),
                "no operation of the Authentication unit is offered by both: {sign_in:?}"
            );
            calls
        }

        /// Makes the business method `asked` refuse with `error`.
        fn refuse(services: &FakeServices, asked: &str, error: &BusinessError) {
            $($(if asked == concat!(stringify!($unit), ".", stringify!($method)) {
                let error = error.clone();
                services.$unit().$method.set_default_with(move || Err(error.clone()));
                return;
            })*)*
            panic!("`{asked}` is not in `business!` (tests/parity/outcome.rs)");
        }
    };
}

business! {
    projects: list_projects project_switcher project_context get_settings update_settings;
    access: list_members add_member update_member remove_member search_project_users;
    identity: user_card user_photo;
    work_items: list_work_items list_work_item_rows get_work_item work_item_page
        work_item_activity create_work_item update_work_item bulk_update_work_items delete_work_item
        close_work_item reopen_work_item apply_tag remove_tag add_blocking remove_blocking;
    comments: list_comments create_comment get_comment update_comment delete_comment;
    tags: list_tags create_tag get_tag update_tag delete_tag;
    sprints: list_sprints create_sprint get_sprint update_sprint delete_sprint activate_sprint
        close_sprint;
    releases: list_releases create_release get_release update_release delete_release
        release_release;
    boards: list_boards create_board get_board column_cards update_board delete_board move_card
        reorder_column set_wip_limit add_column remove_column place_column;
    views: gantt;
    audit: project_audit;
}
