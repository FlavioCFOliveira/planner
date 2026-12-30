//! The pagination block, the one form of every paged list of the WEBSITE (FR-PLT-027…032;
//! architecture.md, Pagination block; web-api.md, List pages).
//!
//! A page template builds a [`PageBlock`] and hands it to the macro `pagination` of
//! `macros.html`; no list has a pager of its own. The only exception is a board column, which
//! loads on scroll (FR-PLT-033). Addresses, numbers and the summary are written through
//! [`fmt::Display`] and the entries live on the stack, so the block allocates nothing beyond
//! the output buffer (testing.md T9).

use std::fmt::{self, Write as _};

use planner_business_contracts::dto::{PAGE_SIZES, ResultPage};

use crate::filter::QueryText;

/// The order of a list, as the business layer read it, kept by the page links (web-api.md
/// Pagination, `order`).
pub use planner_business_contracts::dto::ListOrder;

/// The entries the page control shows at most (architecture.md Pagination block, Page numbers).
const ENTRIES: u32 = 7;

/// The entries of the menu of the page sizes at most: those offered and the one applied.
const SIZES: usize = PAGE_SIZES.len() + 1;

/// The number of pages of a list of `total` records, `limit` of them on each, 0 when it is empty
/// (FR-PLT-029). `limit` is the one applied, [`ResultPage::limit`], which is at least 1.
#[must_use]
pub const fn page_count(total: u32, limit: u16) -> u32 {
    // Lossless widening: `From` is not callable in a `const fn`.
    let limit = limit as u32;
    total.div_ceil(if limit == 0 { 1 } else { limit })
}

/// The page to show in place of `page` when it is beyond the last page of a list of `total`
/// records, `limit` of them on each: the last page, or page 1 of an empty list (FR-PLT-032).
/// `None` when `page` exists, as page 1 always does.
#[must_use]
pub const fn beyond(page: u32, total: u32, limit: u16) -> Option<u32> {
    let last = page_count(total, limit);
    if page <= 1 || page <= last {
        return None;
    }
    Some(if last == 0 { 1 } else { last })
}

/// The place in a list that an address states: the page, 1-based, and the order and the page size
/// when given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListAt {
    /// The page shown.
    pub page: u32,
    /// The order, when the address carries one.
    pub order: Option<ListOrder>,
    /// The page size, when the address carries one (FR-PLT-040).
    pub limit: Option<u16>,
}

impl ListAt {
    /// The first page, in the default order and with the default size.
    pub const FIRST: Self = Self {
        page: 1,
        order: None,
        limit: None,
    };

    /// True when the newest come first (`order=desc`).
    #[must_use]
    pub const fn newest_first(&self) -> bool {
        matches!(self.order, Some(ListOrder::Desc))
    }

    /// The order that is not shown, for the order control (FR-VIEW-053).
    #[must_use]
    pub const fn other_order(&self) -> ListOrder {
        if self.newest_first() {
            ListOrder::Asc
        } else {
            ListOrder::Desc
        }
    }
}

/// The addresses of the pages of one list.
pub trait PageAddress: Copy {
    /// Writes the address of the page `page`, 1-based, with the page size that the address
    /// carries; the first page carries no page parameter.
    ///
    /// # Errors
    ///
    /// The error of the formatter.
    fn write(&self, page: u32, f: &mut fmt::Formatter<'_>) -> fmt::Result;

    /// The addresses of the same list with the page size `limit`, chosen by the user (FR-PLT-040).
    #[must_use]
    fn with_limit(self, limit: u16) -> Self;
}

/// The separator of the next pair of a query string: `?`, then `&`.
pub(super) struct Separator(bool);

impl Separator {
    /// The separator of a query string that has no pair yet.
    pub(super) const fn new() -> Self {
        Self(false)
    }

    /// Writes the separator of one more pair.
    pub(super) fn write(&mut self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char(if self.0 { '&' } else { '?' })?;
        self.0 = true;
        Ok(())
    }
}

/// Writes the size and the page of one list, each with its parameter: `limit` when the address
/// carries one, then `page` above 1 (web-api.md List pages, Size in addresses).
///
/// # Errors
///
/// The error of the formatter.
pub(super) fn write_place(
    f: &mut fmt::Formatter<'_>,
    separator: &mut Separator,
    (limit_name, limit): (&str, Option<u16>),
    (page_name, page): (&str, u32),
) -> fmt::Result {
    if let Some(limit) = limit {
        separator.write(f)?;
        write!(f, "{limit_name}={limit}")?;
    }
    if page > 1 {
        separator.write(f)?;
        write!(f, "{page_name}={page}")?;
    }
    Ok(())
}

/// The address of a list shown on its own page:
/// `path?<query>&order=<order>&limit=<limit>&page=<page>`, each part only when present (web-api.md List pages and Work Item filter, Canonical form).
#[derive(Debug, Clone, Copy)]
pub struct ListAddress<P, Q> {
    /// The path of the list page.
    pub path: P,
    /// The parameters every page link keeps besides the order: the canonical filter of the
    /// Work Item list, `all=1` of the board list, empty otherwise.
    pub query: Q,
    /// The order the address carries.
    pub order: Option<ListOrder>,
    /// The page size the address carries.
    pub limit: Option<u16>,
}

impl<P: fmt::Display + Copy, Q: QueryText + Copy> PageAddress for ListAddress<P, Q> {
    fn write(&self, page: u32, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.path)?;
        let mut separator = Separator::new();
        if !self.query.is_empty() {
            separator.write(f)?;
            write!(f, "{}", self.query)?;
        }
        if let Some(order) = self.order {
            separator.write(f)?;
            write!(f, "order={}", order.as_param())?;
        }
        write_place(f, &mut separator, ("limit", self.limit), ("page", page))
    }

    fn with_limit(self, limit: u16) -> Self {
        Self {
            limit: Some(limit),
            ..self
        }
    }
}

/// The address of the first page of the list.
impl<P: fmt::Display + Copy, Q: QueryText + Copy> fmt::Display for ListAddress<P, Q> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write(1, f)
    }
}

/// The address of one page of a list, as a [`fmt::Display`].
#[derive(Debug, Clone, Copy)]
pub struct Href<A> {
    address: A,
    page: u32,
}

/// The address of the page `page` under `address`.
#[must_use]
pub const fn href<A: PageAddress>(address: A, page: u32) -> Href<A> {
    Href { address, page }
}

impl<A: PageAddress> fmt::Display for Href<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.address.write(self.page, f)
    }
}

/// One entry of the page control between the previous and next controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageEntry {
    /// A page number.
    Number(u32),
    /// Page numbers left out: at least two (FR-PLT-028).
    Ellipsis,
}

/// The pagination block of a list (architecture.md, Pagination block).
#[derive(Debug, Clone, Copy)]
pub struct PageBlock<A> {
    /// The accessible name of the `nav`.
    pub label: &'static str,
    /// The records of the whole list, under its filter (FR-PLT-029).
    pub total: u32,
    /// The page shown, 1-based.
    pub page: u32,
    /// The records of a page: the limit applied to the list, [`ResultPage::limit`].
    pub limit: u16,
    /// The addresses of the pages.
    pub address: A,
    /// The section the links replace in place; `None` for plain links.
    pub swap: Option<Swap<A>>,
}

/// How the page and size links of a block replace the section that holds the list, instead of loading the
/// page (web-api.md List pages, Drawer; FR-VIEW-083).
#[derive(Debug, Clone, Copy)]
pub struct Swap<A> {
    /// The addresses requested, without a fragment.
    pub address: A,
    /// The id of the section replaced.
    pub target: &'static str,
    /// The address answers with the whole page, from which the section is taken, and becomes the
    /// address of the page shown; otherwise it answers with the section alone.
    pub from_page: bool,
}

impl<P: fmt::Display + Copy, Q: QueryText + Copy> PageBlock<ListAddress<P, Q>> {
    /// The block of the list of which `shown` is a page, on its own page at `path`, whose links
    /// keep `query` and the order and the page size of `at`.
    #[must_use]
    pub const fn list<T>(path: P, query: Q, at: ListAt, shown: &ResultPage<T>) -> Self {
        Self {
            label: "Pagination",
            total: shown.total,
            page: at.page,
            limit: shown.limit,
            address: ListAddress {
                path,
                query,
                order: at.order,
                limit: at.limit,
            },
            swap: None,
        }
    }
}

impl<A: PageAddress> PageBlock<A> {
    /// The number of pages, 0 for an empty list.
    #[must_use]
    pub const fn pages(&self) -> u32 {
        page_count(self.total, self.limit)
    }

    /// The summary: `120 records, 2 pages`, each noun singular for 1 only.
    #[must_use]
    pub const fn summary(&self) -> Summary {
        Summary {
            total: self.total,
            pages: self.pages(),
        }
    }

    /// The previous page; `None` on the first page and for an empty list (FR-PLT-031).
    #[must_use]
    pub fn previous(&self) -> Option<u32> {
        (self.page > 1 && self.total > 0).then(|| self.page - 1)
    }

    /// The next page; `None` on the last page and for an empty list (FR-PLT-031).
    #[must_use]
    pub fn next(&self) -> Option<u32> {
        (self.page < self.pages()).then(|| self.page + 1)
    }

    /// The entries of the page control: every page up to seven, otherwise the first, the last
    /// and the pages about the current one, always seven entries, each ellipsis standing for at
    /// least two pages (architecture.md Pagination block, Page numbers).
    #[must_use]
    pub fn entries(&self) -> [Option<PageEntry>; ENTRIES as usize] {
        use PageEntry::{Ellipsis, Number};
        let (p, n) = (self.page, self.pages());
        if n <= ENTRIES {
            let mut number = 0;
            return std::array::from_fn(|_| {
                number += 1;
                (number <= n).then_some(Number(number))
            });
        }
        let entries = if p <= 4 {
            [
                Number(1),
                Number(2),
                Number(3),
                Number(4),
                Number(5),
                Ellipsis,
                Number(n),
            ]
        } else if p >= n - 3 {
            [
                Number(1),
                Ellipsis,
                Number(n - 4),
                Number(n - 3),
                Number(n - 2),
                Number(n - 1),
                Number(n),
            ]
        } else {
            [
                Number(1),
                Ellipsis,
                Number(p - 1),
                Number(p),
                Number(p + 1),
                Ellipsis,
                Number(n),
            ]
        };
        entries.map(Some)
    }

    /// The page sizes of the menu, ascending: those offered, and the one applied when it is
    /// another (FR-PLT-039).
    #[must_use]
    pub fn sizes(&self) -> [Option<u16>; SIZES] {
        let mut sizes = [self.limit; SIZES];
        sizes[1..].copy_from_slice(&PAGE_SIZES);
        sizes.sort_unstable();
        std::array::from_fn(|i| (i == 0 || sizes[i] != sizes[i - 1]).then_some(sizes[i]))
    }

    /// The address of the page `page`.
    #[must_use]
    pub const fn href(&self, page: &u32) -> Href<A> {
        href(self.address, *page)
    }

    /// The address of the first page with the page size `limit` (FR-PLT-040).
    #[must_use]
    pub fn size_href(&self, limit: &u16) -> Href<A> {
        href(self.address.with_limit(*limit), 1)
    }

    /// What a link to the page `page` requests to replace the section in place.
    #[must_use]
    pub fn swap_href(&self, page: &u32) -> Option<Swap<Href<A>>> {
        self.swap.map(|swap| swap.to(href(swap.address, *page)))
    }

    /// What the link of the page size `limit` requests to replace the section in place.
    #[must_use]
    pub fn swap_size_href(&self, limit: &u16) -> Option<Swap<Href<A>>> {
        self.swap
            .map(|swap| swap.to(href(swap.address.with_limit(*limit), 1)))
    }
}

impl<A> Swap<A> {
    /// The same replacement, from the address `address`.
    fn to<B>(self, address: B) -> Swap<B> {
        Swap {
            address,
            target: self.target,
            from_page: self.from_page,
        }
    }
}

/// The summary of a [`PageBlock`], as a [`fmt::Display`] (FR-PLT-029).
#[derive(Debug, Clone, Copy)]
pub struct Summary {
    total: u32,
    pages: u32,
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let plural = |n: u32| if n == 1 { "" } else { "s" };
        let Self { total, pages } = *self;
        write!(
            f,
            "{total} record{}, {pages} page{}",
            plural(total),
            plural(pages)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The records of a page in these tests: a size of its own, so that no other one is assumed.
    const SIZE: u16 = 50;

    fn sized(
        page: u32,
        total: u32,
        limit: u16,
    ) -> PageBlock<ListAddress<&'static str, &'static str>> {
        let shown = ResultPage::<()> {
            items: Vec::new(),
            total,
            limit,
            offset: 0,
            order: None,
        };
        let at = ListAt {
            page,
            ..ListAt::FIRST
        };
        PageBlock::list("/x", "", at, &shown)
    }

    fn block(page: u32, total: u32) -> PageBlock<ListAddress<&'static str, &'static str>> {
        sized(page, total, SIZE)
    }

    fn entries(page: u32, pages: u32) -> Vec<PageEntry> {
        block(page, pages * u32::from(SIZE))
            .entries()
            .into_iter()
            .flatten()
            .collect()
    }

    fn shown(page: u32, pages: u32) -> String {
        entries(page, pages)
            .iter()
            .map(|entry| match entry {
                PageEntry::Number(n) => n.to_string(),
                PageEntry::Ellipsis => "…".to_owned(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// FR-PLT-028: every page of every list of up to 30 pages.
    #[test]
    fn the_page_numbers_hold_the_first_the_last_and_the_current_page() {
        for pages in 1..=30 {
            for page in 1..=pages {
                let what = format!("page {page} of {pages}");
                let entries = entries(page, pages);
                assert!(entries.len() <= 7, "{what}");
                assert_eq!(entries.first(), Some(&PageEntry::Number(1)), "{what}");
                assert_eq!(entries.last(), Some(&PageEntry::Number(pages)), "{what}");
                assert!(entries.contains(&PageEntry::Number(page)), "{what}");
                let mut last = 0;
                let mut skipped = false;
                for entry in entries {
                    match entry {
                        PageEntry::Number(n) if skipped => {
                            assert!(n - last > 2, "{what}: an ellipsis for one page");
                            (last, skipped) = (n, false);
                        }
                        PageEntry::Number(n) => {
                            assert_eq!(n, last + 1, "{what}: a page left out in silence");
                            last = n;
                        }
                        PageEntry::Ellipsis => skipped = true,
                    }
                }
            }
        }
    }

    #[test]
    fn the_page_numbers_of_the_documented_cases() {
        for (page, pages, want) in [
            (1, 7, "1 2 3 4 5 6 7"),
            (4, 8, "1 2 3 4 5 … 8"),
            (5, 8, "1 … 4 5 6 7 8"),
            (5, 9, "1 … 4 5 6 … 9"),
            (10, 20, "1 … 9 10 11 … 20"),
            (3, 12, "1 2 3 4 5 … 12"),
        ] {
            assert_eq!(shown(page, pages), want, "page {page} of {pages}");
        }
        assert_eq!(shown(1, 0), "");
    }

    /// FR-PLT-029, FR-PLT-031.
    #[test]
    fn the_summary_and_the_controls_at_the_ends() {
        for (total, want) in [
            (0, "0 records, 0 pages"),
            (1, "1 record, 1 page"),
            (50, "50 records, 1 page"),
            (51, "51 records, 2 pages"),
            (1_000, "1000 records, 20 pages"),
        ] {
            assert_eq!(block(1, total).summary().to_string(), want);
        }
        let ends = |page, total| (block(page, total).previous(), block(page, total).next());
        assert_eq!(ends(1, 0), (None, None));
        assert_eq!(ends(1, 50), (None, None));
        assert_eq!(ends(1, 120), (None, Some(2)));
        assert_eq!(ends(2, 120), (Some(1), Some(3)));
        assert_eq!(ends(3, 120), (Some(2), None));
    }

    /// FR-PLT-032, at both ends of the numbers too.
    #[test]
    fn a_page_beyond_the_last_is_the_last() {
        for (page, total, want) in [
            (1, 0, None),
            (2, 0, Some(1)),
            (1, 50, None),
            (2, 50, Some(1)),
            (2, 51, None),
            (3, 51, Some(2)),
            (u32::MAX, 120, Some(3)),
            (u32::MAX, u32::MAX, Some(85_899_346)),
        ] {
            let found = beyond(page, total, SIZE);
            assert_eq!(found, want, "page {page} of {total} records");
        }
        // The same page exists or not by the size applied.
        assert_eq!(beyond(2, 120, 100), None);
        assert_eq!(beyond(2, 120, 1_000), Some(1));
        assert_eq!(beyond(u32::MAX, u32::MAX, 1), None);
    }

    /// FR-PLT-029, FR-PLT-039: the pages follow the size applied, and the menu holds it.
    #[test]
    fn the_sizes_of_the_menu_and_the_pages_of_each() {
        for (limit, pages, want) in [
            (50, 24, &[50, 100, 500, 1_000][..]),
            (100, 12, &[50, 100, 500, 1_000]),
            (1_000, 2, &[50, 100, 500, 1_000]),
            (1, 1_200, &[1, 50, 100, 500, 1_000]),
            (75, 16, &[50, 75, 100, 500, 1_000]),
            (999, 2, &[50, 100, 500, 999, 1_000]),
        ] {
            let block = sized(1, 1_200, limit);
            assert_eq!(block.pages(), pages, "{limit}");
            let sizes: Vec<u16> = block.sizes().into_iter().flatten().collect();
            assert_eq!(sizes, want, "{limit}");
        }
    }

    #[test]
    fn an_address_keeps_its_parameters_in_canonical_order() {
        let address = |query, order| ListAddress {
            path: "/p",
            query,
            order,
            limit: None,
        };
        let at = |query, order, page| href(address(query, order), page).to_string();
        assert_eq!(at("", None, 1), "/p");
        assert_eq!(at("", None, 2), "/p?page=2");
        assert_eq!(at("", Some(ListOrder::Desc), 1), "/p?order=desc");
        assert_eq!(
            at("all=1", Some(ListOrder::Asc), 3),
            "/p?all=1&order=asc&page=3"
        );
        let sized = address("all=1", Some(ListOrder::Asc)).with_limit(100);
        assert_eq!(
            href(sized, 3).to_string(),
            "/p?all=1&order=asc&limit=100&page=3"
        );
        assert_eq!(sized.to_string(), "/p?all=1&order=asc&limit=100");
        assert_eq!(
            href(sized.with_limit(50), 1).to_string(),
            "/p?all=1&order=asc&limit=50"
        );
    }
}
