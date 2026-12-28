//! How a request is sent through each application, and what it did: its answer, or its refusal
//! with the data it names, and the rows it changed.

use std::fmt::{self, Write as _};

use planner_web::templates::messages::error_message;
use serde_json::Value;

use crate::cases::{Body, Case, Request, Shown, Who, ids};
use crate::differences::Aspect;
use crate::projects::Projects;
use crate::rules_support::{Env, PROJECT, named};
use crate::support::{
    Method, NewUser, Response, SessionFixture, TestClient, TokenFixture, form_urlencoded,
};

/// The project of the WEB API; that of the WEBSITE is [`PROJECT`].
const OTHER_PROJECT: &str = "q";

/// Through which application a request goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Application {
    Website,
    WebApi,
}

impl Application {
    /// The project its requests are about.
    pub const fn project(self) -> &'static str {
        match self {
            Self::Website => PROJECT,
            Self::WebApi => OTHER_PROJECT,
        }
    }
}

/// A user who makes requests: with a session on the WEBSITE, with a token on the WEB API.
struct Actor {
    who: Who,
    session: SessionFixture,
    token: TokenFixture,
}

/// The users of the cases and the HTTP client.
pub struct Clients {
    http: TestClient,
    actors: Vec<Actor>,
}

/// What a request did.
#[derive(Debug, Default)]
pub struct Outcome {
    /// The code of the refusal; empty when it was accepted.
    pub code: String,
    /// Behaviour that is wrong whatever the other application does.
    pub defects: Vec<String>,
    result: String,
    named: String,
    /// The data that a problem document names.
    data: Vec<String>,
    /// The text of an alert.
    text: String,
    /// The outcome of a bulk edit that was not refused as a whole.
    bulk: Option<Bulk>,
}

/// The outcome of a bulk edit: how many Work Items were accepted, and those refused, in order.
#[derive(Debug, Default)]
struct Bulk {
    accepted: usize,
    refused: Vec<Refused>,
    failure: Option<Failure>,
}

/// The failure of the server that ended a bulk edit.
#[derive(Debug, Default)]
struct Failure {
    /// The Work Item at which it happened, with the error as its refusal.
    at: Refused,
    /// The `#id` of those after it.
    not_reached: Vec<String>,
}

/// A Work Item that a bulk edit refused.
#[derive(Debug, Default)]
struct Refused {
    id: String,
    /// On the WEB API: the code and the requirement.
    code: String,
    requirement: String,
    /// On the WEB API: the data named.
    data: Vec<String>,
    /// On the WEBSITE: the text of its line, after the Work Item.
    text: String,
}

impl Outcome {
    /// What it did in `aspect`.
    pub fn of(&self, aspect: Aspect) -> &str {
        match aspect {
            Aspect::Result | Aspect::Expected => &self.result,
            Aspect::DataNamed => &self.named,
        }
    }
}

impl fmt::Display for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.method, self.path)?;
        match &self.body {
            Body::None => Ok(()),
            Body::Json(json) => write!(f, "  {json}"),
            Body::Raw { form, json } => write!(f, "  form `{form}`, JSON `{json}`"),
        }
    }
}

/// The form that says the same as the JSON body `json`: a list is a repeated field with the name
/// of one of its values, but for the two lists of tags of a bulk edit; `null` is empty, or `none` in
/// a bulk edit, where an empty value is no change; `base` is a mark and its two members.
fn form_of(request: &Request, json: &Value) -> String {
    let nothing = if request.path == "/workitems/bulk" {
        "none"
    } else {
        ""
    };
    let text = |value: &Value| match value {
        Value::Null => nothing.to_owned(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let mut fields: Vec<(&str, String)> = Vec::new();
    for (name, value) in json.as_object().expect("a JSON object") {
        if name == "base" {
            fields.push(("base", "1".to_owned()));
            if let Some(name) = value.get("name") {
                fields.push(("base_name", text(name)));
            }
            let tags = value["tags"].as_array();
            fields.extend(
                tags.into_iter()
                    .flatten()
                    .map(|tag| ("base_tag", text(tag))),
            );
        } else if let Value::Array(values) = value {
            let one = match name.as_str() {
                "add_tags" | "remove_tags" => name,
                _ => name.strip_suffix('s').expect("the name of a list"),
            };
            fields.extend(values.iter().map(|value| (one, text(value))));
        } else {
            fields.push((name, text(value)));
        }
    }
    // The form of a board says that it states the columns: without a tag, the field is absent.
    if request.method == "PATCH" && request.path.starts_with("/boards/") && json["tags"].is_array()
    {
        fields.push(("columns", "1".to_owned()));
    }
    let fields: Vec<(&str, &str)> = fields.iter().map(|(n, v)| (*n, v.as_str())).collect();
    form_urlencoded(&fields)
}

impl Clients {
    /// The members of both projects, and a user without a role, `outsider-1`, a deactivated one,
    /// `former-1`, and the administrator, who has none either.
    pub async fn new(env: &Env) -> Self {
        let server = &env.server;
        server
            .create_project(&env.admin.session, OTHER_PROJECT, &[env.owner.id])
            .await;
        let outsider = env.actor(named("outsider-1", "Otto Outsider")).await;
        let former = server
            .insert_user(&NewUser::new("former-1").deactivated())
            .await;
        for (user, known) in [(outsider.id, ids::OUTSIDER), (former, ids::FORMER)] {
            assert_eq!(user, known, "the ids in parity/cases.rs");
        }
        let mut actors = Vec::new();
        for (who, id) in [
            (Who::Owner, env.owner.id),
            (Who::Member, env.member.id),
            (Who::Viewer, env.viewer.id),
            (Who::Outsider, outsider.id),
            (Who::Admin, env.admin.id),
        ] {
            actors.push(Actor {
                who,
                session: server.session(id).await,
                token: server.token(id).await,
            });
        }
        Self {
            http: server.client(),
            actors,
        }
    }

    fn actor(&self, who: Who) -> &Actor {
        self.actors
            .iter()
            .find(|actor| actor.who == who)
            .expect("an actor for each `Who`")
    }

    /// Sends `request` as `who` through `application`.
    async fn send(&self, application: Application, who: Who, request: &Request) -> Response {
        let actor = self.actor(who);
        let method: Method = request.method.parse().expect("a method");
        let project = application.project();
        // `/projects` itself, or a path of the project.
        let path = match request.path.strip_prefix("/projects") {
            Some(_) => request.path.clone(),
            None => format!("/projects/{project}{}", request.path.trim_end_matches('/')),
        };
        let sent = match application {
            Application::WebApi => {
                let sent = self
                    .http
                    .api(method, &format!("/api/v1{path}"), &actor.token);
                let json = match &request.body {
                    Body::None => None,
                    Body::Json(json) => Some(json.to_string()),
                    Body::Raw { json, .. } => Some((*json).to_owned()),
                };
                match json {
                    None => sent,
                    Some(json) => sent.header("content-type", "application/json").body(json),
                }
            }
            Application::Website => {
                let is_write = method != Method::GET;
                let takes_form = is_write && method != Method::DELETE;
                let mut path = path;
                // The page of a blocking link says which of the two Work Items it shows.
                if let Some((_, rest)) = request.path.split_once("/workitems/")
                    && let Some((shown, _)) = rest.split_once("/blocks/")
                {
                    path = format!("{path}?shown={shown}");
                }
                let mut sent = self.http.web(method, &path, &actor.session);
                if is_write {
                    sent = sent.header("hx-request", "true");
                }
                if takes_form {
                    let form = match &request.body {
                        Body::None => String::new(),
                        Body::Json(json) => form_of(request, json),
                        Body::Raw { form, .. } => (*form).to_owned(),
                    };
                    sent = sent
                        .header("content-type", "application/x-www-form-urlencoded")
                        .body(form);
                }
                sent
            }
        };
        sent.send().await.expect("an answer")
    }

    /// Makes a request that must succeed, as the WEB API takes it, in the project of
    /// `application`; returns the body of the answer.
    pub async fn prepare(
        &self,
        application: Application,
        who: Who,
        request: &str,
        body: &Value,
    ) -> Value {
        let (method, path) = request.split_once(' ').expect("a method and a path");
        let project = application.project();
        let token = &self.actor(who).token;
        let path = path.trim_end_matches('/');
        let address = format!("/api/v1/projects/{project}{path}");
        let mut sent = self
            .http
            .api(method.parse().expect("a method"), &address, token);
        if !body.is_null() {
            sent = sent
                .header("content-type", "application/json")
                .body(body.to_string());
        }
        let response = sent.send().await.expect("an answer");
        let status = response.status();
        let text = response.text().await.expect("a body");
        assert!(status.is_success(), "{request} {body}: {status} {text}");
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    /// What `case` does through `application`.
    pub async fn outcome(
        &self,
        projects: &mut Projects,
        application: Application,
        case: &Case,
    ) -> Outcome {
        let request = match application {
            Application::Website => &case.website,
            Application::WebApi => &case.web_api,
        };
        // After the first steps of the case, which are no part of its result.
        if application == Application::Website && !case.first.is_empty() {
            projects.refresh().await;
        }
        let mut response = self.send(application, case.who, request).await;
        // A list whose address is not written in its standard form sends to the one that is, and
        // a page beyond the last to the last (FR-PLT-032).
        if request.method == "GET" && response.status().is_redirection() {
            let location = response.headers()["location"].to_str().expect("an address");
            let followed = self
                .http
                .web(Method::GET, location, &self.actor(case.who).session);
            response = followed.send().await.expect("an answer");
        }
        let status = response.status();
        let text = response.text().await.expect("a body");

        let mut outcome = Outcome::default();
        if status.is_success() || status.is_redirection() {
            outcome.result = match case.shown {
                None => {
                    if case.is_bulk() {
                        outcome.bulk = Some(match application {
                            Application::Website => Bulk::of_website(&text),
                            Application::WebApi => {
                                Bulk::of_web_api(&serde_json::from_str(&text).expect("a JSON body"))
                            }
                        });
                    }
                    "accepted".to_owned()
                }
                Some(shown) => match application {
                    Application::Website => format!("shows {}", shown.on_website(&text)),
                    Application::WebApi => {
                        let json = serde_json::from_str(&text).expect("a JSON body");
                        format!("shows {}", shown.on_web_api(&json))
                    }
                },
            };
        } else {
            match application {
                Application::Website => outcome.website_refusal(status.as_u16(), &text),
                Application::WebApi => {
                    let problem: Value = serde_json::from_str(&text).unwrap_or_default();
                    // The WEBSITE answers 200 with the same outcome (web-api.md, Bulk edit).
                    if status.is_server_error() && problem["bulk_progress"].is_object() {
                        outcome.bulk = Some(Bulk::of_failure(&problem));
                        "accepted".clone_into(&mut outcome.result);
                    } else {
                        outcome.web_api_refusal(status.as_u16(), &text);
                    }
                }
            }
        }

        let change = projects.change(application).await;
        let nothing = change.gone.is_empty() && change.new.is_empty();
        if request.method == "GET" || !outcome.code.is_empty() {
            if !nothing {
                outcome
                    .defects
                    .push(format!("changed rows: {:?} {:?}", change.gone, change.new));
            }
        } else if nothing {
            outcome.result.push_str(", changes nothing");
        } else {
            outcome.result.push_str(", changes rows");
        }
        for row in change.gone {
            let _ = write!(outcome.result, "\n             - {row}");
        }
        let device = &self.actor(case.who).token.device_id;
        for row in change.new {
            let origin = match application {
                Application::Website => "GUI",
                Application::WebApi => device,
            };
            let mark = format!("\"deviceid\": \"{origin}\"");
            // FR-PLT-034: the one thing of an audit entry that tells the applications apart.
            if row.contains("audit_log ") && !row.contains(&mark) {
                outcome
                    .defects
                    .push(format!("an audit entry without its origin {origin}: {row}"));
            }
            let row = row.replace(&mark, "\"deviceid\": (origin)");
            let _ = write!(outcome.result, "\n             + {row}");
        }
        outcome
    }
}

/// One refusal, written the same way for both applications.
fn refusal(status: u16, code: &str, requirement: &str, fields: &[[String; 3]]) -> String {
    let fields: Vec<String> = fields.iter().map(|field| field.join(" ")).collect();
    format!(
        "refused {status} {code} ({requirement}) [{}]",
        fields.join(", ")
    )
}

/// The members of a problem document that say how the request was refused; every other one names
/// data (FR-PLT-010).
const OF_THE_REFUSAL: [&str; 7] = [
    "title",
    "status",
    "detail",
    "code",
    "requirement",
    "request_id",
    "errors",
];

/// The numbers that are no `#id` on the WEBSITE: tags by their id, and a limit.
const PLAIN_NUMBERS: [&str; 2] = ["missing_tags", "limit"];

/// Every value inside `json`, as the WEBSITE writes it: a number is the `#id` of something.
fn leaves(json: &Value, found: &mut Vec<String>) {
    match json {
        Value::Null | Value::Bool(_) => {}
        Value::Number(number) => found.push(format!("#{number}")),
        Value::String(text) => found.push(text.clone()),
        Value::Array(values) => values.iter().for_each(|value| leaves(value, found)),
        Value::Object(members) => members.values().for_each(|value| leaves(value, found)),
    }
}

/// The values of the member `member`, as the WEBSITE writes them.
fn data(member: &str, json: &Value, found: &mut Vec<String>) {
    let mut values = Vec::new();
    // The field is that of the entry of the refusal.
    let json = if member == "missing_reference" {
        &json["value"]
    } else {
        json
    };
    leaves(json, &mut values);
    if PLAIN_NUMBERS.contains(&member) {
        for value in &mut values {
            *value = value.trim_start_matches('#').to_owned();
        }
    }
    found.append(&mut values);
}

impl Outcome {
    /// Reads a problem document.
    fn web_api_refusal(&mut self, status: u16, body: &str) {
        let problem: Value = serde_json::from_str(body)
            .unwrap_or_else(|error| panic!("no problem document ({error}): {status} {body}"));
        let text = |json: &Value| json.as_str().unwrap_or_default().to_owned();
        self.code = text(&problem["code"]);
        let errors = problem["errors"].as_array().cloned().unwrap_or_default();
        let fields: Vec<[String; 3]> = errors
            .iter()
            .map(|field| ["field", "code", "requirement"].map(|name| text(&field[name])))
            .collect();
        self.result = refusal(status, &self.code, &text(&problem["requirement"]), &fields);
        let mut named = Vec::new();
        for (member, value) in problem.as_object().expect("an object") {
            if !OF_THE_REFUSAL.contains(&member.as_str()) {
                data(member, value, &mut named);
            }
        }
        for error in &errors {
            for member in ["value", "work_items", "duplicates", "limit"] {
                data(member, &error[member], &mut named);
            }
        }
        named.retain(|value| !value.trim().is_empty());
        named.sort();
        named.dedup();
        self.data = named;
    }

    /// Reads the alert of `fragments/error.html`, which carries the refusal in `data-` attributes
    /// and names the data in its text ([`compare_data`]).
    fn website_refusal(&mut self, status: u16, body: &str) {
        let Some((_, alert)) = body.split_once("<div class=\"alert alert-danger") else {
            "NO_ALERT".clone_into(&mut self.code);
            self.result = format!("refused {status} without an alert: {body}");
            return;
        };
        let alert = alert.split("Request id:").next().unwrap_or(alert);
        let attribute = |tag: &str, name: &str| {
            tag.split('>')
                .next()
                .and_then(|tag| tag.split_once(&format!(" {name}=\"")))
                .and_then(|(_, rest)| rest.split_once('"'))
                .map_or_default(|(value, _)| value.to_owned())
        };
        self.code = attribute(alert, "data-code");
        let fields: Vec<[String; 3]> = alert
            .split("<li")
            .skip(1)
            .map(|tag| {
                ["data-field", "data-code", "data-requirement"].map(|name| attribute(tag, name))
            })
            // The refusal of a rule that the page shows beside a control (architecture.md,
            // Field-bound refusals): the code is that of the refusal itself.
            .filter(|field| field[1] != self.code)
            .collect();
        self.result = refusal(
            status,
            &self.code,
            &attribute(alert, "data-requirement"),
            &fields,
        );
        self.text = alert
            .split('>')
            .filter_map(|part| part.split('<').next())
            .collect::<Vec<_>>()
            .join(" ");
    }
}

/// Compares the data that two refusals with one code name: the WEBSITE names it in the text of its
/// alert, the WEB API in members of the problem document.
pub fn compare_data(website: &mut Outcome, web_api: &mut Outcome) {
    if website.code != web_api.code {
        return;
    }
    let on_website = named_in(&website.text, &web_api.data);
    website.named = format!("names [{}]", on_website.join(", "));
    web_api.named = format!("names [{}]", web_api.data.join(", "));
}

/// Those of `data` that `text` names.
fn named_in(text: &str, data: &[String]) -> Vec<String> {
    let words: Vec<&str> = text.split([' ', ',', '.', ';', '\n']).collect();
    data.iter()
        .filter(|value| {
            if value.starts_with('#') {
                words.contains(&value.as_str())
            } else {
                text.contains(value.as_str())
            }
        })
        .cloned()
        .collect()
}

/// Puts the outcome of a bulk edit, Work Item by Work Item, before the rows changed. The line of the
/// WEBSITE has the message of a refusal and no code: a line with the message that the catalogue has
/// for the code and the requirement of the WEB API states the same rule.
pub fn compare_bulk(website: &mut Outcome, web_api: &mut Outcome) {
    let (Some(on_website), Some(on_web_api)) = (website.bulk.take(), web_api.bulk.take()) else {
        return;
    };
    let same = |refused: &Refused| on_web_api.refused.iter().find(|r| r.id == refused.id);
    let told = on_website.told(
        |refused| refused.as_told_by(same(refused), 409),
        |failure| {
            let same = on_web_api.failure.as_ref().map(|other| &other.at);
            failure.as_told_by(same.filter(|at| at.id == failure.id), 500)
        },
    );
    website.result = format!("{told}; {}", website.result);
    web_api.bulk = Some(on_web_api);
    web_api.tell_bulk();
}

impl Outcome {
    /// Puts the outcome of a bulk operation of the WEB API before the rows changed.
    pub fn tell_bulk(&mut self) {
        if let Some(bulk) = self.bulk.take() {
            let told = bulk.told(Refused::told, Refused::told);
            self.result = format!("{told}; {}", self.result);
        }
    }
}

impl Refused {
    /// What the WEB API says of it.
    fn told(&self) -> String {
        format!(
            "#{} {} ({}) names {:?}",
            self.id, self.code, self.requirement, self.data
        )
    }

    /// What the WEBSITE says of it, in the words of `same`, the one of the WEB API, when its text is
    /// the message of that error, whose class is that of `status`.
    fn as_told_by(&self, same: Option<&Self>, status: u16) -> String {
        match same {
            Some(api)
                if self.text.starts_with(error_message(
                    &api.code,
                    Some(&api.requirement),
                    status,
                )) =>
            {
                Self {
                    id: api.id.clone(),
                    code: api.code.clone(),
                    requirement: api.requirement.clone(),
                    data: named_in(&self.text, &api.data),
                    text: String::new(),
                }
                .told()
            }
            _ => format!("#{} {}", self.id, self.text),
        }
    }
}

impl Bulk {
    /// The outcome in one line, with the words of `refused` and `failure` for each Work Item.
    fn told(
        &self,
        refused: impl Fn(&Refused) -> String,
        failure: impl Fn(&Refused) -> String,
    ) -> String {
        let lines: Vec<String> = self.refused.iter().map(refused).collect();
        let mut told = format!("{} accepted, refused [{}]", self.accepted, lines.join("; "));
        if let Some(Failure { at, not_reached }) = &self.failure {
            let at = failure(at);
            let _ = write!(told, ", failed at {at}, not reached {not_reached:?}");
        }
        told
    }

    /// Reads `fragments/wi_bulk_result.html`.
    fn of_website(html: &str) -> Self {
        let first_number = |text: &str| -> usize {
            let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().expect("the number of Work Items updated")
        };
        if let Some((_, done)) = html.split_once("<p data-bulk-done>") {
            return Self {
                accepted: first_number(done),
                ..Self::default()
            };
        }
        let (_, heading) = html
            .split_once("<h3 class=\"alert-heading\">")
            .expect("the heading of the outcome");
        let lines: Vec<Refused> = html
            .split("<li data-bulk-left=\"")
            .skip(1)
            .map(|line| {
                let (id, line) = line.split_once("\">").expect("the id of a line");
                let line = line.split("</li>").next().unwrap_or(line);
                // The Work Item, a link or a text, then `: ` and the reason.
                let (_, reason) = ["</a>: ", "</span>: "]
                    .iter()
                    .filter_map(|end| line.split_once(end))
                    .min_by_key(|(before, _)| before.len())
                    .expect("the reason of a line");
                Refused {
                    id: id.to_owned(),
                    text: format!(">{reason}")
                        .split('<')
                        .filter_map(|part| part.split_once('>'))
                        .map(|(_, text)| text)
                        .collect(),
                    ..Refused::default()
                }
            })
            .collect();
        let mut bulk = Self {
            accepted: first_number(heading),
            ..Self::default()
        };
        // The message of a failure is over the list, whose last lines are the Work Item at which it
        // happened and those not reached.
        if let Some((_, message)) = html.split_once("<p>The server failed before the end. ") {
            bulk.failure = Some(Failure {
                at: Refused {
                    text: message.split('<').next().unwrap_or(message).to_owned(),
                    ..Refused::default()
                },
                not_reached: Vec::new(),
            });
        }
        for line in lines {
            match &mut bulk.failure {
                Some(failure)
                    if line
                        .text
                        .starts_with("the server failed while updating it.") =>
                {
                    failure.at.id = line.id;
                }
                Some(failure) if line.text == "not updated." => {
                    failure.not_reached.push(format!("#{}", line.id));
                }
                _ => bulk.refused.push(line),
            }
        }
        bulk
    }

    /// Reads the answer of a bulk operation of the WEB API.
    fn of_web_api(json: &Value) -> Self {
        let count = |member: &str| json[member].as_array().expect("a list").len();
        let refused = json["refused"].as_array().expect("a list");
        let refused = refused
            .iter()
            .map(|entry| {
                let mut named = Vec::new();
                for (member, value) in entry.as_object().expect("an object") {
                    if member != "id" && !OF_THE_REFUSAL.contains(&member.as_str()) {
                        data(member, value, &mut named);
                    }
                }
                named.sort();
                named.dedup();
                Refused {
                    id: entry["id"].to_string(),
                    code: plain(&entry["code"]),
                    requirement: entry["requirement"].as_str().unwrap_or_default().to_owned(),
                    data: named,
                    text: String::new(),
                }
            })
            .collect();
        Self {
            accepted: count("changed") + count("unchanged"),
            refused,
            failure: None,
        }
    }

    /// Reads the problem document of a failure after some Work Items were accepted: what was done
    /// is in its member `bulk_progress`.
    fn of_failure(problem: &Value) -> Self {
        let progress = &problem["bulk_progress"];
        let not_reached = progress["not_reached"].as_array().expect("a list");
        Self {
            failure: Some(Failure {
                at: Refused {
                    id: progress["failed"].to_string(),
                    code: plain(&problem["code"]),
                    requirement: problem["requirement"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    ..Refused::default()
                },
                not_reached: not_reached.iter().map(|id| format!("#{id}")).collect(),
            }),
            ..Self::of_web_api(progress)
        }
    }
}

/// The text after each `before` in `html` up to `after`, where it is one value.
fn marks(html: &str, before: &str, after: &str) -> Vec<String> {
    html.split(before)
        .skip(1)
        .filter_map(|rest| rest.split_once(after))
        .map(|(value, _)| value.to_owned())
        .filter(|value| !value.is_empty() && !value.contains(['<', '"']))
        .collect()
}

/// The numbers after each `before` in `html` that `after` follows.
fn numbers(html: &str, before: &str, after: &str) -> Vec<String> {
    let mut found = marks(html, before, after);
    found.retain(|value| value.bytes().all(|byte| byte.is_ascii_digit()));
    found
}

/// The number of records that the pagination block of a list states (FR-PLT-029).
fn total(html: &str) -> String {
    marks(html, "<p class=\"m-0 text-secondary\">", " record")
        .pop()
        .unwrap_or_else(|| "0".to_owned())
}

/// `json` as text without quotes.
fn plain(json: &Value) -> String {
    json.as_str()
        .map_or_else(|| json.to_string(), str::to_owned)
}

/// The member `name` of each of `items`.
fn each(items: &Value, name: &str) -> Vec<String> {
    let items = items.as_array().expect("a list");
    items.iter().map(|item| plain(&item[name])).collect()
}

impl Shown {
    /// What the page `html` shows: which records, in their order, and how many there are.
    fn on_website(self, html: &str) -> String {
        let records = |found: Vec<String>| format!("{found:?} of {}", total(html));
        match self {
            Self::WorkItems => records(numbers(html, "<li class=\"wi-row\" data-wiid=\"", "\"")),
            Self::Tags => records(numbers(html, "/tags/", "/edit\"")),
            Self::Sprints => records(numbers(html, "/sprints/", "\">")),
            Self::Releases => records(numbers(html, "/releases/", "\">")),
            Self::Boards => records(numbers(html, "<a href=\"/projects/p/boards/", "\">")),
            Self::Members => records(numbers(html, "hx-patch=\"/projects/p/members/", "\"")),
            Self::Comments => records(numbers(html, "id=\"comment-", "\"")),
            Self::Audit => records(marks(
                html,
                "<td class=\"text-secondary text-nowrap\">",
                " UTC",
            )),
            Self::Projects => format!("{:?}", marks(html, "<td><a href=\"/projects/", "\">")),
            Self::Users => format!("{:?}", numbers(html, "name=\"user\" value=\"", "\"")),
            Self::Gantt => format!("{:?}", numbers(html, "y=\"16\">#", " ")),
            Self::Cards => format!("{:?}", numbers(html, "board-card\" data-wiid=\"", "\"")),
            Self::Board => {
                let columns: Vec<String> = html
                    .split("<section class=\"board-column")
                    .skip(1)
                    .map(|column| {
                        format!(
                            "{}: {:?} of {}",
                            numbers(column, "data-column-id=\"", "\"")[0],
                            numbers(column, "board-card\" data-wiid=\"", "\""),
                            numbers(column, "data-count=\"", "\"")[0],
                        )
                    })
                    .collect();
                columns.join("; ")
            }
            Self::Text(expected, _) => {
                if html.contains(expected) {
                    expected.to_owned()
                } else {
                    "something else".to_owned()
                }
            }
        }
    }

    /// What the body `json` shows, written as [`Self::on_website`] does.
    fn on_web_api(self, json: &Value) -> String {
        let records = |found: Vec<String>| format!("{found:?} of {}", json["total"]);
        let ids = || each(&json["items"], "id");
        match self {
            Self::WorkItems
            | Self::Tags
            | Self::Sprints
            | Self::Releases
            | Self::Boards
            | Self::Comments => records(ids()),
            Self::Members => {
                let members = json["items"].as_array().expect("a list");
                records(members.iter().map(|m| plain(&m["user"]["id"])).collect())
            }
            // The WEBSITE shows seconds (FR-PLT-008).
            Self::Audit => records(
                each(&json["items"], "createddt")
                    .iter()
                    .map(|instant| instant[..19].replace('T', " "))
                    .collect(),
            ),
            Self::Projects => format!("{:?}", each(&json["items"], "name")),
            Self::Users | Self::Cards => format!("{:?}", ids()),
            Self::Gantt => format!("{:?}", each(&json["rows"], "wiid")),
            Self::Board => {
                let columns = json["columns"].as_array().expect("columns");
                let columns: Vec<String> = columns
                    .iter()
                    .map(|column| {
                        format!(
                            "{}: {:?} of {}",
                            column["id"],
                            each(&column["cards"]["items"], "id"),
                            column["count"]
                        )
                    })
                    .collect();
                columns.join("; ")
            }
            Self::Text(_, pointer) => {
                let value = json.pointer(pointer);
                value.map_or_else(|| "nothing".to_owned(), plain)
            }
        }
    }
}
