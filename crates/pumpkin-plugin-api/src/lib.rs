//! Pumpkin plugin API.
#![warn(missing_docs)]
#![allow(
    clippy::undocumented_unsafe_blocks,
    clippy::option_if_let_else,
    clippy::collection_is_never_read,
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::cargo,
    clippy::panic
)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
//!
//! This crate provides everything needed to write a Pumpkin server plugin compiled
//! to WebAssembly. A plugin consists of a type that implements [`Plugin`], registered
//! with the [`register_plugin!`] macro.
//!
//! # Quick start
//!
//! ```rust,ignore
//! use pumpkin_plugin_api::{Plugin, PluginMetadata, Context, register_plugin, permissions::permissions};
//!
//! struct MyPlugin;
//!
//! impl Plugin for MyPlugin {
//!     fn new() -> Self { MyPlugin }
//!     fn metadata(&self) -> PluginMetadata {
//!         PluginMetadata {
//!             name: "my-plugin".into(),
//!             version: "0.1.0".into(),
//!             authors: vec!["you".into()],
//!             description: "An example plugin.".into(),
//!             dependencies: vec![],
//!             permissions: vec![permissions::NETWORK_DNS.into()],
//!         }
//!     }
//! }
//!
//! register_plugin!(MyPlugin);
//! ```
//!
//! # Persisting data
//!
//! Plugins run as WebAssembly with WASI, so a plugin stores data that survives
//! server restarts by reading and writing its own files with your language's
//! normal file API (for example `std::fs` in Rust). There is no separate
//! storage API; the file system is the storage.
//!
//! Each plugin has a private data folder. To use it:
//!
//! 1. Request the `fs.read.data` and/or `fs.write.data` permissions
//!    (`permissions::FS_READ_DATA` / `permissions::FS_WRITE_DATA`) in your
//!    [`PluginMetadata`]. Without them the folder is not accessible.
//! 2. Get the folder path from the context's `get_data_folder` method inside
//!    `on_load` or `on_unload`. The returned path is the folder as seen from
//!    inside the WASI sandbox.
//! 3. Read and write files under that path with your normal file API.
//!
//! ```rust,ignore
//! fn on_load(&self, context: &Context) -> Result<(), String> {
//!     let path = format!("{}/state.json", context.get_data_folder());
//!     let saved = std::fs::read_to_string(&path).unwrap_or_default();
//!     // ...parse and use `saved`, then later write it back...
//!     Ok(())
//! }
//! ```

use crate::{
    commands::{COMMAND_HANDLERS, COMMAND_SUGGESTION_HANDLERS},
    events::EVENT_HANDLERS,
    logging::WitSubscriber,
    scheduler::TASK_HANDLERS,
    text::TextComponent,
};

/// Block definitions and block type helpers.
pub mod block;
/// Plugin command registration and handling utilities.
pub mod commands;
/// Datapack management and query utilities.
pub mod datapack;
/// Display and interaction entity utilities and builders.
pub mod display;
/// Custom enchantment registration and builder utilities.
pub mod enchantment;
/// Event system and event handlers.
pub mod events;
mod ext;
/// Bedrock UI form builders.
pub mod forms;
pub(crate) mod generated;
/// Unified inventory and container management utilities.
pub mod inventory;
/// Typed item definitions and `ItemStack` construction helpers.
pub mod item;
/// Loading other plugins.
pub mod loader;
/// Specialized mob entity wrappers and helpers.
pub mod mobs;
mod owner;
/// Constants for plugin permissions.
///
/// Use these in your `PluginMetadata` to request access to specific host features.
pub mod permissions;
/// Custom recipe registration and builder utilities.
pub mod recipe;
/// Scheduler utilities.
pub mod scheduler;
/// Scoreboard team management and builder utilities.
pub mod team;
/// Custom world and chunk generation utilities and traits.
pub mod worldgen;

/// Command WIT API re-exports.
pub mod command {
    pub use crate::wit::pumpkin::plugin::command::{
        Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, CommandSuggestion,
        CommandSuggestions, ConsumedArgs, StringType, SuggestionRequest,
    };
}

pub use wit::pumpkin::plugin::{
    advancement as advancement_wit, bedrock_packets, block_entity, boss_bar,
    command as command_wit, common,
    context::{self, Context, MarketplaceMetadata, Server},
    damage_types as damage_types_wit, data_components, datapack as datapack_wit,
    display as display_wit, enchantments as enchantments_wit, entity,
    entity_statuses as entity_statuses_wit,
    entity_types::EntityType,
    event::{self as events_wit, EventType},
    game_events as game_events_wit, gui, i18n, inventory as inventory_wit, ipc, item_stack,
    java_dialogs, java_packets, particles, permission, player, potions as potions_wit,
    recipe as recipe_wit, scoreboard, screens as screens_wit, server, statistics as statistics_wit,
    text, uuid, world,
};

// Convenience re-exports of commonly-used plugin types so plugin authors can
// name them directly (e.g. build an `ItemStack` for a GUI or `/give`).
pub use block::{BlockStateTypeExt, BlockType, BlockTypeExt, IntoBlockKey};
pub use damage_types_wit::DamageType;
pub use datapack::{DatapackInfo, DatapackManager, EnablePosition};
pub use display::{
    BillboardMode, BlockDisplayEntity, DisplayEntity, DisplayEntityExt, DisplayTransformation,
    EntityDisplayExt, InteractionEntity, ItemDisplayEntity, ItemDisplayEntityExt, ItemDisplayMode,
    Quaternionf, TextAlignment, TextDisplayEntity, TextDisplayEntityExt, TransformationBuilder,
    Vector3f,
};
pub use enchantment::{
    AttributeModifierSlot, CustomEnchantment, CustomEnchantmentValue, Enchantment,
    EnchantmentBuilder, EnchantmentError, EnchantmentManager, RegistrableEnchantment,
};
pub use entity_statuses_wit::EntityStatus;
pub use events::{EventHandler, FromIntoEvent};
pub use ext::player::{PlayerCooldownExt, PlayerEnderChestExt};
pub use game_events_wit::GameEvent;
pub use inventory::{Inventory, PlayerInventory};
pub use ipc::{IpcMessage, PluginId};
pub use item::{IntoItemKey, Item, ItemStackExt};
pub use loader::{PluginLoader, register_plugin_loader};
pub use mobs::{
    Ageable, AgeableData, Cat, CatData, Creeper, CreeperData, DyeColor, Enderman, EndermanData,
    EntityCastExt, Fox, FoxData, IronGolem, IronGolemData, MobCast, MobData, Sheep, SheepData,
    Shulker, ShulkerData, Slime, SlimeData, Villager, VillagerData, VillagerProfession, Wolf,
    WolfData, Zombie, ZombieData,
};
pub use potions_wit::PotionType;
pub use recipe::{
    CookingRecipeBuilder, Ingredient, RecipeCategory, RecipeError, RecipeManager,
    RegistrableRecipe, ShapedRecipeBuilder, ShapelessRecipeBuilder,
};
pub use screens_wit::Screen;
pub use statistics_wit::{CustomStatistic, StatisticCategory};
pub use team::{PlayerTeamExt, ScoreboardTeamExt, Team, TeamSettingsBuilder};
pub use wit::pumpkin::plugin::attributes::{Attribute, AttributeModifier, ModifierOperation};
pub use wit::pumpkin::plugin::item_stack::{ItemAttributeModifier, ItemStack};
pub use wit::pumpkin::plugin::player::{
    BedrockMinecraftVersion, BedrockPlayer, JavaMinecraftVersion, JavaPlayer, Player,
};
pub use wit::pumpkin::plugin::scoreboard::{CollisionRule, NametagVisibility, TeamSettings};
pub use wit::pumpkin::plugin::server::Dimension;
pub use wit::pumpkin::plugin::world::{
    Block, BlockDirection, BlockState, BlockStateInfo, Entity, Flammable, LivingEntity, Mob,
    PathNodeType, RayTraceBlockResult, RayTraceEntityResult, RaycastResult, World, WorldBorder,
};
pub use worldgen::{ChunkBuffer, ChunkGenerator, GenerationPhase, GeneratorManager};

/// Advancement WIT API re-exports.
pub mod advancement {
    pub use crate::wit::pumpkin::plugin::advancement::{
        AdvancementDisplay, AdvancementInfo, AdvancementProgress, FrameType,
    };
}

/// Java dialog WIT API re-exports.
pub mod java_dialog {
    pub use crate::wit::pumpkin::plugin::java_dialogs::{
        Action, ActionButton, AfterAction, CustomClickAction, Dialog, DialogBody, DialogInput,
        DialogInputBool, DialogInputNumberRange, DialogInputSingleOption, DialogInputText,
        DialogType, Link, LinkLabel, LinkType,
    };
}

/// WIT-based logging subscriber.
pub mod logging;

#[allow(clippy::too_many_arguments, missing_docs)]
pub mod wit {
    wit_bindgen::generate!({
        path: "../pumpkin-plugin-wit/v0.1",
        world: "plugin",
        chainable_methods: [
            "pumpkin:plugin/command@0.1.0#command",
            "pumpkin:plugin/command@0.1.0#command-node",
            "pumpkin:plugin/text@0.1.0#text-component"
        ]
    });

    use super::Component;
    export!(Component);
}

struct Component;

/// Metadata that describes a plugin to the server.
pub struct PluginMetadata {
    /// The human-readable name of the plugin.
    pub name: String,
    /// The plugin's version string (e.g. `"1.0.0"`).
    pub version: String,
    /// The list of plugin authors.
    pub authors: Vec<String>,
    /// A short description of what the plugin does.
    pub description: String,
    /// The list of plugin dependencies.
    pub dependencies: Vec<String>,
    /// The list of permissions requested by the plugin.
    pub permissions: Vec<String>,
}

/// A plugin as the server sees it.
///
/// The lifecycle the server drives a plugin through, implemented once.
pub struct PluginInstance {
    plugin: Box<dyn Plugin>,
    /// What this plugin's registrations are attributed to, so they can be
    /// dropped with it. See [`owner`].
    owner: owner::OwnerId,
}

impl PluginInstance {
    /// Wraps a plugin so the server can drive it.
    #[must_use]
    pub fn new(plugin: Box<dyn Plugin>) -> Self {
        Self {
            plugin,
            owner: owner::new_owner(),
        }
    }

    /// Unwraps the plugin, for a loader taking one of its plugins back.
    #[must_use]
    pub fn into_plugin(self) -> Box<dyn Plugin> {
        self.plugin
    }

    /// Runs `f` against the plugin, with the plugin marked as the one being
    /// called into so that anything it registers is attributed to it.
    fn with<T>(&self, f: impl FnOnce(&dyn Plugin) -> T) -> T {
        let _entered = owner::enter(self.owner);

        f(&*self.plugin)
    }
}

impl wit::exports::pumpkin::plugin::plugin_instance::GuestPlugin for PluginInstance {
    /// WIT entry point — delegates to [`Plugin::metadata`].
    fn metadata(&self) -> wit::pumpkin::plugin::metadata::PluginMetadata {
        let metadata = self.with(|plugin| plugin.metadata());
        wit::pumpkin::plugin::metadata::PluginMetadata {
            name: metadata.name,
            version: metadata.version,
            authors: metadata.authors,
            description: metadata.description,
            dependencies: metadata.dependencies,
            permissions: metadata.permissions,
        }
    }

    /// WIT entry point — delegates to [`Plugin::on_load`].
    fn on_load(&self, context: Context) -> Result<(), String> {
        self.with(|plugin| plugin.on_load(context))
    }

    /// WIT entry point — delegates to [`Plugin::on_unload`].
    fn on_unload(&self, context: Context) -> Result<(), String> {
        let result = self.with(|plugin| plugin.on_unload(context));

        // Whatever the plugin registered goes with it, so a plugin loaded into
        // this component leaves nothing behind when it is unloaded again.
        owner::purge(self.owner);

        result
    }

    /// WIT entry point — delegates to [`Plugin::handle_ipc_message`].
    fn on_ipc_message(&self, sender: PluginId, message: IpcMessage) -> Result<IpcMessage, String> {
        self.with(|plugin| plugin.handle_ipc_message(sender, message))
    }
}

impl wit::exports::pumpkin::plugin::plugin_instance::Guest for Component {
    type Plugin = PluginInstance;

    /// WIT entry point — builds this component's own plugin.
    fn main_plugin() -> wit::exports::pumpkin::plugin::plugin_instance::Plugin {
        let _ = tracing::subscriber::set_global_default(WitSubscriber::new());

        wit::exports::pumpkin::plugin::plugin_instance::Plugin::new(PluginInstance::new(
            build_plugin(),
        ))
    }
}

impl wit::exports::pumpkin::plugin::plugin_loader::Guest for Component {
    /// WIT entry point — asks the loader `loader_id` whether it handles `path`.
    fn can_load(loader_id: u32, path: String) -> bool {
        loader::can_load(loader_id, &path)
    }

    /// WIT entry point — asks the loader `loader_id` to load `path`.
    fn load(
        loader_id: u32,
        path: String,
    ) -> Result<
        wit::exports::pumpkin::plugin::plugin_loader::Plugin,
        wit::exports::pumpkin::plugin::plugin_loader::LoaderError,
    > {
        loader::load(loader_id, &path)
    }

    /// WIT entry point — asks whether plugins from `loader_id` may be unloaded.
    fn can_unload(loader_id: u32) -> bool {
        loader::can_unload(loader_id)
    }

    /// WIT entry point — hands a plugin back to the loader that produced it.
    fn unload(
        loader_id: u32,
        plugin: wit::exports::pumpkin::plugin::plugin_loader::Plugin,
    ) -> Result<(), wit::exports::pumpkin::plugin::plugin_loader::LoaderError> {
        loader::unload(loader_id, plugin)
    }
}

impl wit::Guest for Component {
    /// WIT entry point — dispatches an incoming event to the registered handler for `event_id`.
    ///
    /// Returns the event unchanged if no handler is registered for the given id.
    fn handle_event(event_id: u32, server: Server, event: events::Event) -> events::Event {
        let _owner = owner::enter_for(owner::Kind::Event, event_id);
        let handler = EVENT_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&event_id)
            .cloned();
        if let Some(handler) = handler {
            handler.handle_erased(server, event)
        } else {
            event
        }
    }

    /// WIT entry point — dispatches an incoming command invocation to the registered handler for `command_id`.
    ///
    /// Returns a [`CommandError`](command::CommandError) if no handler is registered for the given id.
    fn handle_command(
        command_id: u32,
        sender: command::CommandSender,
        server: Server,
        args: command::ConsumedArgs,
    ) -> Result<i32, command::CommandError> {
        let _owner = owner::enter_for(owner::Kind::Command, command_id);
        let handler = COMMAND_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&command_id)
            .cloned();
        handler.map_or_else(
            || {
                Err(command::CommandError::CommandFailed(TextComponent::text(
                    &format!("no handler registered for command id {command_id}"),
                )))
            },
            |handler| handler.handle(sender, server, args),
        )
    }

    /// WIT entry point — dispatches an incoming command suggestion request to the registered handler.
    fn handle_command_suggestion(
        handler_id: u32,
        sender: command::CommandSender,
        server: Server,
        request: command::SuggestionRequest,
    ) -> command::CommandSuggestions {
        let _owner = owner::enter_for(owner::Kind::CommandSuggestion, handler_id);
        let handler = COMMAND_SUGGESTION_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&handler_id)
            .cloned();
        if let Some(handler) = handler {
            handler.suggest(sender, server, request)
        } else {
            command::CommandSuggestions {
                start: request.start,
                length: 0,
                values: Vec::new(),
            }
        }
    }

    /// WIT entry point — dispatches a scheduled task invocation to the registered handler for `handler_id`.
    fn handle_task(handler_id: u32, server: Server) {
        let _owner = owner::enter_for(owner::Kind::Task, handler_id);
        let handler = TASK_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(handler_id);
        if let Some(handler) = handler {
            handler(server);
        }
    }

    fn handle_ai_goal_can_start(goal_id: u32, server: Server, entity: entity::Entity) -> bool {
        let _owner = owner::enter_for(owner::Kind::AiGoal, goal_id);
        let goal = crate::ai::AI_GOAL_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(goal_id);
        if let Some(goal) = goal {
            goal.can_start(server, entity)
        } else {
            false
        }
    }

    fn handle_ai_goal_should_continue(
        goal_id: u32,
        server: Server,
        entity: entity::Entity,
    ) -> bool {
        let _owner = owner::enter_for(owner::Kind::AiGoal, goal_id);
        let goal = crate::ai::AI_GOAL_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(goal_id);
        if let Some(goal) = goal {
            goal.should_continue(server, entity)
        } else {
            false
        }
    }

    fn handle_ai_goal_start(goal_id: u32, server: Server, entity: entity::Entity) {
        let _owner = owner::enter_for(owner::Kind::AiGoal, goal_id);
        let goal = crate::ai::AI_GOAL_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(goal_id);
        if let Some(goal) = goal {
            goal.start(server, entity);
        }
    }

    fn handle_ai_goal_tick(goal_id: u32, server: Server, entity: entity::Entity) {
        let _owner = owner::enter_for(owner::Kind::AiGoal, goal_id);
        let goal = crate::ai::AI_GOAL_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(goal_id);
        if let Some(goal) = goal {
            goal.tick(server, entity);
        }
    }

    fn handle_ai_goal_stop(goal_id: u32, server: Server, entity: entity::Entity) {
        let _owner = owner::enter_for(owner::Kind::AiGoal, goal_id);
        let goal = crate::ai::AI_GOAL_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(goal_id);
        if let Some(goal) = goal {
            goal.stop(server, entity);
        }
    }

    fn handle_generate_phase(
        generator_id: u32,
        phase: wit::pumpkin::plugin::world::GenerationPhase,
        chunk: wit::pumpkin::plugin::world::ChunkBuffer,
    ) {
        let _owner = owner::enter_for(owner::Kind::Generator, generator_id);
        let generator = crate::worldgen::GENERATOR_HANDLERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&generator_id)
            .cloned();
        if let Some(generator) = generator {
            let mut buffer = crate::worldgen::ChunkBuffer::new(chunk);
            match phase {
                wit::pumpkin::plugin::world::GenerationPhase::Biomes => {
                    generator.generate_biomes(&mut buffer);
                }
                wit::pumpkin::plugin::world::GenerationPhase::Noise => {
                    generator.generate_noise(&mut buffer);
                }
                wit::pumpkin::plugin::world::GenerationPhase::Surface => {
                    generator.generate_surface(&mut buffer);
                }
                wit::pumpkin::plugin::world::GenerationPhase::Features => {
                    generator.generate_features(&mut buffer);
                }
            }
        }
    }
}

/// Convenience alias for `core::result::Result<T, String>` used throughout the plugin API.
pub type Result<T, E = String> = core::result::Result<T, E>;

/// The trait that every Pumpkin plugin must implement.
///
/// Use the [`register_plugin!`] macro to register your implementation with the runtime.
/// Lifecycle and IPC callbacks use shared references so the runtime can safely re-enter a
/// plugin. Implementations that mutate plugin state must use thread-safe interior mutability.
/// Do not hold a non-reentrant lock across a host API call: that call may synchronously deliver
/// an event or IPC callback back into the same plugin before the original call returns.
pub trait Plugin: Send + Sync {
    /// Creates a new instance of the plugin.
    ///
    /// Called once by the runtime before [`on_load`](Plugin::on_load).
    fn new() -> Self
    where
        Self: Sized;

    /// Returns the metadata for this plugin.
    fn metadata(&self) -> PluginMetadata;

    /// Called when the plugin is loaded by the server.
    ///
    /// Use this to register event handlers, commands, and perform any setup work.
    fn on_load(&self, _context: Context) -> Result<()> {
        Ok(())
    }

    /// Called when the plugin is unloaded by the server.
    ///
    /// Use this to clean up any resources acquired during [`on_load`](Plugin::on_load).
    fn on_unload(&self, _context: Context) -> Result<()> {
        Ok(())
    }

    /// Called when the plugin receives a message from another plugin.
    fn handle_ipc_message(
        &self,
        _sender: PluginId,
        _message: IpcMessage,
    ) -> Result<IpcMessage, String> {
        Err("This plugin cannot receive messages.".to_string())
    }
}

unsafe extern "Rust" {
    /// Builds the plugin this component provides.
    ///
    /// Defined by [`register_plugin!`] in the plugin's own crate, which is how
    /// this crate reaches a type it cannot name.
    #[link_name = "__pumpkin_build_plugin"]
    fn __pumpkin_build_plugin() -> Box<dyn Plugin>;
}

/// Builds the plugin this component provides.
fn build_plugin() -> Box<dyn Plugin> {
    // SAFETY: `register_plugin!` defines this symbol with exactly this
    // signature, and a component without it does not link.
    unsafe { __pumpkin_build_plugin() }
}

/// Registers the provided type as a Pumpkin plugin.
///
/// This macro generates the WebAssembly export entry point that the server uses to
/// instantiate the plugin. The type must implement the [`Plugin`] trait.
///
/// # Example
/// ```rust,ignore
/// register_plugin!(MyPlugin);
/// ```
#[macro_export]
macro_rules! register_plugin {
    ($plugin_type:ty) => {
        #[doc(hidden)]
        #[unsafe(no_mangle)]
        pub fn __pumpkin_build_plugin() -> ::std::boxed::Box<dyn $crate::Plugin> {
            ::std::boxed::Box::new(<$plugin_type as $crate::Plugin>::new())
        }
    };
}
/// AI and mob goal utilities.
pub mod ai;
/// Persistent custom data containers (Bukkit-style `PersistentDataHolder`).
pub mod persistent_data;
pub use persistent_data::PersistentDataHolder;
/// Game rules definitions and values.
pub use wit::pumpkin::plugin::game_rules::{GameRule, GameRuleValue};
