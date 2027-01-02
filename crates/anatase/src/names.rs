//! Properties of an object whose key is a string.
//!
//! Objects made by the same code have the same names in the same order: the
//! list of names is a [`Shape`] they share, and each holds its values alone.
//! Most have a handful of them. Hashing the name then costs more than reading
//! the few names one after the other, so a hash table of its own only comes
//! to an object past [`SHARED`] properties, or once one is removed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use indexmap::IndexMap;

use crate::heap::Property;
use crate::value::{JsStr, Value};

/// Properties whose names are shared; one more builds the hash table.
///
/// The bound also keeps a script from making a lookup long on purpose.
const SHARED: usize = 20;

/// Shapes known to follow another. Beyond, objects that each have names of
/// their own would fill the memory with them: the next ones are not noted.
const FOLLOWERS: usize = 4096;

/// Hashing is the one of `foldhash`: much faster than SipHash on short names,
/// with a seed drawn at random at each run, which keeps the table out of the
/// reach of an attack by collisions.
type Hashing = foldhash::fast::RandomState;
type Table = IndexMap<JsStr, Property, Hashing>;

/// Names of properties in the order of their creation, shared by the objects
/// that have them.
#[derive(Default)]
pub(crate) struct Shape {
    names: Box<[JsStr]>,
    /// The first shape met with one name more: often the only one, and found
    /// without a lock.
    first: OnceLock<Arc<Shape>>,
    /// The others, by that name. Those no object has any more go when there
    /// would be too many.
    others: Mutex<HashMap<JsStr, Arc<Shape>, Hashing>>,
}

/// The shape of an object without properties, where all begin.
static EMPTY: OnceLock<Shape> = OnceLock::new();

/// True if both are the same name. Names mostly come from the same constant
/// of the script or differ by their length: the text is rarely compared.
fn same(name: &str, key: &str) -> bool {
    name.len() == key.len() && (std::ptr::eq(name.as_ptr(), key.as_ptr()) || *name == *key)
}

impl Shape {
    fn rank(&self, key: &str) -> Option<usize> {
        self.names.iter().position(|name| same(name, key))
    }

    /// The shape with `key` after the names of this one.
    fn with(&self, key: JsStr) -> Arc<Self> {
        let follows = |shape: &Self| shape.names.last().is_some_and(|name| same(name, &key));
        let longer = || {
            let names = self.names.iter().chain([&key]).cloned().collect();
            Arc::new(Self {
                names,
                ..Self::default()
            })
        };
        let first = self.first.get_or_init(longer);
        if follows(first) {
            return Arc::clone(first);
        }
        // Nothing can panic under the lock.
        let mut others = self.others.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = others.get(&*key) {
            return Arc::clone(known);
        }
        let shape = longer();
        if others.len() == others.capacity() {
            others.retain(|_, shape| Self::in_use(shape));
        }
        if others.len() < FOLLOWERS {
            others.insert(key, Arc::clone(&shape));
        }
        shape
    }

    /// True if an object has this shape or one that follows it.
    fn in_use(shape: &Arc<Self>) -> bool {
        // One is the list this is asked for.
        Arc::strong_count(shape) > 1
            || shape.first.get().is_some_and(Self::in_use)
            || (shape.others.lock())
                .unwrap_or_else(PoisonError::into_inner)
                .values()
                .any(Self::in_use)
    }

    /// Properties to make room for in an object that comes to this shape: as
    /// many as the first one went on to have, within twice as many.
    fn room(&self) -> usize {
        let most = (2 * self.names.len()).clamp(4, SHARED);
        let mut shape = self;
        while shape.names.len() < most
            && let Some(next) = shape.first.get()
        {
            shape = next;
        }
        shape.names.len()
    }
}

/// The properties of an object in the order of their creation.
#[derive(Clone)]
pub(crate) enum NameMap {
    /// The names, none for an object without properties, and as many values,
    /// then room for more.
    Shared(Option<Arc<Shape>>, Box<[Property]>),
    Own(Box<Table>),
}

impl Default for NameMap {
    fn default() -> Self {
        Self::Shared(None, Box::default())
    }
}

impl std::fmt::Debug for NameMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self).finish()
    }
}

impl NameMap {
    pub(crate) fn get(&self, key: &str) -> Option<&Property> {
        match self {
            Self::Shared(shape, values) => values.get(shape.as_ref()?.rank(key)?),
            Self::Own(table) => table.get(key),
        }
    }

    pub(crate) fn get_mut(&mut self, key: &str) -> Option<&mut Property> {
        match self {
            Self::Shared(shape, values) => values.get_mut(shape.as_ref()?.rank(key)?),
            Self::Own(table) => table.get_mut(key),
        }
    }

    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Creates `key` at the end, or replaces its property where it stands.
    pub(crate) fn insert(&mut self, key: JsStr, property: Property) -> Option<Property> {
        if let Some(known) = self.get_mut(&key) {
            return Some(std::mem::replace(known, property));
        }
        let len = self.len();
        match self {
            Self::Shared(shape, values) if len < SHARED => {
                let next = match shape {
                    Some(shape) => shape.with(key),
                    None => EMPTY.get_or_init(Shape::default).with(key),
                };
                if let Some(free) = values.get_mut(len) {
                    *free = property;
                } else {
                    let mut list = std::mem::take(values).into_vec();
                    let room = next.room().max(len + 1);
                    list.reserve_exact(room - len);
                    list.push(property);
                    list.resize_with(room, || Property::data(Value::Undefined));
                    *values = list.into_boxed_slice();
                }
                *shape = Some(next);
                None
            }
            _ => self.own().insert(key, property),
        }
    }

    /// The hash table, built if there is none.
    fn own(&mut self) -> &mut Table {
        if let Self::Shared(shape, values) = self {
            let names = shape.take();
            let names = names.as_ref().map_or(&[][..], |shape| &shape.names);
            let mut table = Table::with_capacity_and_hasher(names.len() + 1, Hashing::default());
            table.extend(names.iter().cloned().zip(std::mem::take(values)));
            *self = Self::Own(Box::new(table));
        }
        match self {
            Self::Own(table) => table,
            Self::Shared(..) => unreachable!("replaced just above"),
        }
    }

    /// Removes `key`; the others keep their order.
    pub(crate) fn shift_remove(&mut self, key: &str) -> Option<Property> {
        if !self.contains_key(key) {
            return None;
        }
        self.own().shift_remove(key)
    }

    /// Keeps the properties whose name passes `keep`, in the same order.
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        if !self.is_empty() {
            self.own().retain(|name, _| keep(name));
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Shared(shape, _) => shape.as_ref().map_or(0, |shape| shape.names.len()),
            Self::Own(table) => table.len(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Properties in the order of their creation.
    pub(crate) fn iter(&self) -> Iter<'_> {
        match self {
            Self::Shared(shape, values) => {
                let names = shape.as_ref().map_or(&[][..], |shape| &shape.names);
                Iter::Shared(names.iter().zip(values))
            }
            Self::Own(table) => Iter::Own(table.iter()),
        }
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &Property> {
        self.iter().map(|(_, property)| property)
    }
}

pub(crate) enum Iter<'a> {
    Shared(std::iter::Zip<std::slice::Iter<'a, JsStr>, std::slice::Iter<'a, Property>>),
    Own(indexmap::map::Iter<'a, JsStr, Property>),
}

impl<'a> Iterator for Iter<'a> {
    type Item = (&'a JsStr, &'a Property);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Shared(list) => list.next(),
            Self::Own(table) => table.next(),
        }
    }
}

impl<'a> IntoIterator for &'a NameMap {
    type Item = (&'a JsStr, &'a Property);
    type IntoIter = Iter<'a>;

    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::value::Value;

    fn property(n: usize) -> Property {
        Property::data(Value::Number(f64::from(u32::try_from(n).expect("small"))))
    }

    /// The list and the table answer alike, through the change from one to
    /// the other, replacements and removals.
    #[test]
    fn short_and_long_maps_behave_like_an_index_map() {
        let mut state = 7usize;
        let mut draw = |bound: usize| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
            (state >> 8) % bound
        };
        for round in 0..200 {
            let (mut map, mut model) = (NameMap::default(), Table::default());
            for step in 0..60 {
                let name: JsStr = Arc::from(format!("p{}", draw(30)));
                if round % 2 == 0 && draw(3) == 0 {
                    let (a, b) = (map.shift_remove(&name), model.shift_remove(&*name));
                    assert_eq!(format!("{a:?}"), format!("{b:?}"));
                } else {
                    let a = map.insert(Arc::clone(&name), property(step));
                    let b = model.insert(name, property(step));
                    assert_eq!(format!("{a:?}"), format!("{b:?}"));
                }
                assert_eq!(
                    format!("{:?}", map.iter().collect::<Vec<_>>()),
                    format!("{:?}", model.iter().collect::<Vec<_>>())
                );
                assert_eq!(map.len(), model.len());
                for n in 0..30 {
                    let name = format!("p{n}");
                    assert_eq!(
                        format!("{:?}", map.get(&name)),
                        format!("{:?}", model.get(name.as_str()))
                    );
                }
            }
        }
    }

    /// Objects made alike share their names and take no more room than they
    /// need; shapes nothing uses any more are forgotten.
    #[test]
    fn alike_objects_share_their_names() {
        let make = |names: &[String]| {
            let mut map = NameMap::default();
            for name in names {
                map.insert(Arc::from(name.as_str()), property(1));
            }
            map
        };
        let names: Vec<String> = (0..7).map(|n| format!("alike{n}")).collect();
        let (first, second) = (make(&names), make(&names));
        let NameMap::Shared(Some(a), _) = &first else {
            panic!("{first:?}");
        };
        let NameMap::Shared(Some(b), values) = &second else {
            panic!("{second:?}");
        };
        assert!(Arc::ptr_eq(a, b));
        assert!(values.len() <= 8, "{}", values.len());
        let base = a.names.len();
        for n in 0..50_000 {
            let mut other = first.clone();
            other.insert(Arc::from(format!("one{n}")), property(n));
            assert_eq!(other.len(), base + 1);
        }
        let noted = a.others.lock().expect("no panic").capacity();
        assert!(noted < 100, "{noted}");
    }
}
