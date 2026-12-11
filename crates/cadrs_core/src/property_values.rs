//! The property values this person has typed, remembered across documents in
//! `<store root>/property_values.ron` so the Properties dialog can offer them again: per
//! property, most recently used first, one entry per value whatever its case (the spelling first
//! saved stays), at most [`MAX_PER_PROPERTY`].
//!
//! A property is named by [`history_key`]: the built-in ones by their own name, a document's
//! custom one by its name (any case), since its id means something only in its own document.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::properties::{PropertyKey, PropertySettings};

/// The file the values live in, in the document store's root.
pub const PROPERTY_VALUES_FILE: &str = "property_values.ron";

/// The most values kept for one property; the least recently used go first.
pub const MAX_PER_PROPERTY: usize = 50;

/// Remembered values by property ([`history_key`]), most recently used first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PropertyValues {
    #[serde(default)]
    pub values: BTreeMap<String, Vec<String>>,
}

/// The name `key`'s values are remembered under; `None` for a property whose values aren't
/// remembered (Name and Part number, which differ for every part, and those not typed as text).
pub fn history_key(key: PropertyKey, settings: &PropertySettings) -> Option<String> {
    Some(match key {
        PropertyKey::Description => "description".into(),
        PropertyKey::Revision => "revision".into(),
        PropertyKey::Vendor => "vendor".into(),
        PropertyKey::Custom(id) => {
            format!(
                "custom:{}",
                settings.definition(id)?.name.trim().to_lowercase()
            )
        }
        _ => return None,
    })
}

impl PropertyValues {
    /// The file in a store root.
    pub fn path(root: &Path) -> PathBuf {
        root.join(PROPERTY_VALUES_FILE)
    }

    /// Reads them from a store root; none when there is no file or it can't be read.
    pub fn load(root: &Path) -> Self {
        cadrs_fs::read_to_string(Self::path(root))
            .ok()
            .and_then(|s| ron::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Writes them into a store root.
    pub fn save(&self, root: &Path) -> io::Result<()> {
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(io::Error::other)?;
        cadrs_fs::create_dir_all(root)?;
        let path = Self::path(root);
        let tmp = path.with_extension("tmp");
        cadrs_fs::write(&tmp, text)?;
        cadrs_fs::rename(&tmp, path)
    }

    /// `property`'s values, most recently used first.
    pub fn get(&self, property: &str) -> &[String] {
        self.values.get(property).map_or(&[], |v| v.as_slice())
    }

    /// Remembers `value` (trimmed; an empty one isn't) as `property`'s most recent. A value
    /// already there in another case moves up keeping its first spelling. True if anything
    /// changed.
    pub fn record(&mut self, property: &str, value: &str) -> bool {
        let value = value.trim();
        if value.is_empty() {
            return false;
        }
        let list = self.values.entry(property.to_string()).or_default();
        let lower = value.to_lowercase();
        let kept = match list.iter().position(|v| v.to_lowercase() == lower) {
            Some(0) => return false,
            Some(i) => list.remove(i),
            None => value.to_string(),
        };
        list.insert(0, kept);
        list.truncate(MAX_PER_PROPERTY);
        true
    }

    /// Forgets `value` (any case) of `property`. True if it was there.
    pub fn remove(&mut self, property: &str, value: &str) -> bool {
        let Some(list) = self.values.get_mut(property) else {
            return false;
        };
        let lower = value.trim().to_lowercase();
        let before = list.len();
        list.retain(|v| v.to_lowercase() != lower);
        let removed = list.len() != before;
        if list.is_empty() {
            self.values.remove(property);
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::properties::{PropertyDef, PropertyDefId, PropertyKind};

    #[test]
    fn the_latest_value_comes_first() {
        let mut v = PropertyValues::default();
        assert!(v.record("vendor", "Acme"));
        assert!(v.record("vendor", " Bolt Oy "));
        assert_eq!(v.get("vendor"), ["Bolt Oy", "Acme"]);
        assert!(v.record("vendor", "Acme"));
        assert_eq!(v.get("vendor"), ["Acme", "Bolt Oy"]);
        assert!(!v.record("vendor", "Acme"));
        assert!(!v.record("vendor", "  "));
        assert!(v.get("revision").is_empty());
    }

    #[test]
    fn a_value_in_another_case_keeps_its_first_spelling() {
        let mut v = PropertyValues::default();
        v.record("custom:finish", "Finish");
        v.record("custom:finish", "Anodized");
        v.record("custom:finish", "finish");
        assert_eq!(v.get("custom:finish"), ["Finish", "Anodized"]);
    }

    #[test]
    fn values_are_capped_dropping_the_oldest() {
        let mut v = PropertyValues::default();
        for i in 0..MAX_PER_PROPERTY + 5 {
            v.record("revision", &format!("R{i}"));
        }
        let list = v.get("revision");
        assert_eq!(list.len(), MAX_PER_PROPERTY);
        assert_eq!(list[0], format!("R{}", MAX_PER_PROPERTY + 4));
        assert!(!list.contains(&"R4".to_string()));
    }

    #[test]
    fn a_value_is_removed_in_any_case() {
        let mut v = PropertyValues::default();
        v.record("vendor", "Acme");
        v.record("vendor", "Bolt Oy");
        assert!(v.remove("vendor", "acme"));
        assert!(!v.remove("vendor", "acme"));
        assert_eq!(v.get("vendor"), ["Bolt Oy"]);
        assert!(v.remove("vendor", "Bolt Oy"));
        assert!(v.values.is_empty());
    }

    #[test]
    fn custom_properties_are_keyed_by_name_and_name_is_not_remembered() {
        let settings = PropertySettings {
            definitions: vec![PropertyDef {
                id: PropertyDefId(3),
                name: " Finish ".into(),
                kind: PropertyKind::Text,
            }],
            ..Default::default()
        };
        assert_eq!(
            history_key(PropertyKey::Custom(PropertyDefId(3)), &settings).as_deref(),
            Some("custom:finish")
        );
        assert_eq!(
            history_key(PropertyKey::Custom(PropertyDefId(4)), &settings),
            None
        );
        assert_eq!(history_key(PropertyKey::Name, &settings), None);
        assert_eq!(history_key(PropertyKey::PartNumber, &settings), None);
        assert_eq!(
            history_key(PropertyKey::Vendor, &settings).as_deref(),
            Some("vendor")
        );
    }

    #[test]
    fn they_survive_a_save_and_load() {
        let dir = std::env::temp_dir().join(format!("cadrs-values-{}", std::process::id()));
        let mut v = PropertyValues::default();
        v.record("vendor", "Acme");
        v.save(&dir).unwrap();
        assert_eq!(PropertyValues::load(&dir), v);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(PropertyValues::load(&dir), PropertyValues::default());
    }
}
