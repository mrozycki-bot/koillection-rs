use std::collections::{HashMap, HashSet};

use sqlx::PgPool;

use crate::api::error::ApiError;

/// A user's table whose rows form a tree through `parent_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeTable {
    Collection,
    Wishlist,
    Album,
}

impl TreeTable {
    fn nodes_query(self) -> &'static str {
        match self {
            Self::Collection => "SELECT id, parent_id FROM koi_collection WHERE owner_id = $1",
            Self::Wishlist => "SELECT id, parent_id FROM koi_wishlist WHERE owner_id = $1",
            Self::Album => "SELECT id, parent_id FROM koi_album WHERE owner_id = $1",
        }
    }
}

/// Returns `root` and all its descendants, every parent before its children, or `None` if `root`
/// is not among the `(id, parent id)` nodes. Reverse the result to delete children first.
pub fn collect_subtree(
    nodes: impl IntoIterator<Item = (String, Option<String>)>,
    root: &str,
) -> Option<Vec<String>> {
    let mut children: HashMap<String, Vec<String>> = HashMap::new();
    let mut root_found = false;
    for (id, parent_id) in nodes {
        let id = id.trim();
        root_found |= id == root;
        if let Some(parent) = parent_id
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            children
                .entry(parent.to_string())
                .or_default()
                .push(id.to_string());
        }
    }
    if !root_found {
        return None;
    }

    let mut subtree = Vec::new();
    let mut seen = HashSet::new();
    let mut stack = vec![root.to_string()];
    while let Some(id) = stack.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        if let Some(kids) = children.get(&id) {
            stack.extend(kids.iter().cloned());
        }
        subtree.push(id);
    }
    Some(subtree)
}

/// Loads the ids that deleting `root` removes from `table`: `root` itself and all its descendants.
/// Responds with 404 if `root` does not exist or belongs to someone else.
pub async fn fetch_owned_subtree(
    pool: &PgPool,
    table: TreeTable,
    owner_id: &str,
    root: &str,
) -> Result<Vec<String>, ApiError> {
    let nodes: Vec<(String, Option<String>)> = sqlx::query_as(table.nodes_query())
        .bind(owner_id)
        .fetch_all(pool)
        .await
        .map_err(|err| ApiError::internal(format!("Database error: {err}")))?;
    collect_subtree(nodes, root).ok_or_else(|| ApiError::not_found("Not Found"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, parent: Option<&str>) -> (String, Option<String>) {
        (id.to_string(), parent.map(ToString::to_string))
    }

    #[test]
    fn collects_all_levels_with_parents_first() {
        let nodes = [
            node("grandchild", Some("child")),
            node("child", Some("root")),
            node("other", None),
            node("root", None),
            node("second child", Some("root")),
            node("other child", Some("other")),
        ];
        let subtree = collect_subtree(nodes, "root").unwrap();

        let position = |id: &str| subtree.iter().position(|s| s == id);
        assert_eq!(subtree.len(), 4);
        assert_eq!(position("root"), Some(0));
        assert!(position("child") < position("grandchild"));
        assert!(position("second child").is_some());
    }

    #[test]
    fn starts_at_the_given_node_and_ignores_its_ancestors() {
        let nodes = [node("root", None), node("child", Some("root"))];
        assert_eq!(collect_subtree(nodes, "child").unwrap(), ["child"]);
    }

    #[test]
    fn unknown_root_is_none_even_if_nodes_point_to_it() {
        let nodes = [node("child", Some("not owned"))];
        assert_eq!(collect_subtree(nodes, "not owned"), None);
    }

    #[test]
    fn trims_padded_ids_and_treats_blank_parents_as_none() {
        let nodes = [node("root  ", Some("  ")), node("child ", Some("root "))];
        assert_eq!(collect_subtree(nodes, "root").unwrap(), ["root", "child"]);
    }

    #[test]
    fn stops_at_cycles() {
        let nodes = [node("a", Some("b")), node("b", Some("a"))];
        assert_eq!(collect_subtree(nodes, "a").unwrap(), ["a", "b"]);
    }
}
