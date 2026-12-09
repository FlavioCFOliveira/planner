//! Helpers of the Work Item tree on the project Overview page (FR-VIEW-019…027;
//! architecture.md, Overview Work Item tree).
//!
//! The tree's lists are in pre-order (business-outputs.md, Work Item tree): one askama `for`
//! loop renders each list, and these functions read the slice at index `i` to open a node's
//! `<details>` or to close the levels that end after it. Integer arithmetic only, so the render
//! keeps its single allocation (testing.md T9).

use planner_business_contracts::dto::{TaskProgress, WorkItemTreeNode};

/// The `depth` of node `i`, 0 past the end of the list.
fn depth(nodes: &[WorkItemTreeNode], i: usize) -> u8 {
    nodes.get(i).map_or(0, |node| node.depth)
}

/// True when node `i` has a child node: the next node of the list is one level deeper
/// (FR-VIEW-023, FR-VIEW-026).
#[must_use]
pub fn has_children(nodes: &[WorkItemTreeNode], i: &usize) -> bool {
    depth(nodes, i.saturating_add(1)) == depth(nodes, *i).saturating_add(1)
}

/// The number of levels that end after node `i`, a node without a child node:
/// `depth(i) − depth(i + 1)`, `depth` past the end being 0. Each level is closed with one
/// `</ul></details></li>`.
#[must_use]
pub fn closes(nodes: &[WorkItemTreeNode], i: &usize) -> u8 {
    depth(nodes, *i).saturating_sub(depth(nodes, i.saturating_add(1)))
}

/// The filled share of a progress bar, ⌊100 × `closed` / `total`⌋ (FR-VIEW-025); 0 for a
/// `total` of 0, which the business layer never returns.
#[must_use]
pub fn percent(progress: &TaskProgress) -> u64 {
    (u64::from(progress.closed) * 100)
        .checked_div(u64::from(progress.total))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use planner_business_contracts::dto::{TaskProgress, WorkItemTreeNode};
    use planner_domain::enums::WorkItemKind;
    use planner_domain::ids::WorkItemId;
    use planner_domain::values::Title;

    use super::{closes, has_children, percent};

    fn nodes(depths: &[u8]) -> Vec<WorkItemTreeNode> {
        depths
            .iter()
            .zip(1_u32..)
            .map(|(&depth, id)| WorkItemTreeNode {
                id: WorkItemId::new(id).expect("id"),
                kind: WorkItemKind::Task,
                title: Title::new("t").expect("title"),
                depth,
                progress: None,
            })
            .collect()
    }

    #[test]
    fn children_and_closed_levels_follow_the_depths() {
        let list = nodes(&[0, 1, 2, 3, 3, 1, 0]);
        let children: Vec<bool> = (0..list.len()).map(|i| has_children(&list, &i)).collect();
        assert_eq!(children, [true, true, true, false, false, false, false]);
        let ends: Vec<u8> = (0..list.len()).map(|i| closes(&list, &i)).collect();
        assert_eq!(ends, [0, 0, 0, 0, 2, 1, 0]);
        let deep = nodes(&[0, 1, 2, 3]);
        assert_eq!(closes(&deep, &3), 3, "past the end, depth is 0");
    }

    #[test]
    fn percent_is_the_floor() {
        let p = |closed, total| percent(&TaskProgress { closed, total });
        assert_eq!(
            [p(1, 3), p(2, 3), p(2, 2), p(0, 5), p(0, 0)],
            [33, 66, 100, 0, 0]
        );
    }
}
