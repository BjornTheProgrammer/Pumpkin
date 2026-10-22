//! Plugin loaders that live inside a plugin.
//!
//! A loaded plugin can register a [`PluginLoader`] of its own through
//! `context.register-plugin-loader`, which is how the server learns to load
//! plugin formats it does not understand itself. This module holds the host
//! side of that: thin proxies that forward every call of the `PluginLoader` and
//! [`Plugin`] traits into the plugin that provided them.
//!
//! Nothing here owns state. The loading plugin identifies its loaders by
//! `loader_id` and the plugins it produced by `handle`; both are opaque to the
//! server, exactly as the `Box<dyn Any>` loader data of a host-side loader is.

use std::{
    any::Any,
    future::Future,
    path::Path,
    pin::Pin,
    sync::{Arc, Mutex, Weak},
};

use pumpkin_core::plugin::{
    BoxFuture, Context, Plugin, PluginFuture,
    loader::{LoaderError, PluginLoadFuture, PluginLoader, PluginUnloadFuture},
};
use pumpkin_wasm_host_common::plugin::WasmPlugin;
use wasmtime::component::ResourceAny;

use crate::runtime;

/// Registers every loader `wasm_plugin` queued during the call that just returned.
///
/// Registration is deferred because `register-plugin-loader` runs while the
/// store is busy with the guest call, and registering makes the plugin manager
/// call straight back into this same guest to offer it unclaimed files.
/// Registering here, off the guest call, is what keeps that from deadlocking.
///
/// The loaders are attributed to the plugin `context` belongs to: plugins they
/// load become its children.
pub async fn register_pending_loaders(wasm_plugin: Arc<WasmPlugin>, context: Arc<Context>) {
    let name = &context.get_metadata().name;

    // A plugin these loaders load is registered the same way once its own
    // `on_load` returns, so one pass covers loaders registering loaders.
    let pending = match wasm_plugin
        .store
        .call(|state| std::mem::take(&mut state.pending_loader_registrations))
        .await
    {
        Ok(pending) => pending,
        Err(err) => {
            tracing::error!("Could not read the plugin loaders \"{name}\" queued: {err}");
            return;
        }
    };

    for loader_id in pending {
        let loader = Arc::new(HostedPluginLoader::new(
            Arc::downgrade(&wasm_plugin),
            name.clone(),
            loader_id,
        ));
        context.register_plugin_loader(loader).await;
    }
}

/// [`register_pending_loaders`], in the shape of
/// [`WasmPlugin::register_pending_loaders`].
pub fn register_pending_loaders_boxed(
    wasm_plugin: Arc<WasmPlugin>,
    context: Arc<Context>,
) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(register_pending_loaders(wasm_plugin, context))
}

/// The resource handle of a plugin living inside its loader's component.
///
/// `ResourceAny` is `Copy`, but the guest takes ownership of the handle in
/// `unload`, after which any copy is dangling. So the server keeps a single
/// slot instead, shared by the [`HostedPlugin`] it drives and the loader data
/// it hands back to `unload`. Unloading empties the slot, and every later call
/// through the plugin fails with a plain message rather than a wasmtime error
/// about an unknown handle.
type HandleSlot = Arc<Mutex<Option<ResourceAny>>>;

/// The handle in `slot`, or `None` once the plugin has been unloaded.
fn handle(slot: &HandleSlot) -> Option<ResourceAny> {
    *slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The loader data the server keeps for a plugin produced by a hosted loader.
///
/// Mirrors the `Box<dyn Any>` a host-side loader returns: it is handed straight
/// back to `unload` and is meaningful only to the plugin that created it. Here
/// that is the plugin's own resource handle, which `unload` takes ownership of.
struct HostedLoaderData {
    loader_id: u32,
    handle: HandleSlot,
}

/// A [`PluginLoader`] implemented by a loaded plugin.
pub struct HostedPluginLoader {
    owner: Weak<WasmPlugin>,
    owner_name: String,
    loader_id: u32,
}

impl HostedPluginLoader {
    /// Creates a proxy for loader `loader_id` of the plugin named `owner_name`.
    #[must_use]
    pub const fn new(owner: Weak<WasmPlugin>, owner_name: String, loader_id: u32) -> Self {
        Self {
            owner,
            owner_name,
            loader_id,
        }
    }

    /// The plugin backing this loader, or an error if it has been unloaded.
    fn owner(&self) -> Result<Arc<WasmPlugin>, LoaderError> {
        self.owner.upgrade().ok_or_else(|| {
            LoaderError::RuntimeError(format!(
                "Plugin \"{}\" providing this loader is no longer loaded",
                self.owner_name
            ))
        })
    }
}

impl PluginLoader for HostedPluginLoader {
    fn load<'a>(&'a self, path: &'a Path) -> PluginLoadFuture<'a> {
        Box::pin(async move {
            let owner = self.owner()?;
            let path = path.to_string_lossy().into_owned();

            let resource = runtime::loader_load(&owner, self.loader_id, path)
                .await
                .map_err(|err| LoaderError::RuntimeError(err.to_string()))??;

            let metadata = runtime::call_metadata(&owner, resource)
                .await
                .map_err(|err| LoaderError::RuntimeError(err.to_string()))?;

            let handle: HandleSlot = Arc::new(Mutex::new(Some(resource)));

            let instance = Arc::new(HostedPlugin {
                owner: self.owner.clone(),
                owner_name: self.owner_name.clone(),
                handle: handle.clone(),
            });

            let data = HostedLoaderData {
                loader_id: self.loader_id,
                handle,
            };

            Ok((
                instance as Arc<dyn Plugin>,
                metadata,
                Box::new(data) as Box<dyn Any + Send + Sync>,
            ))
        })
    }

    fn can_load<'a>(&'a self, path: &'a Path) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let Ok(owner) = self.owner() else {
                return false;
            };

            let path = path.to_string_lossy().into_owned();
            match runtime::loader_can_load(&owner, self.loader_id, path.clone()).await {
                Ok(can_load) => can_load,
                Err(err) => {
                    tracing::error!(
                        "Loader {} of plugin \"{}\" failed to answer can_load for {path}: {err}",
                        self.loader_id,
                        self.owner_name
                    );
                    false
                }
            }
        })
    }

    fn unload(&self, data: Box<dyn Any + Send + Sync>) -> PluginUnloadFuture<'_> {
        Box::pin(async move {
            let data = data
                .downcast::<HostedLoaderData>()
                .map_err(|_| LoaderError::InvalidLoaderData)?;

            // Taken, not copied: from here on the guest owns the handle.
            let resource = data
                .handle
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
                .ok_or(LoaderError::InvalidLoaderData)?;

            let owner = self.owner()?;

            runtime::loader_unload(&owner, data.loader_id, resource)
                .await
                .map_err(|err| LoaderError::RuntimeError(err.to_string()))?
        })
    }

    fn can_unload(&self) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let Ok(owner) = self.owner() else {
                // The plugin backing this loader is gone, so nothing it loaded
                // can be handed back to it either.
                return false;
            };

            match runtime::loader_can_unload(&owner, self.loader_id).await {
                Ok(can_unload) => can_unload,
                Err(err) => {
                    tracing::error!(
                        "Loader {} of plugin \"{}\" failed to answer can_unload: {err}",
                        self.loader_id,
                        self.owner_name
                    );
                    false
                }
            }
        })
    }

    fn owner(&self) -> Option<&str> {
        Some(&self.owner_name)
    }
}

/// A plugin that lives inside the plugin which loaded it.
///
/// It has its own metadata, data folder, command and permission namespace, but
/// no sandbox of its own: it runs in its loader's store, under its loader's
/// permissions.
pub struct HostedPlugin {
    owner: Weak<WasmPlugin>,
    owner_name: String,
    handle: HandleSlot,
}

impl HostedPlugin {
    /// The plugin hosting this one, or an error if it has been unloaded.
    fn owner(&self) -> Result<Arc<WasmPlugin>, String> {
        self.owner.upgrade().ok_or_else(|| {
            format!(
                "Plugin \"{}\" hosting this plugin is no longer loaded",
                self.owner_name
            )
        })
    }

    /// This plugin's handle, or an error once it has been unloaded.
    fn handle(&self) -> Result<ResourceAny, String> {
        handle(&self.handle).ok_or_else(|| {
            format!(
                "Plugin hosted by \"{}\" has already been unloaded",
                self.owner_name
            )
        })
    }
}

impl Plugin for HostedPlugin {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let owner = self.owner()?;

            // Unlike the component's own plugin, this leaves the store's WASI
            // context, permissions and name alone: a hosted plugin runs inside
            // its loader's sandbox and must not redefine it.
            let result = runtime::call_on_load(&owner, self.handle()?, context.clone(), |_| {})
                .await
                .map_err(|err| err.to_string())
                .flatten();

            if result.is_ok() {
                register_pending_loaders(owner, context).await;
            }

            result
        })
    }

    fn on_unload(&self, context: Arc<Context>) -> PluginFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let owner = self.owner()?;

            runtime::call_on_unload(&owner, self.handle()?, context)
                .await
                .map_err(|err| err.to_string())
                .flatten()
        })
    }

    fn on_ipc_message(
        &self,
        sender: &str,
        message: &[u8],
    ) -> PluginFuture<'_, Result<Vec<u8>, String>> {
        let sender = sender.to_owned();
        let message = message.to_owned();

        Box::pin(async move {
            let owner = self.owner()?;

            runtime::call_on_ipc_message(&owner, self.handle()?, &sender, &message)
                .await
                .map_err(|err| err.to_string())
                .flatten()
        })
    }
}
