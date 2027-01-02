//! Properties of an object whose key is a string.
//!
//! Objects made by the same code have the same names in the same order: the
//! list of names is a [`Shape`] they share, and each holds its values alone.
//! An object whose names are met for the first time, or that loses one, has a
//! list of its own: most of these are dictionaries, or the only one of their
//! kind.
//!
//! Most objects have a handful of properties. Hashing the name then costs more
//! than reading the few names one after the other, so a hash table only comes
//! past [`SHARED`] properties, or [`SMALL`] for an object that shares nothing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use indexmap::IndexMap;

use crate::heap::Property;
use crate::value::{JsStr, Value};

/// Properties whose names are shared; one more builds the hash table.
///
/// The bound also keeps a script from making a lookup long on purpose.
const SHARED: usize = 20;

/// The same for an object that has a list of names of its own.
const SMALL: usize = 8;

/// Shapes known to follow another. Beyond, objects that each have names of
/// their own would fill the memory with them: the next ones are not noted.
const FOLLOWERS: usize = 4096;

/// Names lately added to a shape that no other known one follows by them.
/// Only the second object to do so makes a shape: see [`Shape::met`].
const MET: usize = 8192;

/// Hashing is the one of `foldhash`: much faster than SipHash on short names,
/// with a seed drawn at random at each run, which keeps the table out of the
/// reach of an attack by collisions.
type Hashing = foldhash::fast::RandomState;
type Table = IndexMap<JsStr, Property, Hashing>;

/// A name, and its length to tell it from most others without reading it.
#[derive(Clone)]
pub(crate) struct Name {
    len: usize,
    text: JsStr,
}

impl Name {
    fn new(text: JsStr) -> Self {
        Self {
            len: text.len(),
            text,
        }
    }

    /// True if it is `key`. Both mostly come from the same constant of the
    /// script or differ by their length: the text is rarely compared.
    fn is(&self, key: &str) -> bool {
        self.len == key.len()
            && (std::ptr::eq(self.text.as_ptr(), key.as_ptr()) || *self.text == *key)
    }
}

/// Names of properties in the order of their creation.
#[derive(Default)]
pub(crate) struct Shape {
    names: Vec<Name>,
    /// The shapes with one name more; none for the list of a single object.
    next: OnceLock<Box<Next>>,
    /// True if only one object is to have this list, which changes with it.
    own: bool,
}

/// Shapes that follow another.
struct Next {
    /// The first one met: often the only one, and found without a lock.
    first: Arc<Shape>,
    /// The others, by their last name. Those no object has any more go when
    /// there would be too many.
    others: Mutex<HashMap<JsStr, Arc<Shape>, Hashing>>,
}

/// The shape of an object without properties, where all begin.
static EMPTY: OnceLock<Shape> = OnceLock::new();

/// Shapes of one name kept at hand: nearly every object begins by one.
const BEGINNINGS: usize = 64;

thread_local! {
    /// By the address of the name.
    static BEGUN: RefCell<[Option<Arc<Shape>>; BEGINNINGS]> =
        const { RefCell::new([const { None }; BEGINNINGS]) };
}

/// The shape of an object that only has `key`; `None` as for [`Shape::with`].
fn begin(key: &JsStr) -> Option<Arc<Shape>> {
    BEGUN.with_borrow_mut(|begun| {
        // Names are at least sixteen bytes apart.
        let place = begun.get_mut((key.as_ptr().addr() >> 4) % BEGINNINGS)?;
        if let Some(known) = place
            && let [name] = &*known.names
            && name.is(key)
        {
            return Some(Arc::clone(known));
        }
        let shape = EMPTY.get_or_init(Shape::default).with(key)?;
        *place = Some(Arc::clone(&shape));
        Some(shape)
    })
}

/// A list for one object, as [`Arc::make_mut`] asks for when others have this
/// one.
impl Clone for Shape {
    fn clone(&self) -> Self {
        let mut names = Vec::with_capacity((self.names.len() + 1).max(4));
        names.extend(self.names.iter().cloned());
        Self {
            names,
            next: OnceLock::new(),
            own: true,
        }
    }
}

impl Shape {
    fn rank(&self, key: &str) -> Option<usize> {
        self.names.iter().position(|name| name.is(key))
    }

    /// The first shape that follows this one, if it does by `key`.
    fn first_with(&self, key: &str) -> Option<&Arc<Self>> {
        let first = &self.next.get()?.first;
        (first.names.last().is_some_and(|name| name.is(key))).then_some(first)
    }

    /// The shared shape with `key` after the names of this one; `None` if
    /// this is the first time it is asked for, as far as is known.
    fn with(&self, key: &JsStr) -> Option<Arc<Self>> {
        if let Some(first) = self.first_with(key) {
            return Some(Arc::clone(first));
        }
        let longer = || {
            let names = self
                .names
                .iter()
                .cloned()
                .chain([Name::new(JsStr::clone(key))])
                .collect();
            Arc::new(Self {
                names,
                ..Self::default()
            })
        };
        let Some(next) = self.next.get() else {
            if !self.met(key) {
                return None;
            }
            let first = longer();
            let next = Box::new(Next {
                first: Arc::clone(&first),
                others: Mutex::default(),
            });
            return self.next.set(next).ok().map(|()| first);
        };
        // Nothing can panic under the lock.
        let mut others = next.others.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = others.get(&**key) {
            return Some(Arc::clone(known));
        }
        if !self.met(key) {
            return None;
        }
        if others.len() == others.capacity() {
            others.retain(|_, shape| Self::in_use(shape));
        }
        if others.len() >= FOLLOWERS {
            return None;
        }
        let shape = longer();
        others.insert(JsStr::clone(key), Arc::clone(&shape));
        Some(shape)
    }

    /// The shared shape with the names of this one but that of rank `at`, if
    /// each of them was asked for before.
    fn without(&self, at: usize) -> Option<Arc<Self>> {
        if self.own {
            return None;
        }
        let mut kept = (self.names.iter().enumerate()).filter(|(rank, _)| *rank != at);
        let (_, first) = kept.next()?;
        let first = begin(&first.text)?;
        kept.try_fold(first, |shape, (_, name)| shape.with(&name.text))
    }

    /// Notes that an object of this shape was given `key`, and tells if one
    /// had been lately. Names drawn at random answer no, nearly always: making
    /// a shape of them would cost more than it spares.
    fn met(&self, key: &str) -> bool {
        static LATELY: [AtomicU32; MET] = [const { AtomicU32::new(0) }; MET];
        static HASHING: OnceLock<Hashing> = OnceLock::new();
        let hash = HASHING
            .get_or_init(Hashing::default)
            .hash_one((std::ptr::from_ref(self).addr(), key));
        let [high, low] =
            [hash >> 32, hash & 0xffff_ffff].map(|half| u32::try_from(half).unwrap_or_default());
        let place = LATELY.get(low as usize % MET);
        place.is_some_and(|place| place.swap(high, Ordering::Relaxed) == high)
    }

    /// True if an object has this shape or one that follows it.
    fn in_use(shape: &Arc<Self>) -> bool {
        // One is the list this is asked for.
        Arc::strong_count(shape) > 1
            || shape.next.get().is_some_and(|next| {
                Self::in_use(&next.first)
                    || (next.others.lock())
                        .unwrap_or_else(PoisonError::into_inner)
                        .values()
                        .any(Self::in_use)
            })
    }

    /// Properties to make room for in an object that comes to this shape: as
    /// many as the first one went on to have, within twice as many.
    fn room(&self) -> usize {
        let most = (2 * self.names.len()).clamp(4, SHARED);
        let mut shape = self;
        while shape.names.len() < most
            && let Some(next) = shape.next.get()
        {
            shape = &next.first;
        }
        shape.names.len()
    }
}

/// The names of `shape`, for the one object that has it to change them.
fn own_names(shape: &mut Option<Arc<Shape>>) -> &mut Vec<Name> {
    let shape = Arc::make_mut(shape.get_or_insert_default());
    shape.own = true;
    shape.next = OnceLock::new();
    &mut shape.names
}

/// Puts `property` after the first `len` ones of `values`, which grows to
/// `room` if it is full.
fn place(
    values: &mut Box<[Property]>,
    len: usize,
    property: Property,
    room: impl FnOnce() -> usize,
) {
    if let Some(free) = values.get_mut(len) {
        *free = property;
        return;
    }
    let room = room().max(len + 1);
    let mut list = std::mem::take(values).into_vec();
    list.reserve_exact(room - len);
    list.push(property);
    list.resize_with(room, || Property::data(Value::Undefined));
    *values = list.into_boxed_slice();
}

/// The properties of an object in the order of their creation.
#[derive(Clone)]
pub(crate) enum NameMap {
    /// The names, none for an object without properties, and as many values,
    /// then room for more.
    List(Option<Arc<Shape>>, Box<[Property]>),
    Table(Box<Table>),
}

impl Default for NameMap {
    fn default() -> Self {
        Self::List(None, Box::default())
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
            Self::List(shape, values) => values.get(shape.as_ref()?.rank(key)?),
            Self::Table(table) => table.get(key),
        }
    }

    pub(crate) fn get_mut(&mut self, key: &str) -> Option<&mut Property> {
        match self {
            Self::List(shape, values) => values.get_mut(shape.as_ref()?.rank(key)?),
            Self::Table(table) => table.get_mut(key),
        }
    }

    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Creates `key` at the end, or replaces its property where it stands.
    pub(crate) fn insert(&mut self, key: JsStr, property: Property) -> Option<Property> {
        // A shape followed by another with `key` does not have it.
        let follows = match self {
            Self::List(Some(shape), _) => shape.first_with(&key).map(Arc::clone),
            Self::List(None, _) => begin(&key),
            Self::Table(table) => return table.insert(key, property),
        };
        if follows.is_none()
            && let Some(known) = self.get_mut(&key)
        {
            return Some(std::mem::replace(known, property));
        }
        let len = self.len();
        if let Self::List(shape, values) = self {
            let own = shape.as_ref().is_some_and(|shape| shape.own);
            let next = follows.or_else(|| {
                (!own && len < SHARED)
                    .then(|| shape.as_ref()?.with(&key))
                    .flatten()
            });
            if let Some(next) = next {
                place(values, len, property, || next.room());
                *shape = Some(next);
                return None;
            }
            if len < SMALL {
                own_names(shape).push(Name::new(key));
                place(values, len, property, || (2 * len).clamp(4, SMALL));
                return None;
            }
        }
        self.table().insert(key, property)
    }

    /// The hash table, built if there is none.
    fn table(&mut self) -> &mut Table {
        if let Self::List(shape, values) = self {
            let names = shape.take();
            let names = names.as_ref().map_or(&[][..], |shape| &shape.names);
            let mut table = Table::with_capacity_and_hasher(names.len() + 1, Hashing::default());
            table.extend(
                names
                    .iter()
                    .map(|name| JsStr::clone(&name.text))
                    .zip(std::mem::take(values)),
            );
            *self = Self::Table(Box::new(table));
        }
        match self {
            Self::Table(table) => table,
            Self::List(..) => unreachable!("replaced just above"),
        }
    }

    /// Removes `key`; the others keep their order.
    pub(crate) fn shift_remove(&mut self, key: &str) -> Option<Property> {
        if let Self::List(shape, values) = self {
            let names = shape.as_mut()?;
            let (at, len) = (names.rank(key)?, names.names.len());
            if len <= SMALL {
                if let Some(known) = names.without(at) {
                    *names = known;
                } else {
                    own_names(shape).remove(at);
                }
                let gone = values.get_mut(at..len)?;
                gone.rotate_left(1);
                let gone = gone.last_mut()?;
                return Some(std::mem::replace(gone, Property::data(Value::Undefined)));
            }
        }
        self.table().shift_remove(key)
    }

    /// Keeps the properties whose name passes `keep`, in the same order.
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        if !self.is_empty() {
            self.table().retain(|name, _| keep(name));
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::List(shape, _) => shape.as_ref().map_or(0, |shape| shape.names.len()),
            Self::Table(table) => table.len(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Properties in the order of their creation.
    pub(crate) fn iter(&self) -> Iter<'_> {
        match self {
            Self::List(shape, values) => {
                let names = shape.as_ref().map_or(&[][..], |shape| &shape.names);
                Iter::List(names.iter().zip(values))
            }
            Self::Table(table) => Iter::Table(table.iter()),
        }
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &Property> {
        self.iter().map(|(_, property)| property)
    }
}

pub(crate) enum Iter<'a> {
    List(std::iter::Zip<std::slice::Iter<'a, Name>, std::slice::Iter<'a, Property>>),
    Table(indexmap::map::Iter<'a, JsStr, Property>),
}

impl<'a> Iterator for Iter<'a> {
    type Item = (&'a JsStr, &'a Property);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::List(list) => list.next().map(|(name, property)| (&name.text, property)),
            Self::Table(table) => table.next(),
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
                let name: JsStr = JsStr::from(format!("p{}", draw(30)));
                if round % 2 == 0 && draw(3) == 0 {
                    let (a, b) = (map.shift_remove(&name), model.shift_remove(&*name));
                    assert_eq!(format!("{a:?}"), format!("{b:?}"));
                } else {
                    let a = map.insert(JsStr::clone(&name), property(step));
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

    /// An object whose names nobody else has keeps them to itself, and so
    /// does the copy of it that changes.
    #[test]
    fn an_object_alone_makes_no_shape() {
        let mut map = NameMap::default();
        for n in 0..6 {
            map.insert(JsStr::from(format!("alone{n}")), property(n));
        }
        let mut copy = map.clone();
        copy.shift_remove("alone2");
        copy.insert(JsStr::from("alone6"), property(6));
        let names = |map: &NameMap| map.iter().map(|(name, _)| name.to_string()).collect();
        let (kept, changed): (Vec<_>, Vec<_>) = (names(&map), names(&copy));
        assert_eq!(kept.concat(), "alone0alone1alone2alone3alone4alone5");
        assert_eq!(changed.concat(), "alone0alone1alone3alone4alone5alone6");
        for map in [map, copy] {
            let NameMap::List(Some(shape), _) = &map else {
                panic!("{map:?}");
            };
            assert!(shape.own && shape.next.get().is_none());
        }
    }

    /// Objects made alike share their names and take no more room than they
    /// need; shapes nothing uses any more are forgotten.
    #[test]
    fn alike_objects_share_their_names() {
        let make = |names: &[String]| {
            let mut map = NameMap::default();
            for name in names {
                map.insert(JsStr::from(name.as_str()), property(1));
            }
            map
        };
        let names: Vec<String> = (0..7).map(|n| format!("alike{n}")).collect();
        // Each of the first ones makes one shape more.
        for _ in &names {
            make(&names);
        }
        let (first, second) = (make(&names), make(&names));
        let NameMap::List(Some(a), _) = &first else {
            panic!("{first:?}");
        };
        let NameMap::List(Some(b), values) = &second else {
            panic!("{second:?}");
        };
        assert!(Arc::ptr_eq(a, b));
        assert!(values.len() <= 8, "{}", values.len());
        let base = a.names.len();
        for n in 0..50_000 {
            for _ in 0..2 {
                let mut other = first.clone();
                other.insert(JsStr::from(format!("one{n}")), property(n));
                assert_eq!(other.len(), base + 1);
            }
        }
        let next = a.next.get().expect("followed");
        let noted = next.others.lock().expect("no panic").capacity();
        assert!(noted < 100, "{noted}");
    }
}
