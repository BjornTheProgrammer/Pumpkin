//! Which plugin a registration belongs to.
//!
//! The handler tables in this crate are keyed by plain ids and know nothing
//! about who filled them. That was fine while one component held one plugin:
//! the tables simply died with it. A plugin that loads other plugins shares
//! its tables with them, and a loaded plugin that is unloaded again would
//! otherwise leave its handlers behind for as long as its loader lives.
//!
//! The rule is that a registration belongs to the plugin the server is calling
//! into at the time. Lifecycle calls name that plugin directly. Handler
//! dispatch looks it up from the handler being run, so whatever a handler
//! registers is attributed to the same plugin as the handler itself. Once a
//! plugin's `on_unload` has returned, everything attributed to it is dropped.

use std::{
    cell::Cell,
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

/// Identifies one [`PluginInstance`](crate::PluginInstance) within the component.
pub(crate) type OwnerId = u32;

/// The table a registration lives in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Event,
    Command,
    CommandSuggestion,
    Task,
    AiGoal,
    Generator,
    Loader,
}

static NEXT_OWNER: AtomicU32 = AtomicU32::new(0);

/// Every registration that has an owner, by table and id.
static OWNED: Mutex<BTreeMap<(Kind, u32), OwnerId>> = Mutex::new(BTreeMap::new());

thread_local! {
    /// The plugin the server is calling into on this thread, if known.
    ///
    /// Thread-local rather than global because a native plugin may be called
    /// from several server threads at once, and each call has to attribute
    /// its own registrations.
    static CURRENT: Cell<Option<OwnerId>> = const { Cell::new(None) };
}

/// Allocates an id for a new plugin.
#[must_use]
pub(crate) fn new_owner() -> OwnerId {
    NEXT_OWNER.fetch_add(1, Ordering::Relaxed)
}

/// Marks `owner` as the plugin being called into until the guard is dropped.
#[must_use]
pub(crate) fn enter(owner: OwnerId) -> Entered {
    let previous = CURRENT.with(|current| current.replace(Some(owner)));
    Entered { previous }
}

/// Like [`enter`], for whichever plugin owns registration `id` in `kind`.
///
/// Marks nothing, and returns `None`, when the registration has no owner.
#[must_use]
pub(crate) fn enter_for(kind: Kind, id: u32) -> Option<Entered> {
    let owner = OWNED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(kind, id))
        .copied()?;

    Some(enter(owner))
}

/// Attributes registration `id` in `kind` to the plugin being called into.
///
/// Does nothing outside a call the server made into a plugin, so anything
/// registered from a plugin's constructor stays around for the component's
/// lifetime, as it always has.
pub(crate) fn claim(kind: Kind, id: u32) {
    if let Some(owner) = CURRENT.with(Cell::get) {
        OWNED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((kind, id), owner);
    }
}

/// Drops every registration attributed to `owner` from every table.
pub(crate) fn purge(owner: OwnerId) {
    let released: Vec<(Kind, u32)> = {
        let mut owned = OWNED.lock().unwrap_or_else(|e| e.into_inner());
        let released = owned
            .iter()
            .filter(|(_, registered_by)| **registered_by == owner)
            .map(|(key, _)| *key)
            .collect();
        owned.retain(|_, registered_by| *registered_by != owner);
        released
    };

    for (kind, id) in released {
        match kind {
            Kind::Event => {
                crate::events::EVENT_HANDLERS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
            }
            Kind::Command => {
                crate::commands::COMMAND_HANDLERS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
            }
            Kind::CommandSuggestion => {
                crate::commands::COMMAND_SUGGESTION_HANDLERS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
            }
            Kind::Task => {
                crate::scheduler::TASK_HANDLERS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(id);
            }
            Kind::AiGoal => {
                crate::ai::AI_GOAL_HANDLERS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(id);
            }
            Kind::Generator => {
                crate::worldgen::GENERATOR_HANDLERS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
            }
            Kind::Loader => crate::loader::forget(id),
        }
    }
}

/// Restores the previously current plugin when dropped.
#[must_use = "the plugin is only marked as current while this guard lives"]
pub(crate) struct Entered {
    previous: Option<OwnerId>,
}

impl Drop for Entered {
    fn drop(&mut self) {
        CURRENT.with(|current| current.set(self.previous));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheduler::TASK_HANDLERS;

    fn register_task() -> u32 {
        TASK_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .register(std::sync::Arc::new(|_| {}))
    }

    fn task_exists(id: u32) -> bool {
        TASK_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .is_some()
    }

    #[test]
    fn purge_drops_only_what_the_plugin_registered() {
        let mine = new_owner();
        let theirs = new_owner();

        let owned = {
            let _entered = enter(mine);
            let id = register_task();
            claim(Kind::Task, id);
            id
        };
        let other = {
            let _entered = enter(theirs);
            let id = register_task();
            claim(Kind::Task, id);
            id
        };
        let unowned = register_task();
        claim(Kind::Task, unowned);

        purge(mine);

        assert!(!task_exists(owned));
        assert!(task_exists(other));
        assert!(task_exists(unowned));
    }

    #[test]
    fn dispatch_attributes_to_the_handler_owner() {
        let plugin = new_owner();

        let handler = {
            let _entered = enter(plugin);
            let id = register_task();
            claim(Kind::Task, id);
            id
        };

        // A registration made while running the handler belongs to the same
        // plugin as the handler.
        let nested = {
            let _entered = enter_for(Kind::Task, handler).expect("handler has an owner");
            let id = register_task();
            claim(Kind::Task, id);
            id
        };

        assert!(enter_for(Kind::Task, nested).is_some());
        purge(plugin);
        assert!(!task_exists(handler));
        assert!(!task_exists(nested));
        assert!(enter_for(Kind::Task, nested).is_none());
    }

    #[test]
    fn leaving_restores_the_previous_plugin() {
        let outer = new_owner();
        let inner = new_owner();

        let _outer = enter(outer);
        {
            let _inner = enter(inner);
            assert_eq!(CURRENT.with(Cell::get), Some(inner));
        };
        assert_eq!(CURRENT.with(Cell::get), Some(outer));
    }
}
