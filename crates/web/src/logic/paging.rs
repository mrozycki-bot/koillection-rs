//! Loading of lists that the server returns in pages.

use std::collections::HashSet;
use std::future::Future;

use koillection_shared::{
    AlbumDto, CollectionDto, ItemDto, LoanDto, PhotoDto, TagDto, WishlistDto,
};

use crate::logic::format::format_count;
use crate::logic::name_filter::filter_by_name;

/// Entries per request in lists with "Load more" and in lists that are loaded completely.
pub const PAGE_SIZE: usize = 200;

/// Entries of one page and the number of entries on all pages.
#[derive(Debug, Clone, PartialEq)]
pub struct Page<T> {
    pub entries: Vec<T>,
    pub total: usize,
}

impl<T> Page<T> {
    /// A list that is loaded as a whole.
    pub fn whole(entries: Vec<T>) -> Self {
        Self {
            total: entries.len(),
            entries,
        }
    }
}

/// Something that a [`PagedList`] can recognize when it is loaded twice.
pub trait Entry {
    fn id(&self) -> &str;
}

macro_rules! impl_entry {
    ($($dto:ty),+) => {
        $(impl Entry for $dto {
            fn id(&self) -> &str {
                &self.id
            }
        })+
    };
}

impl_entry!(
    AlbumDto,
    CollectionDto,
    ItemDto,
    LoanDto,
    PhotoDto,
    TagDto,
    WishlistDto
);

/// Permission to load one page. Its answer is ignored once the list was loaded anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket {
    run: u32,
    page: usize,
}

impl Ticket {
    /// The page to load, counted from 1.
    pub fn page(self) -> usize {
        self.page
    }
}

/// A list that grows with "Load more", in pages of [`PAGE_SIZE`].
#[derive(Debug, Clone, PartialEq)]
pub struct PagedList<T> {
    entries: Vec<T>,
    total: usize,
    pages: usize,
    loading: bool,
    error: Option<String>,
    run: u32,
}

impl<T> Default for PagedList<T> {
    /// A list that waits for its first page.
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            total: 0,
            pages: 0,
            loading: true,
            error: None,
            run: 0,
        }
    }
}

impl<T: Entry> PagedList<T> {
    /// Forgets all entries, for example because the sorting has changed or an entry was deleted.
    pub fn restart(&mut self) -> Ticket {
        *self = Self {
            run: self.run.wrapping_add(1),
            ..Self::default()
        };
        self.next_ticket()
    }

    /// `None` while a page is loading, so that quick clicks load it only once, and at the end.
    pub fn request_more(&mut self) -> Option<Ticket> {
        if self.loading || !(self.has_more() || self.first_page_failed()) {
            return None;
        }
        self.loading = true;
        self.error = None;
        Some(self.next_ticket())
    }

    /// Adds a loaded page. A failed page keeps the entries and can be requested again.
    pub fn finish(&mut self, ticket: Ticket, result: Result<Page<T>, String>) {
        if !self.loading || ticket != self.next_ticket() {
            return;
        }
        self.loading = false;
        match result {
            Ok(page) => {
                self.pages = ticket.page;
                self.total = page.total;
                // An entry added elsewhere moves the others, so the page may repeat the last ones.
                let known: HashSet<&str> = self.entries.iter().map(Entry::id).collect();
                let new: Vec<T> = page
                    .entries
                    .into_iter()
                    .filter(|entry| !known.contains(entry.id()))
                    .collect();
                self.entries.extend(new);
            }
            Err(err) => self.error = Some(err),
        }
    }

    fn next_ticket(&self) -> Ticket {
        Ticket {
            run: self.run,
            page: self.pages + 1,
        }
    }

    pub fn entries(&self) -> &[T] {
        &self.entries
    }

    /// Number of entries including those on further pages, once it is known.
    pub fn total(&self) -> Option<usize> {
        (self.pages > 0).then(|| self.total.max(self.entries.len()))
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn has_more(&self) -> bool {
        self.pages > 0 && self.pages * PAGE_SIZE < self.total
    }

    /// True if there is nothing to show, not even an error.
    pub fn is_known_empty(&self) -> bool {
        self.pages > 0 && self.entries.is_empty()
    }

    fn first_page_failed(&self) -> bool {
        self.pages == 0 && self.error.is_some()
    }

    /// `Showing 200 of 1,240`, for lists that have more than one page.
    pub fn progress_text(&self) -> Option<String> {
        let total = self.total().filter(|total| *total > PAGE_SIZE)?;
        Some(format!(
            "Showing {} of {}",
            format_count(self.entries.len()),
            format_count(total)
        ))
    }
}

/// Number of the last page, at least 1.
pub fn last_page(total: usize, page_size: usize) -> usize {
    total.div_ceil(page_size).max(1)
}

/// The page numbers to offer below a list, with `None` for a gap. Like PHP's `Paginator` this is
/// the first page, the last one and three around the current page. Empty for a single page.
pub fn page_numbers(current: usize, last: usize) -> Vec<Option<usize>> {
    const MAX_SHOWN: usize = 5;
    if last <= 1 {
        return Vec::new();
    }
    if last <= MAX_SHOWN {
        return (1..=last).map(Some).collect();
    }
    let start = current.saturating_sub(1).clamp(2, last - 3);
    let end = start + 2;
    let mut numbers = vec![Some(1)];
    if start > 2 {
        numbers.push(None);
    }
    numbers.extend((start..=end).map(Some));
    if end < last - 1 {
        numbers.push(None);
    }
    numbers.push(Some(last));
    numbers
}

/// Fetches pages, counted from 1, until one has fewer than `page_size` entries. Fails if any page
/// fails, so that a partial list is never taken for the whole one.
pub async fn fetch_all_pages<T, F>(
    page_size: usize,
    mut fetch_page: impl FnMut(usize) -> F,
) -> Result<Vec<T>, String>
where
    F: Future<Output = Result<Vec<T>, String>>,
{
    let mut all = Vec::new();
    for page in 1.. {
        let entries = fetch_page(page).await?;
        let is_last = entries.len() < page_size;
        all.extend(entries);
        if is_last {
            break;
        }
    }
    Ok(all)
}

/// One page of the entries whose name contains `filter`, for lists that the server cannot filter.
/// With a filter, this loads all pages.
pub async fn filtered_page<T, F>(
    filter: String,
    page: usize,
    name: fn(&T) -> &str,
    fetch_page: impl Fn(usize) -> F,
) -> Result<Page<T>, String>
where
    T: Clone,
    F: Future<Output = Result<Page<T>, String>>,
{
    if filter.is_empty() {
        return fetch_page(page).await;
    }
    let mut all = Vec::new();
    for number in 1.. {
        let loaded = fetch_page(number).await?;
        all.extend(loaded.entries);
        if number >= last_page(loaded.total, PAGE_SIZE) {
            break;
        }
    }
    let found = filter_by_name(&all, name, &filter);
    Ok(Page {
        total: found.len(),
        entries: found
            .into_iter()
            .skip((page - 1) * PAGE_SIZE)
            .take(PAGE_SIZE)
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::ready;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    impl Entry for String {
        fn id(&self) -> &str {
            self
        }
    }

    /// The page that a server with the entries `0..total` returns.
    fn page_of(total: usize, page: usize) -> Page<String> {
        let entries = (0..total).skip((page - 1) * PAGE_SIZE).take(PAGE_SIZE);
        Page {
            entries: entries.map(|i| i.to_string()).collect(),
            total,
        }
    }

    fn first_page(total: usize) -> PagedList<String> {
        let mut list = PagedList::default();
        let ticket = list.restart();
        list.finish(ticket, Ok(page_of(total, ticket.page())));
        list
    }

    fn load_more(list: &mut PagedList<String>, total: usize) {
        let ticket = list.request_more().expect("more entries");
        list.finish(ticket, Ok(page_of(total, ticket.page())));
    }

    #[test]
    fn more_is_offered_only_if_entries_are_left() {
        for total in [0, 1, 199, 200] {
            let mut list = first_page(total);
            assert_eq!(list.entries().len(), total);
            assert_eq!(list.request_more(), None, "{total} entries");
            assert_eq!(list.progress_text(), None);
            assert_eq!(list.is_known_empty(), total == 0);
        }

        let mut list = first_page(201);
        assert_eq!(list.progress_text().unwrap(), "Showing 200 of 201");
        load_more(&mut list, 201);
        assert_eq!(list.progress_text().unwrap(), "Showing 201 of 201");
        assert_eq!(list.request_more(), None);

        let mut list = first_page(1240);
        assert_eq!(list.progress_text().unwrap(), "Showing 200 of 1,240");
        while list.has_more() {
            load_more(&mut list, 1240);
        }
        let expected: Vec<String> = (0..1240).map(|i| i.to_string()).collect();
        assert_eq!(list.entries(), expected);
    }

    #[test]
    fn quick_clicks_load_a_page_once() {
        let mut list = first_page(600);
        let ticket = list.request_more().unwrap();
        assert_eq!(list.request_more(), None);
        list.finish(ticket, Ok(page_of(600, 2)));
        list.finish(ticket, Ok(page_of(600, 2)));
        assert_eq!(list.entries().len(), 400);
        assert_eq!(list.request_more().unwrap().page(), 3);
    }

    #[test]
    fn a_failed_page_keeps_the_entries_and_can_be_repeated() {
        let mut list = first_page(201);
        let ticket = list.request_more().unwrap();
        list.finish(ticket, Err("Disk is on fire".to_string()));
        assert_eq!(list.entries().len(), 200);
        assert_eq!(list.error(), Some("Disk is on fire"));

        load_more(&mut list, 201);
        assert_eq!(list.entries().len(), 201);
        assert_eq!(list.error(), None);
    }

    #[test]
    fn a_failed_first_page_is_not_an_empty_list() {
        let mut list = PagedList::default();
        let ticket = list.restart();
        list.finish(ticket, Err("Disk is on fire".to_string()));
        assert!(!list.is_known_empty());
        load_more(&mut list, 0);
        assert!(list.is_known_empty());
    }

    #[test]
    fn answers_from_before_a_restart_are_ignored() {
        let mut list = first_page(600);
        let old = list.request_more().unwrap();
        let new = list.restart();
        list.finish(old, Ok(page_of(600, 2)));
        assert!(list.is_loading());
        assert!(list.entries().is_empty());
        list.finish(new, Ok(page_of(1, 1)));
        list.finish(old, Err("Too late".to_string()));
        assert_eq!((list.entries().len(), list.error()), (1, None));
    }

    #[test]
    fn entries_that_moved_to_the_next_page_are_not_repeated() {
        let mut list = first_page(201);
        let ticket = list.request_more().unwrap();
        let moved = Page {
            entries: vec!["199".to_string(), "200".to_string()],
            total: 202,
        };
        list.finish(ticket, Ok(moved));
        assert_eq!(list.entries().len(), 201);
        assert_eq!(list.entries().last().unwrap(), "200");
    }

    #[test]
    fn the_last_page_is_never_empty() {
        for (total, last) in [(0, 1), (1, 1), (50, 1), (51, 2), (100, 2), (101, 3)] {
            assert_eq!(last_page(total, 50), last, "{total} entries");
        }
    }

    #[test]
    fn page_numbers_surround_the_current_page() {
        let shown = |current, last| {
            let numbers = page_numbers(current, last);
            let texts: Vec<String> = numbers
                .into_iter()
                .map(|n| n.map_or("...".to_string(), |n| n.to_string()))
                .collect();
            texts.join(" ")
        };
        assert_eq!(shown(1, 1), "");
        assert_eq!(shown(2, 2), "1 2");
        assert_eq!(shown(3, 5), "1 2 3 4 5");
        assert_eq!(shown(1, 6), "1 2 3 4 ... 6");
        assert_eq!(shown(3, 6), "1 2 3 4 ... 6");
        assert_eq!(shown(4, 6), "1 ... 3 4 5 6");
        assert_eq!(shown(6, 6), "1 ... 3 4 5 6");
        assert_eq!(shown(5, 10), "1 ... 4 5 6 ... 10");
        assert_eq!(shown(9, 10), "1 ... 7 8 9 10");
        assert_eq!(shown(10, 10), "1 ... 7 8 9 10");
    }

    /// Loads `total` entries in pages of 200. Also returns the number of requested pages.
    fn load(total: usize, failing_page: Option<usize>) -> (Result<Vec<usize>, String>, usize) {
        let mut requests = 0;
        let result = run(fetch_all_pages(200, |page| {
            requests += 1;
            ready(if Some(page) == failing_page {
                Err("Disk is on fire".to_string())
            } else {
                Ok((0..total).skip((page - 1) * 200).take(200).collect())
            })
        }));
        (result, requests)
    }

    fn run<T>(work: impl Future<Output = T>) -> T {
        match pin!(work).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(result) => result,
            Poll::Pending => unreachable!("all pages are ready"),
        }
    }

    #[test]
    fn all_entries_are_loaded_around_the_page_size() {
        for (total, pages) in [(0, 1), (199, 1), (200, 2), (201, 2), (400, 3)] {
            let (result, requests) = load(total, None);
            assert_eq!(result.unwrap(), (0..total).collect::<Vec<_>>());
            assert_eq!(requests, pages, "{total} entries");
        }
    }

    #[test]
    fn one_failed_page_fails_the_whole_list() {
        for page in [1, 2] {
            assert_eq!(load(201, Some(page)).0, Err("Disk is on fire".to_string()));
        }
    }

    #[test]
    fn a_filter_searches_all_pages() {
        let find = |filter: &str, page| {
            let filter = filter.to_string();
            run(filtered_page(
                filter,
                page,
                |name: &String| name,
                |page| ready(Ok(page_of(450, page))),
            ))
            .unwrap()
        };
        // Without a filter, only the requested page is loaded
        assert_eq!(find("", 2), page_of(450, 2));

        let on_the_last_page = find("449", 1);
        assert_eq!(on_the_last_page.entries, ["449"]);
        assert_eq!(on_the_last_page.total, 1);
        assert_eq!(find("no such name", 1).total, 0);

        // The entries around the end of the first page of results
        let matching = || (0..2100).map(|i| i.to_string()).filter(|i| i.contains('4'));
        let find_page = |page| {
            run(filtered_page(
                "4".to_string(),
                page,
                |name: &String| name,
                |page| ready(Ok(page_of(2100, page))),
            ))
            .unwrap()
        };
        let mut found = find_page(1).entries;
        assert_eq!(found.len(), PAGE_SIZE);
        found.extend((2..=4).flat_map(|page| find_page(page).entries));
        assert_eq!(found, matching().collect::<Vec<_>>());
        assert_eq!(find_page(1).total, matching().count());
    }

    #[test]
    fn a_failed_page_is_not_a_missing_name() {
        let result = run(filtered_page(
            "449".to_string(),
            1,
            |name: &String| name,
            |page| {
                ready(match page {
                    1 => Ok(page_of(450, 1)),
                    _ => Err("Disk is on fire".to_string()),
                })
            },
        ));
        assert_eq!(result, Err("Disk is on fire".to_string()));
    }
}
