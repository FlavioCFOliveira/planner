//! The project audit log of `/projects/{p}/audit` and the central audit log of `/admin/audit`
//! (FR-AUD-008, FR-AUD-010…012; web-api.md Pagination, W7).
//!
//! Both pages are one template over `ResultPage<AuditEntryView<E>, AuditEntryId>`, with `E` the
//! project or the platform entity. The readable description of an entry is display text built
//! here from its structured fields (LA30): [`AuditDescription`] writes
//! `<created|modified|deleted> <label> #<entityid>` straight into the template's output
//! (FR-AUD-008, example `created work item #123`). The rows are a fragment of their own, the
//! answer to the htmx "Load more" of a following page (W7 Pages), which keeps the order.

use std::fmt;

use askama::Template;
use planner_business_contracts::dto::{AuditEntryView, ProjectContext, ResultPage};
use planner_domain::entities::AuditEntry;
use planner_domain::enums::{AuditAction, PlatformAuditEntity, ProjectAuditEntity};
use planner_domain::ids::AuditEntryId;

use super::filters;
use super::layout::PageCaller;

/// The entity kind of an audit entry, with the label of its readable description (LA30).
pub trait AuditEntityLabel: Copy {
    /// The label: `work item`, `comment`, `tag`, `board`, `sprint`, `release`, `project`,
    /// `user`, `role` or `token` (FR-AUD-008).
    fn label(self) -> &'static str;
}

impl AuditEntityLabel for ProjectAuditEntity {
    fn label(self) -> &'static str {
        match self {
            Self::WorkItem => "work item",
            Self::Comment => "comment",
            Self::Tag => "tag",
            Self::Board => "board",
            Self::Sprint => "sprint",
            Self::Release => "release",
            Self::Project => "project",
        }
    }
}

impl AuditEntityLabel for PlatformAuditEntity {
    fn label(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::User => "user",
            Self::Role => "role",
            Self::Token => "token",
        }
    }
}

/// The readable description of an audit entry: `<created|modified|deleted> <label>
/// #<entityid>`, for example `created work item #123` (FR-AUD-008, LA30).
#[derive(Debug, Clone, Copy)]
pub struct AuditDescription<'a, E>(pub &'a AuditEntry<E>);

impl<E: AuditEntityLabel> fmt::Display for AuditDescription<'_, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let verb = match self.0.action() {
            AuditAction::Create => "created",
            AuditAction::Modify => "modified",
            AuditAction::Delete => "deleted",
        };
        write!(
            f,
            "{verb} {} #{}",
            self.0.entity().label(),
            self.0.entityid()
        )
    }
}

/// The readable description of `entry` (FR-AUD-008, LA30).
#[must_use]
pub const fn describe<E>(entry: &AuditEntry<E>) -> AuditDescription<'_, E> {
    AuditDescription(entry)
}

/// The order of an audit page: `asc` (the default, oldest first) or `desc` (newest first)
/// (web-api.md Pagination).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AuditOrder {
    /// Ascending ids: oldest first; the following page holds newer entries.
    #[default]
    Asc,
    /// Descending ids: newest first; the following page holds older entries.
    Desc,
}

impl AuditOrder {
    /// The value of the `order` parameter (web-api.md Pagination).
    #[must_use]
    pub const fn as_param(self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }
}

/// The path of an audit page: `/projects/{p}/audit` or `/admin/audit` (W7).
#[derive(Debug, Clone, Copy)]
pub struct AuditUrl<'a>(Option<&'a ProjectContext>);

impl fmt::Display for AuditUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(project) => write!(f, "/projects/{}/audit", project.name.as_str()),
            None => f.write_str("/admin/audit"),
        }
    }
}

/// The number of columns of the audit table (date, user, device, description): the `colspan`
/// of the pager row.
pub const COLUMNS: u8 = 4;

/// `audit.html`: an audit log page: the date-time (LA31), the user (LA32), the device and the
/// readable description of each entry (LA30), as the rows of `fragments/audit_rows.html`; links
/// to restart oldest or newest first (web-api.md Pagination). `project` is `Some` for
/// `/projects/{p}/audit`, with the project navigation (FR-AUD-010), and `None` for
/// `/admin/audit`, under the administrator navigation of the layout (FR-AUD-011).
#[derive(Debug, Template)]
#[template(path = "audit.html")]
pub struct AuditPage<'a, E: AuditEntityLabel> {
    /// The session caller (layout).
    pub caller: &'a PageCaller,
    /// The project of a project log; `None` for the central log.
    pub project: Option<&'a ProjectContext>,
    /// A page of entries in `order`.
    pub page: &'a ResultPage<AuditEntryView<E>, AuditEntryId>,
    /// The order of `page`.
    pub order: AuditOrder,
}

impl<E: AuditEntityLabel> AuditPage<'_, E> {
    /// The path of this log, `/projects/{p}/audit` or `/admin/audit`.
    #[must_use]
    pub const fn url(&self) -> AuditUrl<'_> {
        AuditUrl(self.project)
    }
}

/// `fragments/audit_rows.html`: the rows of a page of audit entries, then, when a following
/// page exists, the pager row whose htmx "Load more" requests it with `after` and the current
/// `order` and replaces itself with the answer (web-api.md W7 Pages). `audit.html` includes it
/// for the first page; an htmx request carrying `after` gets it alone.
#[derive(Debug, Template)]
#[template(path = "fragments/audit_rows.html")]
pub struct AuditRows<'a, E: AuditEntityLabel> {
    /// The project of a project log; `None` for the central log.
    pub project: Option<&'a ProjectContext>,
    /// A page of entries in `order`.
    pub page: &'a ResultPage<AuditEntryView<E>, AuditEntryId>,
    /// The order of `page`, kept by the following page's request.
    pub order: AuditOrder,
}

impl<E: AuditEntityLabel> AuditRows<'_, E> {
    /// The path of this log, `/projects/{p}/audit` or `/admin/audit`.
    #[must_use]
    pub const fn url(&self) -> AuditUrl<'_> {
        AuditUrl(self.project)
    }
}

/// The project audit log page (FR-AUD-010).
pub type ProjectAuditPage<'a> = AuditPage<'a, ProjectAuditEntity>;

/// The central audit log page (FR-AUD-011).
pub type PlatformAuditPage<'a> = AuditPage<'a, PlatformAuditEntity>;

/// The rows of a following page of the project audit log (FR-AUD-010).
pub type ProjectAuditRows<'a> = AuditRows<'a, ProjectAuditEntity>;

/// The rows of a following page of the central audit log (FR-AUD-011).
pub type PlatformAuditRows<'a> = AuditRows<'a, PlatformAuditEntity>;

crate::render_size!(
    ProjectAuditPage<'_>,
    PlatformAuditPage<'_>,
    ProjectAuditRows<'_>,
    PlatformAuditRows<'_>
);

#[cfg(test)]
mod tests {
    use planner_domain::entities::AuditEntry;
    use planner_domain::enums::{AuditAction, PlatformAuditEntity, ProjectAuditEntity};
    use planner_domain::ids::{AuditEntryId, UserId};
    use planner_domain::time::UtcDateTime;
    use planner_domain::values::DeviceId;
    use time::{Date, Month, PrimitiveDateTime, Time};

    use super::{AuditOrder, describe};

    const ACTIONS: [(AuditAction, &str); 3] = [
        (AuditAction::Create, "created"),
        (AuditAction::Modify, "modified"),
        (AuditAction::Delete, "deleted"),
    ];

    fn entry<E: Copy>(action: AuditAction, entity: E, entityid: u32) -> AuditEntry<E> {
        let date = Date::from_calendar_date(2026, Month::November, 30).expect("date");
        let at = UtcDateTime::from_whole_seconds(PrimitiveDateTime::new(date, Time::MIDNIGHT))
            .expect("whole seconds");
        AuditEntry::restore(
            AuditEntryId::new(1),
            at,
            UserId::new(1).expect("user id"),
            DeviceId::Gui,
            action,
            entity,
            entityid,
        )
    }

    #[test]
    fn fr_aud_008_example() {
        let entry = entry(AuditAction::Create, ProjectAuditEntity::WorkItem, 123);
        assert_eq!(describe(&entry).to_string(), "created work item #123");
    }

    #[test]
    fn every_action_with_every_project_entity() {
        let entities = [
            (ProjectAuditEntity::WorkItem, "work item"),
            (ProjectAuditEntity::Comment, "comment"),
            (ProjectAuditEntity::Tag, "tag"),
            (ProjectAuditEntity::Board, "board"),
            (ProjectAuditEntity::Sprint, "sprint"),
            (ProjectAuditEntity::Release, "release"),
            (ProjectAuditEntity::Project, "project"),
        ];
        for (action, verb) in ACTIONS {
            for (entity, label) in entities {
                let entry = entry(action, entity, 16_777_215);
                assert_eq!(
                    describe(&entry).to_string(),
                    format!("{verb} {label} #16777215")
                );
            }
        }
    }

    #[test]
    fn every_action_with_every_platform_entity() {
        let entities = [
            (PlatformAuditEntity::Project, "project"),
            (PlatformAuditEntity::User, "user"),
            (PlatformAuditEntity::Role, "role"),
            (PlatformAuditEntity::Token, "token"),
        ];
        for (action, verb) in ACTIONS {
            for (entity, label) in entities {
                let entry = entry(action, entity, 0);
                assert_eq!(describe(&entry).to_string(), format!("{verb} {label} #0"));
            }
        }
    }

    #[test]
    fn order_parameter() {
        assert_eq!(AuditOrder::default(), AuditOrder::Asc);
        assert_eq!(AuditOrder::Asc.as_param(), "asc");
        assert_eq!(AuditOrder::Desc.as_param(), "desc");
    }
}
