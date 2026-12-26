//! Sentences that tell what a deletion removes.

use koillection_shared::{
    AlbumDeleteImpactDto, CollectionDeleteImpactDto, UnusedTagsDto, WishlistDeleteImpactDto,
};

/// `1 item`, `2 items`, or `None` for zero.
fn counted(count: i64, singular: &str, plural: &str) -> Option<String> {
    match count {
        0 => None,
        1 => Some(format!("1 {singular}")),
        _ => Some(format!("{count} {plural}")),
    }
}

fn impact_text(kind: &str, nested: Option<String>, contents: Option<String>) -> String {
    let parts: Vec<String> = nested.into_iter().chain(contents).collect();
    if parts.is_empty() {
        format!("This {kind} is empty.")
    } else {
        format!("This also deletes {}.", parts.join(" and "))
    }
}

pub fn collection_impact_text(impact: &CollectionDeleteImpactDto) -> String {
    impact_text(
        "collection",
        counted(
            impact.subcollections as i64,
            "subcollection",
            "subcollections",
        ),
        counted(impact.items, "item", "items"),
    )
}

pub fn wishlist_impact_text(impact: &WishlistDeleteImpactDto) -> String {
    impact_text(
        "wishlist",
        counted(impact.subwishlists as i64, "sub-wishlist", "sub-wishlists"),
        counted(impact.wishes, "wish", "wishes"),
    )
}

pub fn album_impact_text(impact: &AlbumDeleteImpactDto) -> String {
    impact_text(
        "album",
        counted(impact.subalbums as i64, "sub-album", "sub-albums"),
        counted(impact.photos, "photo", "photos"),
    )
}

pub fn unused_tags_text(unused: &UnusedTagsDto) -> String {
    match counted(unused.count, "unused tag", "unused tags") {
        Some(tags) => format!("This deletes {tags}."),
        None => "There are no unused tags.".to_string(),
    }
}

/// `None` as long as the number of items is not known.
pub fn tag_text(items: Option<i64>) -> String {
    match items {
        Some(0) => "No item has this tag.".to_string(),
        Some(1) => "1 item loses this tag. The item stays.".to_string(),
        Some(items) => format!("{items} items lose this tag. The items stay."),
        None => "All items lose this tag. The items stay.".to_string(),
    }
}

/// `None` if the number of tags is not known.
pub fn tag_category_text(tags: Option<usize>) -> String {
    match tags {
        Some(0) => "No tag is in it.".to_string(),
        Some(1) => "Its tag stays, without a category.".to_string(),
        Some(tags) => format!("Its {tags} tags stay, without a category."),
        None => "Its tags stay, without a category.".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collection_text(subcollections: usize, items: i64) -> String {
        collection_impact_text(&CollectionDeleteImpactDto {
            subcollections,
            items,
        })
    }

    fn wishlist_text(subwishlists: usize, wishes: i64) -> String {
        wishlist_impact_text(&WishlistDeleteImpactDto {
            subwishlists,
            wishes,
        })
    }

    fn album_text(subalbums: usize, photos: i64) -> String {
        album_impact_text(&AlbumDeleteImpactDto { subalbums, photos })
    }

    #[test]
    fn impact_texts_use_singular_and_plural() {
        assert_eq!(
            collection_text(1, 12),
            "This also deletes 1 subcollection and 12 items."
        );
        assert_eq!(
            wishlist_text(2, 1),
            "This also deletes 2 sub-wishlists and 1 wish."
        );
        assert_eq!(
            album_text(1, 2),
            "This also deletes 1 sub-album and 2 photos."
        );
    }

    #[test]
    fn impact_texts_leave_out_zero_counts() {
        assert_eq!(collection_text(0, 3), "This also deletes 3 items.");
        assert_eq!(collection_text(2, 0), "This also deletes 2 subcollections.");
        assert_eq!(wishlist_text(0, 1), "This also deletes 1 wish.");
        assert_eq!(album_text(1, 0), "This also deletes 1 sub-album.");
    }

    #[test]
    fn impact_texts_say_when_nothing_is_inside() {
        assert_eq!(collection_text(0, 0), "This collection is empty.");
        assert_eq!(wishlist_text(0, 0), "This wishlist is empty.");
        assert_eq!(album_text(0, 0), "This album is empty.");
    }

    #[test]
    fn tags_and_categories_name_what_loses_them() {
        assert_eq!(tag_text(Some(0)), "No item has this tag.");
        assert_eq!(tag_text(Some(1)), "1 item loses this tag. The item stays.");
        assert_eq!(
            tag_text(Some(34)),
            "34 items lose this tag. The items stay."
        );
        assert_eq!(tag_text(None), "All items lose this tag. The items stay.");
        assert_eq!(tag_category_text(Some(0)), "No tag is in it.");
        assert_eq!(
            tag_category_text(Some(1)),
            "Its tag stays, without a category."
        );
        assert_eq!(
            tag_category_text(Some(2)),
            "Its 2 tags stay, without a category."
        );
        assert_eq!(
            tag_category_text(None),
            "Its tags stay, without a category."
        );
    }

    #[test]
    fn unused_tags_text_names_the_count() {
        let text = |count| unused_tags_text(&UnusedTagsDto { count });
        assert_eq!(text(0), "There are no unused tags.");
        assert_eq!(text(1), "This deletes 1 unused tag.");
        assert_eq!(text(2), "This deletes 2 unused tags.");
    }
}
