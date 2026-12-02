//! Mapping of the service outputs to the `/api/v1` response bodies (web-api.md
//! Representation; LA13).
//!
//! Formatting only: functional field names, ids as numbers, enumerations as their literals,
//! a user as `{id, display}` (FR-IDN-021, FR-IDN-031); no rule is evaluated here.

use planner_api_types::dto::User;
use planner_api_types::pagination::Page;
use planner_business_contracts::dto::{ResultPage, UserRef};
use planner_domain::ids::{ProjectId, ProjectRoleId};

/// An id that is the key of a keyset list: its value as the `next` cursor (web-api.md W3).
pub trait PageCursor: Copy {
    /// The id as a JSON number.
    fn cursor(self) -> u32;
}

macro_rules! page_cursor {
    ($($id:ty),+ $(,)?) => {
        $(impl PageCursor for $id {
            fn cursor(self) -> u32 {
                u32::from(self.get())
            }
        })+
    };
}

page_cursor!(ProjectId, ProjectRoleId);

/// `{"items", "next"}` of a service page, each item mapped with `item` (web-api.md
/// Pagination).
#[must_use]
pub fn page<T, K: PageCursor, U>(page: ResultPage<T, K>, item: impl FnMut(T) -> U) -> Page<U> {
    Page {
        items: page.items.into_iter().map(item).collect(),
        next: page.next.map(PageCursor::cursor),
    }
}

/// A user wherever one appears: `id` and `display`, `null` without a name (FR-IDN-021,
/// FR-IDN-031).
#[must_use]
pub fn user(user: UserRef) -> User {
    User {
        id: user.id.get(),
        display: user.display,
    }
}
