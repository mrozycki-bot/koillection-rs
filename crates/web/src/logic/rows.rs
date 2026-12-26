//! Rows of a form that the user can add and remove.

/// Every row has a key, so that it keeps its elements and the focus when others are removed.
#[derive(Clone, PartialEq)]
pub struct Rows<T> {
    rows: Vec<(u32, T)>,
    next_key: u32,
}

impl<T: Clone> Rows<T> {
    pub fn new(values: Vec<T>) -> Self {
        let next_key = values.len() as u32;
        Self {
            rows: (0..).zip(values).collect(),
            next_key,
        }
    }

    pub fn add(&mut self, value: T) {
        self.rows.push((self.next_key, value));
        self.next_key += 1;
    }

    pub fn edit(&mut self, key: u32, edit: impl FnOnce(&mut T)) {
        if let Some((_, value)) = self.rows.iter_mut().find(|(k, _)| *k == key) {
            edit(value);
        }
    }

    pub fn remove(&mut self, key: u32) {
        self.rows.retain(|(k, _)| *k != key);
    }

    pub fn last_key(&self) -> Option<u32> {
        self.rows.last().map(|(key, _)| *key)
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.rows.iter().map(|(key, value)| (*key, value))
    }

    pub fn values(&self) -> Vec<T> {
        self.rows.iter().map(|(_, value)| value.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_keep_their_keys() {
        let mut rows = Rows::new(vec!["a", "b", "c"]);
        rows.remove(1);
        rows.add("d");
        assert_eq!(
            rows.iter().collect::<Vec<_>>(),
            [(0, &"a"), (2, &"c"), (3, &"d")]
        );
        assert_eq!(rows.last_key(), Some(3));
        rows.edit(2, |value| *value = "C");
        rows.edit(1, |value| *value = "gone");
        assert_eq!(rows.values(), ["a", "C", "d"]);
    }
}
