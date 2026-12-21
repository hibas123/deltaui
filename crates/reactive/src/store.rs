//! Stores: structs whose fields are individually reactive.
//!
//! `#[derive(Store)]` (from `deltaui`) generates a `Copy` "fields" struct with one
//! [`Signal`] per field. Reading `user.name.get()` only subscribes to `name`, so changing
//! `age` does not re-run anything that only displays the name.

use std::fmt;
use std::hash::{Hash, Hasher};

use crate::owner::{Owner, batch};
use crate::signal::Signal;

/// A type that can be split into per-field signals. Usually derived.
pub trait Store: Sized + 'static {
    /// The reactive counterpart: one signal (or nested store) per field.
    type Fields: Copy + 'static;

    /// Creates the signals for `self` in the current owner.
    fn into_fields(self) -> Self::Fields;

    /// Reads all fields (subscribing to each) and reassembles the value.
    fn from_fields(fields: &Self::Fields) -> Self;

    /// Reads all fields without subscribing.
    fn from_fields_untracked(fields: &Self::Fields) -> Self;

    /// Writes all fields.
    fn set_fields(fields: &Self::Fields, value: Self);

    /// Disposes all signals of `fields`.
    fn dispose_fields(fields: Self::Fields);
}

/// Creates a store from a value: `let state = store(AppState::default());`
pub fn store<T: Store>(value: T) -> T::Fields {
    value.into_fields()
}

// --- MARK: StoreVec

/// A reactive list of stores. The list structure is one signal; every item has its own
/// field signals, so editing one item doesn't notify readers of other items.
///
/// Items are `Copy` handles with identity, so they work as keys in `for_each`.
pub struct StoreVec<T: Store> {
    items: Signal<Vec<T::Fields>>,
    owner: Option<Owner>,
}

impl<T: Store> StoreVec<T> {
    /// Creates the list in the current owner.
    pub fn new(values: Vec<T>) -> Self {
        let owner = Owner::current();
        let items = values.into_iter().map(T::into_fields).collect();
        Self {
            items: Signal::new(items),
            owner,
        }
    }

    fn create(&self, value: T) -> T::Fields {
        // Items belong to the list's owner, not to whatever effect or handler adds them.
        match self.owner {
            Some(owner) if !owner.is_disposed() => owner.with(|| value.into_fields()),
            // An unowned list must not inherit the lifetime of a temporary caller.
            _ => crate::runtime::with_runtime(|rt| rt.with_owner(None, || value.into_fields())),
        }
    }

    /// The item handles (subscribes to the list structure, not to the items' fields).
    pub fn items(&self) -> Vec<T::Fields> {
        self.items.get()
    }

    /// The item handles, without subscribing.
    pub fn items_untracked(&self) -> Vec<T::Fields> {
        self.items.get_untracked()
    }

    /// Borrows the item handles (subscribes to the list structure).
    pub fn with<R>(&self, f: impl FnOnce(&[T::Fields]) -> R) -> R {
        self.items.with(|items| f(items))
    }

    /// Number of items (reactive).
    pub fn len(&self) -> usize {
        self.items.with(Vec::len)
    }

    /// Whether the list is empty (reactive).
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The item handle at `index`.
    pub fn get(&self, index: usize) -> Option<T::Fields> {
        self.items
            .try_with(|items| items.get(index).copied())
            .flatten()
    }

    /// Appends an item and returns its handle.
    pub fn push(&self, value: T) -> T::Fields {
        self.try_push(value)
            .expect("StoreVec::push needs a live list")
    }

    /// Appends an item if the list is still available.
    pub fn try_push(&self, value: T) -> Option<T::Fields> {
        if self.items.is_disposed() {
            return None;
        }
        let fields = self.create(value);
        if self.items.try_update(|items| items.push(fields)).is_none() {
            T::dispose_fields(fields);
            return None;
        }
        Some(fields)
    }

    /// Inserts an item at `index` and returns its handle.
    #[track_caller]
    pub fn insert(&self, index: usize, value: T) -> T::Fields {
        self.try_insert(index, value)
            .expect("StoreVec::insert needs a live list and valid index")
    }

    /// Inserts at a valid position in a live, writable list.
    pub fn try_insert(&self, index: usize, value: T) -> Option<T::Fields> {
        if !self
            .items
            .try_with_untracked(|items| index <= items.len())?
        {
            return None;
        }
        let fields = self.create(value);
        if self.items.try_update(|items| {
            if index > items.len() {
                return false;
            }
            items.insert(index, fields);
            true
        }) != Some(true)
        {
            T::dispose_fields(fields);
            return None;
        }
        Some(fields)
    }

    /// Removes the item at `index` and returns its last value.
    #[track_caller]
    pub fn remove(&self, index: usize) -> T {
        self.try_remove(index)
            .expect("StoreVec::remove index out of bounds")
    }

    /// Removes an item if its index still exists. Invalid indices leave the list unchanged.
    pub fn try_remove(&self, index: usize) -> Option<T> {
        if !self.items.try_with_untracked(|items| index < items.len())? {
            return None;
        }
        batch(|| {
            let fields = self.items.try_update(|items| items.remove(index))?;
            let value = T::from_fields_untracked(&fields);
            T::dispose_fields(fields);
            Some(value)
        })
    }

    /// Keeps only the items for which `keep` returns `true`.
    pub fn retain(&self, mut keep: impl FnMut(&T::Fields) -> bool) {
        let mut removed = Vec::new();
        let current = self.items.get_untracked();
        let kept: Vec<_> = crate::owner::untrack(|| {
            current
                .into_iter()
                .filter(|item| {
                    let k = keep(item);
                    if !k {
                        removed.push(*item);
                    }
                    k
                })
                .collect()
        });
        if removed.is_empty() {
            return;
        }
        self.items.set(kept);
        for fields in removed {
            T::dispose_fields(fields);
        }
    }

    /// Removes (and disposes) all items.
    pub fn clear(&self) {
        let Some(old) = self.items.try_update(std::mem::take) else {
            return;
        };
        for fields in old {
            T::dispose_fields(fields);
        }
    }

    /// Moves an item from one position to another. Ignores stale indices.
    pub fn move_item(&self, from: usize, to: usize) {
        if from == to
            || self
                .items
                .try_with_untracked(|items| from.max(to) < items.len())
                != Some(true)
        {
            return;
        }
        self.items.try_update(|items| {
            let item = items.remove(from);
            items.insert(to, item);
        });
    }

    /// Sorts the items by a key read (untracked) from their fields.
    pub fn sort_by_key<K: Ord>(&self, mut key: impl FnMut(&T::Fields) -> K) {
        self.items
            .update(|items| crate::owner::untrack(|| items.sort_by_key(|item| key(item))));
    }

    /// Reads every item (subscribing to all fields of all items).
    pub fn snapshot(&self) -> Vec<T> {
        self.items
            .with(|items| items.iter().map(T::from_fields).collect())
    }

    /// Reads every item without subscribing.
    pub fn snapshot_untracked(&self) -> Vec<T> {
        self.items
            .with_untracked(|items| items.iter().map(T::from_fields_untracked).collect())
    }

    /// Replaces all items.
    pub fn set(&self, values: Vec<T>) {
        let new: Vec<_> = values.into_iter().map(|v| self.create(v)).collect();
        let old = self.items.update(|items| std::mem::replace(items, new));
        for fields in old {
            T::dispose_fields(fields);
        }
    }

    /// Disposes the list and all items.
    pub fn dispose(self) {
        batch(|| {
            self.clear();
            self.items.dispose();
        });
    }
}

impl<T: Store> Store for Vec<T> {
    type Fields = StoreVec<T>;

    fn into_fields(self) -> Self::Fields {
        StoreVec::new(self)
    }

    fn from_fields(fields: &Self::Fields) -> Self {
        fields.snapshot()
    }

    fn from_fields_untracked(fields: &Self::Fields) -> Self {
        fields.snapshot_untracked()
    }

    fn set_fields(fields: &Self::Fields, value: Self) {
        batch(|| fields.set(value));
    }

    fn dispose_fields(fields: Self::Fields) {
        fields.dispose();
    }
}

impl<T: Store> Clone for StoreVec<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Store> Copy for StoreVec<T> {}

impl<T: Store> PartialEq for StoreVec<T> {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items
    }
}

impl<T: Store> Eq for StoreVec<T> {}

impl<T: Store> Hash for StoreVec<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.items.hash(state);
    }
}

impl<T: Store> fmt::Debug for StoreVec<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("StoreVec").field(&self.items).finish()
    }
}
