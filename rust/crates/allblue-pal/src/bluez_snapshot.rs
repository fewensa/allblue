//! Decode small BlueZ property dictionaries without building a tree at every level.
use super::Property;
use dbus::arg::{Arg, ArgType, Dict, Get, Iter};
use dbus::{Path, Signature};
use std::collections::BTreeMap;

pub struct Fields<T>(Vec<(String, T)>);

impl<T> Fields<T> {
    pub fn get(&self, key: &str) -> Option<&T> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    pub fn remove(&mut self, key: &str) -> Option<T> {
        let i = self.0.iter().position(|(k, _)| k == key)?;
        Some(self.0.swap_remove(i).1)
    }
    pub fn update(&mut self, changes: Self) {
        for (k, v) in changes.0 {
            self.remove(&k);
            self.0.push((k, v));
        }
    }
}

impl<T> FromIterator<(String, T)> for Fields<T> {
    fn from_iter<I: IntoIterator<Item = (String, T)>>(entries: I) -> Self {
        let mut fields = Self(Vec::new());
        for (key, value) in entries {
            fields.remove(&key);
            fields.0.push((key, value));
        }
        fields
    }
}
impl<T: Arg> Arg for Fields<T> {
    const ARG_TYPE: ArgType = ArgType::Array;
    fn signature() -> Signature<'static> {
        Dict::<String, T, Iter>::signature()
    }
}
impl<'a, T: Arg + Get<'a>> Get<'a> for Fields<T> {
    fn get(i: &mut Iter<'a>) -> Option<Self> {
        let entries: Dict<String, T, Iter<'a>> = i.get()?;
        Some(entries.collect())
    }
}

pub type Properties = Fields<Property>;
pub type Interfaces = Fields<Properties>;
pub type Objects = BTreeMap<String, Interfaces>;

/// Preserve object-path order while decoding directly into the consumer's string-keyed map.
pub struct Snapshot(pub Objects);
impl Arg for Snapshot {
    const ARG_TYPE: ArgType = ArgType::Array;
    fn signature() -> Signature<'static> {
        Dict::<Path, Interfaces, Iter>::signature()
    }
}
impl<'a> Get<'a> for Snapshot {
    fn get(i: &mut Iter<'a>) -> Option<Self> {
        let entries: Dict<Path, Interfaces, Iter<'a>> = i.get()?;
        let mut objects = Objects::new();
        for (path, interfaces) in entries {
            objects.insert(path.to_string(), interfaces);
        }
        Some(Self(objects))
    }
}
