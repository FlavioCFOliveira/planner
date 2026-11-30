//! Repositories of the per-project `planner_<project>` databases.
//!
//! Each `<Table>Repository` implements its `I<Table>Repository` of planner-data for the
//! [`MariaDb`](crate::backend::MariaDb) backend on the generated base of its table
//! (`repositories::base`): by hand are only the row-to-domain mapping and the specific
//! methods (R4). SQL names `` `planner_<project>`.`<table>` `` and is checked at runtime (DA2,
//! DA3).

mod blockings;
mod comments;
mod mapping;
mod project_settings;
mod releases;
mod sprints;
mod tags;
mod work_item_tags;
mod work_items;

pub use blockings::BlockingRepository;
pub use comments::CommentRepository;
pub use project_settings::ProjectSettingsRepository;
pub use releases::ReleaseRepository;
pub use sprints::SprintRepository;
pub use tags::TagRepository;
pub use work_item_tags::WorkItemTagRepository;
pub use work_items::WorkItemRepository;
