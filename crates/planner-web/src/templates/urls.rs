//! Display values for the WEBSITE URLs that templates pass to macros (W7).
//!
//! Each value writes its path with `write!` straight into the template's output, so no
//! intermediate buffer is built for display (LA28, testing.md T9). Project names
//! (`^[a-z][a-z0-9_]{0,49}$`, FR-PRJ-005) and ids need no percent-encoding.

use std::fmt;

use planner_domain::values::ProjectName;

/// `/projects/{p}{suffix}`: a project route of the WEBSITE route map (W7).
#[derive(Debug, Clone, Copy)]
pub struct ProjectUrl<'a> {
    project: &'a ProjectName,
    suffix: &'static str,
}

/// The project route `/projects/{p}{suffix}`; `suffix` is empty or starts with `/`.
#[must_use]
pub const fn project_url<'a>(project: &'a ProjectName, suffix: &'static str) -> ProjectUrl<'a> {
    ProjectUrl { project, suffix }
}

impl fmt::Display for ProjectUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "/projects/{}{}", self.project.as_str(), self.suffix)
    }
}
