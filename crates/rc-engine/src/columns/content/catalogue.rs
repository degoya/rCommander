//! The fields the enabled content plugins offer: what the column set editor lists, what a header
//! and a cell are named by, and where a stored key is found in the plugin's own order.

use std::collections::BTreeMap;

use rc_plugin_api::content::{Field, FieldType};
use rc_plugin_host::MatchSection;

use crate::columns::PluginField;

/// A key of a plugin with its text in the interface's language, else the key itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentLabel {
    pub key: String,
    pub label: String,
}

/// One field of a content plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentFieldInfo {
    pub key: String,
    pub label: String,
    pub kind: FieldType,
    /// Empty for a field without units.
    pub units: Vec<ContentLabel>,
    pub choices: Vec<ContentLabel>,
    /// Sorts largest first.
    pub descending: bool,
}

/// An enabled content plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentPluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The name its fields go by, `<prefix>.<field>`; empty in what was made without one.
    pub prefix: String,
    /// Which files it is asked about.
    pub matching: MatchSection,
    pub fields: Vec<ContentFieldInfo>,
}

impl ContentPluginInfo {
    /// The plugin's `fields` named from `texts`, its locale's codes: `<id>.field.<name>` - a
    /// package's codes start with its id -, or `field.<name>`; the key where neither is.
    pub(crate) fn new(
        (id, name, version): (&str, &str, &str),
        matching: MatchSection,
        fields: &[Field],
        texts: &BTreeMap<String, String>,
    ) -> Self {
        let label = |kind: &str, key: &str| {
            let short = format!("{kind}.{key}");
            let text = texts
                .get(&format!("{id}.{short}"))
                .or_else(|| texts.get(&short));
            ContentLabel {
                key: key.to_owned(),
                label: text
                    .filter(|text| !text.trim().is_empty())
                    .map_or_else(|| key.to_owned(), Clone::clone),
            }
        };
        let labels = |kind: &str, keys: &[String]| -> Vec<ContentLabel> {
            keys.iter().map(|key| label(kind, key)).collect()
        };
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            version: version.to_owned(),
            prefix: String::new(),
            matching,
            fields: fields
                .iter()
                .map(|field| ContentFieldInfo {
                    key: field.name.clone(),
                    label: label("field", &field.name).label,
                    kind: field.field_type,
                    units: labels("unit", &field.units),
                    choices: labels("choice", &field.choices),
                    descending: field.descending,
                })
                .collect(),
        }
    }

    /// The plugin with the `prefix` of its manifest.
    #[must_use]
    pub(crate) fn with_prefix(mut self, prefix: &str) -> Self {
        prefix.clone_into(&mut self.prefix);
        self
    }

    /// Whether the plugin may claim the file `name` of `size` bytes; one it knows by its first
    /// bytes only shows itself once they are read.
    pub(super) fn may_claim(&self, name: &str, size: u64) -> bool {
        self.matching.matches(name, &[], size)
            || (self.matching.head_length() > 0
                && self.matching.max_size.is_none_or(|max| size <= max))
    }
}

/// The enabled content plugins and their fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContentCatalogue {
    pub plugins: Vec<ContentPluginInfo>,
}

impl ContentCatalogue {
    /// The enabled plugin `id`.
    #[must_use]
    pub fn plugin(&self, id: &str) -> Option<&ContentPluginInfo> {
        self.plugins.iter().find(|plugin| plugin.id == id)
    }

    /// What `field` names, with its unit: `None` when its plugin is not among the enabled ones,
    /// or no longer has the field or the unit. A field named without a unit is in its first.
    #[must_use]
    pub fn find(&self, field: &PluginField) -> Option<(&ContentFieldInfo, Option<&ContentLabel>)> {
        let info = self
            .plugin(field.plugin())?
            .fields
            .iter()
            .find(|info| info.key == field.field())?;
        match field.unit() {
            Some(unit) => {
                let unit = info.units.iter().find(|label| label.key == unit)?;
                Some((info, Some(unit)))
            }
            None => Some((info, info.units.first())),
        }
    }

    /// The field written `<prefix>.<field>` or `<prefix>.<field>.<unit>`, as a rename mask, a
    /// search and MCP name it: `None` when no enabled plugin has it, or when two share the prefix
    /// and it would be a guess.
    #[must_use]
    pub fn named(&self, text: &str) -> Option<PluginField> {
        let mut parts = text.split('.');
        let (prefix, field, unit) = (parts.next()?, parts.next()?, parts.next());
        if prefix.is_empty() || parts.next().is_some() {
            return None;
        }
        let mut owners = self.plugins.iter().filter(|plugin| plugin.prefix == prefix);
        let (plugin, None) = (owners.next()?, owners.next()) else {
            return None;
        };
        let field = PluginField::new(&plugin.id, field, unit).ok()?;
        self.find(&field).map(|_| field)
    }

    /// How [`Self::named`] writes `field`; `None` when its plugin is not among the enabled ones.
    #[must_use]
    pub fn name_of(&self, field: &PluginField) -> Option<String> {
        let prefix = &self.plugin(field.plugin())?.prefix;
        Some(match field.unit() {
            Some(unit) => format!("{prefix}.{}.{unit}", field.field()),
            None => format!("{prefix}.{}", field.field()),
        })
    }

    /// The indices of `field` and its unit as its plugin counts them; unit 0 for none.
    pub(super) fn wanted(&self, field: &PluginField) -> Option<(u32, u32)> {
        let fields = &self.plugin(field.plugin())?.fields;
        let at = fields.iter().position(|info| info.key == field.field())?;
        let unit = match field.unit() {
            Some(unit) => fields[at]
                .units
                .iter()
                .position(|label| label.key == unit)?,
            None => 0,
        };
        Some((u32::try_from(at).ok()?, u32::try_from(unit).ok()?))
    }
}

#[cfg(test)]
#[path = "catalogue_tests.rs"]
mod tests;
