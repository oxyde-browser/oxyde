//! Properties of an object whose key is a string.
//!
//! Most objects of a page have a handful of properties. Hashing the name and
//! keeping a hash table beside the list then costs more than reading the few
//! names one after the other, so the table only exists past
//! [`SMALL`] properties.

use indexmap::IndexMap;

use crate::heap::Property;
use crate::value::JsStr;

/// Properties kept as a plain list; one more builds the hash table.
///
/// The bound also keeps a script from making a lookup long on purpose.
const SMALL: usize = 8;

/// Hashing is the one of `foldhash`: much faster than SipHash on short names,
/// with a seed drawn at random at each run, which keeps the table out of the
/// reach of an attack by collisions.
type Table = IndexMap<JsStr, Property, foldhash::fast::RandomState>;

/// The properties of an object in the order of their creation.
#[derive(Clone, Debug)]
pub(crate) enum NameMap {
    Small(Vec<(JsStr, Property)>),
    Large(Box<Table>),
}

impl Default for NameMap {
    fn default() -> Self {
        Self::Small(Vec::new())
    }
}

/// Rank of `key` in a short list. Names mostly come from the same constant of
/// the script or differ by their length: the text is rarely compared.
fn rank(list: &[(JsStr, Property)], key: &str) -> Option<usize> {
    list.iter().position(|(name, _)| {
        name.len() == key.len() && (std::ptr::eq(name.as_ptr(), key.as_ptr()) || **name == *key)
    })
}

impl NameMap {
    pub(crate) fn get(&self, key: &str) -> Option<&Property> {
        match self {
            Self::Small(list) => rank(list, key)
                .and_then(|at| list.get(at))
                .map(|(_, property)| property),
            Self::Large(table) => table.get(key),
        }
    }

    pub(crate) fn get_mut(&mut self, key: &str) -> Option<&mut Property> {
        match self {
            Self::Small(list) => rank(list, key)
                .and_then(|at| list.get_mut(at))
                .map(|(_, property)| property),
            Self::Large(table) => table.get_mut(key),
        }
    }

    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Creates `key` at the end, or replaces its property where it stands.
    pub(crate) fn insert(&mut self, key: JsStr, property: Property) -> Option<Property> {
        match self {
            Self::Small(list) => {
                if let Some((_, known)) = rank(list, &key).and_then(|at| list.get_mut(at)) {
                    return Some(std::mem::replace(known, property));
                }
                if list.len() < SMALL {
                    list.push((key, property));
                    return None;
                }
                let mut table = Table::with_capacity_and_hasher(
                    2 * SMALL,
                    foldhash::fast::RandomState::default(),
                );
                table.extend(list.drain(..));
                table.insert(key, property);
                *self = Self::Large(Box::new(table));
                None
            }
            Self::Large(table) => table.insert(key, property),
        }
    }

    /// Removes `key`; the others keep their order.
    pub(crate) fn shift_remove(&mut self, key: &str) -> Option<Property> {
        match self {
            Self::Small(list) => rank(list, key).map(|at| list.remove(at).1),
            Self::Large(table) => table.shift_remove(key),
        }
    }

    /// Keeps the properties whose name passes `keep`, in the same order.
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        match self {
            Self::Small(list) => list.retain(|(name, _)| keep(name)),
            Self::Large(table) => table.retain(|name, _| keep(name)),
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Small(list) => list.len(),
            Self::Large(table) => table.len(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Properties in the order of their creation.
    pub(crate) fn iter(&self) -> Iter<'_> {
        match self {
            Self::Small(list) => Iter::Small(list.iter()),
            Self::Large(table) => Iter::Large(table.iter()),
        }
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &Property> {
        self.iter().map(|(_, property)| property)
    }
}

pub(crate) enum Iter<'a> {
    Small(std::slice::Iter<'a, (JsStr, Property)>),
    Large(indexmap::map::Iter<'a, JsStr, Property>),
}

impl<'a> Iterator for Iter<'a> {
    type Item = (&'a JsStr, &'a Property);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Small(list) => list.next().map(|(name, property)| (name, property)),
            Self::Large(table) => table.next(),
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
        for _ in 0..200 {
            let (mut map, mut model) = (NameMap::default(), Table::default());
            for step in 0..40 {
                let name: JsStr = Arc::from(format!("p{}", draw(14)));
                if draw(3) == 0 {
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
                for n in 0..14 {
                    let name = format!("p{n}");
                    assert_eq!(
                        format!("{:?}", map.get(&name)),
                        format!("{:?}", model.get(name.as_str()))
                    );
                }
            }
        }
    }
}
