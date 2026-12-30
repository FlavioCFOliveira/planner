//! `audit`: list the project audit log (FR-AUD-010, FR-AUD-012, FR-AUD-017…021), optionally
//! filtered (FR-CLI-029, BR-AUD-003).

use clap::{Args, Subcommand};

use crate::client::ApiRequest;
use crate::cmd::Context;
use crate::cmd::args::{self, IntervalArgs, ProjectArg};
use crate::exit::Exit;
use crate::limits::{ACTION, Choice, ORDER};
use crate::output::CliError;
use crate::schema::{Meta, Sends};

/// `planner audit <verb>`.
#[derive(Debug, Subcommand)]
pub enum AuditCommand {
    /// List the project's audit log entries by id, the oldest first where no --order is given (a
    /// page), each with its changes, optionally filtered.
    ///
    /// --action, --from, --to and --search filter the list and combine with AND; without them every
    /// entry is listed. The page's total counts the entries that pass the filter. It is the log of
    /// the project only: the central one is not offered.
    ///
    /// Example: `planner audit list --project <p> --action modify --from 2026-12-01 --search jose`.
    ///
    /// Each entry carries changes: for a modify entry, one {field, before, after} per changed field (long texts: {field} only;
    /// a card's board column: {field: `board_column`, board, before, after} with column ids; a
    /// column's card order: {field: `card_order`, column}); null for create and delete, and for
    /// a modify entry recorded before changes were kept. createddt has milliseconds
    /// (FR-AUD-017…021).
    List(ListArgs),
}

/// `audit list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    #[command(flatten)]
    project: ProjectArg,
    /// Only entries of this action: create, modify or delete, in lower case as written; any other
    /// value is refused (`MALFORMED`, FR-AUD-024), and so are two different ones
    /// (`SINGLE_VALUE`).
    #[arg(long, value_name = "ACTION", value_parser = ACTION)]
    action: Vec<Choice>,
    /// Only entries of this day or later: a UTC date YYYY-MM-DD, that day included. It can be given
    /// without --to; one later than --to is refused (`END_BEFORE_START`), and so are two different
    /// ones (`SINGLE_VALUE`).
    #[arg(long, value_name = "DATE")]
    from: Vec<String>,
    /// Only entries of this day or earlier: a UTC date YYYY-MM-DD, that day included in full. The
    /// same date in --from and --to selects that day.
    #[arg(long, value_name = "DATE")]
    to: Vec<String>,
    /// Only entries of the users whose name to display contains this text, ignoring letter case and
    /// accents (`jose` finds `José`): the user who performed the operation, deactivated or no longer
    /// a member too. Not their e-mail address, nor the text of the changes. `#<id>` selects instead
    /// the entries of the objects with that id, whatever their type (quote it in a shell: '#44').
    /// The server trims the text, which has no minimum length, and an empty one applies no filter
    /// (BR-AUD-003); two different texts are refused (`SINGLE_VALUE`).
    #[arg(long, value_name = "TEXT")]
    search: Vec<String>,
    #[command(flatten)]
    interval: IntervalArgs,
    /// Order by entry id: asc, the oldest first, or desc, the newest first (default asc).
    #[arg(long, value_name = "ORDER", value_parser = ORDER)]
    order: Option<Choice>,
}

/// The output and codes of each verb (`planner schema`).
pub const META: &[Meta] = &[Meta {
    verb: "list",
    output: "Page<AuditEntry>",
    sends: Sends::Get,
    // A value of --action, --from or --to that the filter does not take, or two different values of
    // an option (FR-AUD-024).
    codes: &["VALIDATION_FAILED"],
    field_codes: &[
        "MALFORMED",
        "OUT_OF_RANGE",
        "END_BEFORE_START",
        "SINGLE_VALUE",
    ],
}];

/// Runs an `audit` command.
pub fn run(command: AuditCommand, ctx: &Context) -> Result<Exit, CliError> {
    ctx.call(&request(command))
}

/// The request of an `audit` command.
pub(super) fn request(command: AuditCommand) -> ApiRequest {
    match command {
        AuditCommand::List(a) => {
            let list = ApiRequest::get(&["projects", &a.project.project, "audit"]);
            let of_action = args::list_filter(list, "action", &a.action, &[]);
            let dated = [("from", &a.from), ("to", &a.to)]
                .into_iter()
                .flat_map(|(key, dates)| dates.iter().map(move |date| (key, date)))
                .fold(of_action, |request, (key, date)| request.query(key, date));
            let filtered = args::list_filter(dated, "search", &[], &a.search);
            a.interval
                .apply(filtered)
                .query_opt("order", a.order.as_ref().map(|order| &order.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use reqwest::Method;

    use super::*;
    use crate::cmd::Command;
    use crate::cmd::testing::{parse, target};

    /// FR-CLI-029, FR-PLT-034: the filter is sent as given, before the page parameters, one that the
    /// server refuses and a repeated one included; without options nothing is sent.
    #[test]
    fn list_sends_the_filter_as_given() {
        for (options, query) in [
            (&[][..], ""),
            (&["--action", "modify"], "?action=modify"),
            (&["--action", "Modify"], "?action=Modify"),
            (&["--action", "a", "--action", "b"], "?action=a&action=b"),
            (&["--search", " José "], "?search=+Jos%C3%A9+"),
            (&["--search", "#44"], "?search=%2344"),
            (&["--search", ""], "?search="),
            (&["--from", "2026-12-30"], "?from=2026-12-30"),
            (&["--to", "30/12/2026"], "?to=30%2F12%2F2026"),
            (&["--from", ""], "?from="),
            (&["--from", "a", "--from", "b"], "?from=a&from=b"),
            (
                &[
                    "--order",
                    "desc",
                    "--limit",
                    "10",
                    "--search",
                    "ana",
                    "--to",
                    "2026-12-29",
                    "--from",
                    "2026-12-30",
                    "--action",
                    "create",
                ],
                "?action=create&from=2026-12-30&to=2026-12-29&search=ana&limit=10&order=desc",
            ),
        ] {
            let mut args = vec!["audit", "list", "--project", "p1"];
            args.extend(options);
            let Ok(Command::Audit(command)) = parse(&args) else {
                panic!("not an audit command: {options:?}");
            };
            let request = request(command);
            assert_eq!(request.method(), Method::GET, "{options:?}");
            assert_eq!(
                target(&request),
                format!("/api/v1/projects/p1/audit{query}"),
                "{options:?}"
            );
        }
    }
}
