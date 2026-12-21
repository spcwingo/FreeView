use crate::{PluginParams, PluginRegistry};
use fv_core::{Error, Image, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Persistent state for one plugin. Missing settings use these defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSettings {
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    #[serde(default)]
    pub params: PluginParams,
}

impl Default for PluginSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            params: PluginParams::default(),
        }
    }
}

const fn enabled_by_default() -> bool {
    true
}

/// JSON-backed settings for all plugins, stored in `freeview/plugins.json` by default.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginSettingsStore {
    #[serde(default)]
    plugins: BTreeMap<String, PluginSettings>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl PluginSettingsStore {
    /// Create an empty store targeting the standard FreeView configuration file.
    pub fn new() -> Result<Self> {
        Ok(Self {
            plugins: BTreeMap::new(),
            path: Some(Self::config_file()?),
        })
    }

    pub fn config_dir() -> Result<PathBuf> {
        dirs::config_dir()
            .map(|dir| dir.join("freeview"))
            .ok_or_else(|| Error::Invalid("configuration directory is unavailable".into()))
    }

    pub fn config_file() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("plugins.json"))
    }

    /// Load the standard configuration file, or defaults when it does not exist.
    pub fn load() -> Result<Self> {
        Self::load_from(Self::config_file()?)
    }

    /// Load a specific JSON file, or defaults when it does not exist.
    pub fn load_from(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        match fs::read_to_string(path) {
            Ok(json) => {
                let mut store: Self = serde_json::from_str(&json).map_err(|error| {
                    Error::Invalid(format!(
                        "invalid plugin settings in {}: {error}",
                        path.display()
                    ))
                })?;
                store.path = Some(path.to_path_buf());
                Ok(store)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self {
                plugins: BTreeMap::new(),
                path: Some(path.to_path_buf()),
            }),
            Err(error) => Err(io_error(path, error)),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn get(&self, name: &str) -> Option<&PluginSettings> {
        self.plugins.get(name)
    }

    pub fn set(&mut self, name: impl Into<String>, settings: PluginSettings) {
        self.plugins.insert(name.into(), settings);
    }

    pub fn remove(&mut self, name: &str) -> Option<PluginSettings> {
        self.plugins.remove(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &PluginSettings)> {
        self.plugins
            .iter()
            .map(|(name, settings)| (name.as_str(), settings))
    }

    pub fn save(&self) -> Result<()> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| Error::Invalid("plugin settings path is not configured".into()))?;
        save_json(path, self)
    }

    pub fn save_to(&mut self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        save_json(path, self)?;
        self.path = Some(path.to_path_buf());
        Ok(())
    }
}

fn save_json(path: &Path, store: &PluginSettingsStore) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| io_error(parent, error))?;
    }
    let json = serde_json::to_string_pretty(store)
        .map_err(|error| Error::Invalid(format!("cannot serialize plugin settings: {error}")))?;
    fs::write(path, json).map_err(|error| io_error(path, error))
}

fn io_error(path: &Path, error: std::io::Error) -> Error {
    Error::Io {
        path: path.to_path_buf(),
        source: error,
    }
}

/// A registry entry together with its persistent enabled state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginStatus {
    pub name: String,
    pub category: String,
    pub enabled: bool,
}

/// Adds enable/disable and configured-parameter behavior without changing `PluginRegistry`.
pub struct PluginManager {
    registry: PluginRegistry,
    settings: PluginSettingsStore,
}

impl PluginManager {
    /// Create a manager with empty settings targeting the standard configuration file.
    pub fn new() -> Result<Self> {
        Ok(Self::from_parts(
            PluginRegistry::default(),
            PluginSettingsStore::new()?,
        ))
    }

    /// Load built-in plugins and their standard persistent settings.
    pub fn load() -> Result<Self> {
        Ok(Self::from_parts(
            PluginRegistry::default(),
            PluginSettingsStore::load()?,
        ))
    }

    /// Load built-in plugins and settings from a specific JSON file.
    pub fn load_from(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self::from_parts(
            PluginRegistry::default(),
            PluginSettingsStore::load_from(path)?,
        ))
    }

    pub fn from_parts(registry: PluginRegistry, settings: PluginSettingsStore) -> Self {
        Self { registry, settings }
    }

    pub fn registry(&self) -> &PluginRegistry {
        &self.registry
    }

    pub fn registry_mut(&mut self) -> &mut PluginRegistry {
        &mut self.registry
    }

    pub fn settings(&self) -> &PluginSettingsStore {
        &self.settings
    }

    pub fn settings_mut(&mut self) -> &mut PluginSettingsStore {
        &mut self.settings
    }

    pub fn list(&self) -> Vec<PluginStatus> {
        self.registry
            .list()
            .into_iter()
            .map(|(name, category)| PluginStatus {
                name: name.to_owned(),
                category: category.to_owned(),
                enabled: self
                    .settings
                    .get(name)
                    .is_none_or(|settings| settings.enabled),
            })
            .collect()
    }

    /// Return the effective settings for a registered plugin.
    pub fn plugin_settings(&self, name: &str) -> Option<PluginSettings> {
        self.registry.get(name)?;
        Some(self.settings.get(name).cloned().unwrap_or_default())
    }

    pub fn is_enabled(&self, name: &str) -> Option<bool> {
        self.registry.get(name)?;
        Some(
            self.settings
                .get(name)
                .is_none_or(|settings| settings.enabled),
        )
    }

    pub fn set_enabled(&mut self, name: &str, enabled: bool) -> Result<()> {
        self.ensure_registered(name)?;
        let mut settings = self.settings.get(name).cloned().unwrap_or_default();
        settings.enabled = enabled;
        self.settings.set(name, settings);
        Ok(())
    }

    pub fn enable(&mut self, name: &str) -> Result<()> {
        self.set_enabled(name, true)
    }

    pub fn disable(&mut self, name: &str) -> Result<()> {
        self.set_enabled(name, false)
    }

    /// Replace the parameters used by `apply` for a registered plugin.
    pub fn configure(&mut self, name: &str, params: PluginParams) -> Result<()> {
        self.ensure_registered(name)?;
        let mut settings = self.settings.get(name).cloned().unwrap_or_default();
        settings.params = params;
        self.settings.set(name, settings);
        Ok(())
    }

    /// Apply a registered, enabled plugin with its configured parameters.
    pub fn apply(&self, name: &str, image: &Image) -> Result<Image> {
        let plugin = self
            .registry
            .get(name)
            .ok_or_else(|| unknown_plugin(name))?;
        let settings = self.settings.get(name).cloned().unwrap_or_default();
        if !settings.enabled {
            return Err(Error::Unsupported(format!("Plugin '{name}' is disabled")));
        }
        plugin.apply(image, &settings.params)
    }

    pub fn save(&self) -> Result<()> {
        self.settings.save()
    }

    pub fn save_to(&mut self, path: impl AsRef<Path>) -> Result<()> {
        self.settings.save_to(path)
    }

    fn ensure_registered(&self, name: &str) -> Result<()> {
        if self.registry.get(name).is_some() {
            Ok(())
        } else {
            Err(unknown_plugin(name))
        }
    }
}

fn unknown_plugin(name: &str) -> Error {
    Error::Unsupported(format!("Plugin '{name}' not found"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    fn temporary_file(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "fv-plugins-{label}-{}-{}.json",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn settings_round_trip_json_with_unknown_fields_tolerated() {
        let path = temporary_file("round-trip");
        let mut store = PluginSettingsStore::load_from(&path).unwrap();
        let params = PluginParams {
            strength: 0.75,
            script: Some("R: 255-r".into()),
            controls: [1, 2, 3, 4, 5, 6, 7, 8],
            seed: 42,
            custom: HashMap::from([("red".into(), 12.5)]),
            ..PluginParams::default()
        };
        store.set(
            "Filter Factory",
            PluginSettings {
                enabled: false,
                params: params.clone(),
            },
        );
        store.save().unwrap();

        let loaded = PluginSettingsStore::load_from(&path).unwrap();
        let settings = loaded.get("Filter Factory").unwrap();
        assert!(!settings.enabled);
        assert_eq!(settings.params, params);
        assert_eq!(loaded.path(), Some(path.as_path()));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn missing_fields_use_enabled_default_parameters() {
        let path = temporary_file("defaults");
        fs::write(
            &path,
            r#"{"plugins":{"Vignette":{"future_field":true}},"future_field":1}"#,
        )
        .unwrap();
        let store = PluginSettingsStore::load_from(&path).unwrap();
        assert_eq!(store.get("Vignette"), Some(&PluginSettings::default()));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn manager_configures_applies_and_persists_state() {
        let path = temporary_file("manager");
        let mut manager = PluginManager::load_from(&path).unwrap();
        assert_eq!(manager.is_enabled("Vignette"), Some(true));
        assert_eq!(manager.is_enabled("missing"), None);
        manager.disable("Vignette").unwrap();
        let image = Image::solid(1, 1, [100, 120, 140, 77]).unwrap();
        assert!(manager.apply("Vignette", &image).is_err());

        let params = PluginParams {
            strength: 1.0,
            custom: HashMap::from([("red".into(), 20.0)]),
            ..PluginParams::default()
        };
        manager.configure("Color Balance", params).unwrap();
        let output = manager.apply("Color Balance", &image).unwrap();
        assert_eq!(output.as_rgba(), &[120, 120, 140, 77]);
        manager.save().unwrap();

        let loaded = PluginManager::load_from(&path).unwrap();
        assert_eq!(loaded.is_enabled("Vignette"), Some(false));
        assert_eq!(
            loaded.apply("Color Balance", &image).unwrap().as_rgba(),
            &[120, 120, 140, 77]
        );
        assert!(
            loaded
                .list()
                .iter()
                .any(|plugin| plugin.name == "Vignette" && !plugin.enabled)
        );
        let _ = fs::remove_file(path);
    }

    #[test]
    fn invalid_json_and_unknown_plugins_are_errors() {
        let path = temporary_file("invalid");
        fs::write(&path, "not json").unwrap();
        assert!(PluginSettingsStore::load_from(&path).is_err());
        let mut manager = PluginManager::load_from(temporary_file("unknown")).unwrap();
        assert!(
            manager
                .configure("missing", PluginParams::default())
                .is_err()
        );
        assert!(manager.enable("missing").is_err());
        let _ = fs::remove_file(path);
    }
}
