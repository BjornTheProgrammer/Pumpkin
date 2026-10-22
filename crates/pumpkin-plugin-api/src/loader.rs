//! Loading other plugins.
//!
//! A plugin can teach the server to load plugin formats the server does not
//! understand itself — Lua scripts, JavaScript bundles, archives, anything —
//! by implementing [`PluginLoader`] and handing it to
//! [`register_plugin_loader`]. This is the plugin-side mirror of the server's
//! own loader interface; a loader written here is treated exactly like one the
//! server ships with.
//!
//! ```rust,ignore
//! use pumpkin_plugin_api::{
//!     Context, Plugin, PluginMetadata, Result, register_plugin_loader,
//!     loader::{LoaderError, PluginLoader},
//! };
//!
//! struct LuaLoader;
//!
//! impl PluginLoader for LuaLoader {
//!     fn can_load(&self, path: &str) -> bool {
//!         path.ends_with(".lua")
//!     }
//!
//!     fn load(&self, path: &str) -> core::result::Result<Box<dyn Plugin>, LoaderError> {
//!         LuaPlugin::from_file(path)
//!             .map(|plugin| Box::new(plugin) as Box<dyn Plugin>)
//!             .map_err(|err| LoaderError::LibraryLoad(err.to_string()))
//!     }
//! }
//!
//! // ...inside your plugin's `on_load`:
//! fn on_load(&self, context: Context) -> Result<()> {
//!     register_plugin_loader(&context, LuaLoader)
//! }
//! ```
//!
//! # How the server drives a loader
//!
//! Every plugin file the server cannot load itself is offered to each
//! registered loader through [`can_load`](PluginLoader::can_load). The first
//! loader to claim it gets [`load`](PluginLoader::load), and the plugin it
//! returns is then driven like any other: the server calls its `on_load`,
//! delivers it events and commands, and calls its `on_unload` before asking the
//! loader to [`unload`](PluginLoader::unload) it.
//!
//! Registration takes effect once the call that registered the loader returns,
//! because the server cannot call back into a plugin that is still running.
//! Registering from `on_load` is the usual case and completes before the server
//! reports your plugin as loaded; registering from a command or event handler
//! works too and takes effect shortly after that handler returns.
//!
//! # Limits
//!
//! Plugins loaded this way live inside the plugin that loaded them. They get
//! their own name, data folder, commands and permission namespace, but not
//! their own sandbox: they run under the loading plugin's permissions, and any
//! permission they request that it does not hold is dropped. They are also
//! unloaded when the loading plugin is.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::wit::exports::pumpkin::plugin::plugin_loader::Plugin as PluginHandle;
use crate::wit::pumpkin::plugin::context::Context;
use crate::{Plugin, PluginInstance};

pub use crate::wit::exports::pumpkin::plugin::plugin_loader::{ApiVersionMismatch, LoaderError};

/// Loads plugins the server cannot load by itself.
///
/// The plugin-side mirror of the server's loader interface. See the
/// [module documentation](self) for the full picture.
pub trait PluginLoader: Send + Sync + 'static {
    /// Whether this loader handles the plugin file at `path`.
    ///
    /// `path` is the file as the server sees it, which is generally outside
    /// this plugin's sandbox. Decide from the path alone and leave reading the
    /// file to [`load`](PluginLoader::load).
    fn can_load(&self, path: &str) -> bool;

    /// Builds the plugin stored at `path`.
    ///
    /// Only construct it here. The server calls the returned plugin's `on_load`
    /// afterwards, which is where its setup work belongs.
    fn load(&self, path: &str) -> Result<Box<dyn Plugin>, LoaderError>;

    /// Whether plugins from this loader can be unloaded while the server runs.
    ///
    /// Returning `false` keeps them resident, and inactive, until shutdown.
    fn can_unload(&self) -> bool {
        true
    }

    /// Releases a plugin previously returned by [`load`](PluginLoader::load).
    ///
    /// Called after the plugin's `on_unload`, and only if
    /// [`can_unload`](PluginLoader::can_unload) returns `true`. The default
    /// implementation simply drops it.
    fn unload(&self, plugin: Box<dyn Plugin>) -> Result<(), LoaderError> {
        drop(plugin);
        Ok(())
    }
}

static LOADERS: Mutex<BTreeMap<u32, Arc<dyn PluginLoader>>> = Mutex::new(BTreeMap::new());
static NEXT_LOADER_ID: AtomicU32 = AtomicU32::new(0);

/// Registers a loader so the server offers it plugin files nothing else claims.
///
/// Usually called from your plugin's `on_load`. Registration takes effect once
/// `on_load` returns, and every plugin file already waiting for a loader is
/// then offered to it. Calling it from a command or event handler works as
/// well; the loader is registered shortly after that handler returns.
///
/// # Errors
///
/// Returns an error if the server refuses the registration.
pub fn register_plugin_loader<L: PluginLoader>(context: &Context, loader: L) -> Result<(), String> {
    let loader_id = NEXT_LOADER_ID.fetch_add(1, Ordering::Relaxed);

    LOADERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(loader_id, Arc::new(loader));

    let result = context.register_plugin_loader(loader_id);

    if result.is_ok() {
        crate::owner::claim(crate::owner::Kind::Loader, loader_id);
    } else {
        forget(loader_id);
    }

    result
}

/// Drops the loader registered under `loader_id`, if any.
pub(crate) fn forget(loader_id: u32) {
    LOADERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&loader_id);
}

/// Runs `f` against the loader registered under `loader_id`.
///
/// The plugin that registered the loader is marked as the one being called
/// into meanwhile, so anything the loader registers belongs to that plugin.
fn with_loader<T>(loader_id: u32, f: impl FnOnce(&dyn PluginLoader) -> T) -> Option<T> {
    let _owner = crate::owner::enter_for(crate::owner::Kind::Loader, loader_id);
    // Cloned out so the table is not locked while the loader runs, since it
    // may register further loaders.
    let loader = LOADERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&loader_id)
        .cloned()?;
    Some(f(&*loader))
}

/// The error for a loader id the server used but this plugin does not know.
fn unknown_loader(loader_id: u32) -> LoaderError {
    LoaderError::RuntimeError(format!("No plugin loader registered under id {loader_id}"))
}

/// WIT entry point — mirrors `PluginLoader::can_load`.
pub(crate) fn can_load(loader_id: u32, path: &str) -> bool {
    with_loader(loader_id, |loader| loader.can_load(path)).unwrap_or(false)
}

/// WIT entry point — mirrors `PluginLoader::load`.
pub(crate) fn load(loader_id: u32, path: &str) -> Result<PluginHandle, LoaderError> {
    let plugin = with_loader(loader_id, |loader| loader.load(path))
        .ok_or_else(|| unknown_loader(loader_id))??;

    Ok(PluginHandle::new(PluginInstance::new(plugin)))
}

/// WIT entry point — mirrors `PluginLoader::can_unload`.
pub(crate) fn can_unload(loader_id: u32) -> bool {
    with_loader(loader_id, PluginLoader::can_unload).unwrap_or(false)
}

/// WIT entry point — mirrors `PluginLoader::unload`.
///
/// The server only hands back a plugin the named loader produced, and gives up
/// its own handle in doing so.
pub(crate) fn unload(loader_id: u32, plugin: PluginHandle) -> Result<(), LoaderError> {
    let plugin = plugin.into_inner::<PluginInstance>().into_plugin();

    with_loader(loader_id, |loader| loader.unload(plugin))
        .ok_or_else(|| unknown_loader(loader_id))?
}
