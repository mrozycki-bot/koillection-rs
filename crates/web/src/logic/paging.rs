//! Loading of lists that the server returns in pages.

use std::future::Future;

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::ready;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    /// Loads `total` entries in pages of 200. Also returns the number of requested pages.
    fn load(total: usize, failing_page: Option<usize>) -> (Result<Vec<usize>, String>, usize) {
        let mut requests = 0;
        let result = {
            let all = pin!(fetch_all_pages(200, |page| {
                requests += 1;
                ready(if Some(page) == failing_page {
                    Err("Disk is on fire".to_string())
                } else {
                    Ok((0..total).skip((page - 1) * 200).take(200).collect())
                })
            }));
            match all.poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Ready(result) => result,
                Poll::Pending => unreachable!("all pages are ready"),
            }
        };
        (result, requests)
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
}
