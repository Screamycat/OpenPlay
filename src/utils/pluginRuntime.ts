import { invoke } from "@tauri-apps/api/core";
import type { Game } from "../types/game";
import type {
  PluginCommandRequest,
  PluginCommandResult,
  PluginInfo,
  PluginLaunchCommand,
  PluginLaunchContext,
  PluginPlayAction,
  ResolvedPluginPlayAction,
} from "../types/plugins";

export interface PluginSlotAction {
  id: string;
  label: string;
  icon?: "sparkles" | "trophy" | "folder" | "refresh" | string;
  title?: string;
  onClick: (context: any) => Promise<void> | void;
}

interface RegisteredAction extends PluginSlotAction {
  pluginId: string;
  slot: string;
}

interface RegisteredPlayAction extends PluginPlayAction {
  pluginId: string;
  fullActionId: string;
}

type EventHandler = (...args: any[]) => void;

interface PluginInstance {
  pluginId: string;
  fingerprint: string;
  config: Record<string, any>;
  permissions: Set<string>;
  unsubscribers: Array<() => void>;
  intervals: Array<ReturnType<typeof setInterval>>;
}

function buildMergedConfig(plugin: PluginInfo): Record<string, any> {
  const merged: Record<string, any> = {};
  if (plugin.manifest.settings) {
    for (const s of plugin.manifest.settings) {
      merged[s.id] = s.default;
    }
  }
  if (plugin.config_values && typeof plugin.config_values === "object") {
    for (const [k, v] of Object.entries(plugin.config_values)) {
      if (v !== undefined) {
        merged[k] = v;
      }
    }
  }
  return merged;
}

class PluginRuntimeManager {
  private registeredActions: RegisteredAction[] = [];
  private registeredPlayActions: RegisteredPlayAction[] = [];
  private eventListeners: Map<string, Array<{ pluginId: string; handler: EventHandler }>> = new Map();
  private activeInstances: Map<string, PluginInstance> = new Map();
  private slotSubscribers: Array<() => void> = [];

  constructor() {
    if (typeof window !== "undefined") {
      (window as any).OpenPlay = {
        registerPlugin: (pluginId: string, factory: (api: any) => void) => {
          this.executePluginFactory(pluginId, factory);
        },
      };
    }
  }

  /**
   * Subscribes a React component (like PluginSlot or GameDetails) to changes in registered actions.
   */
  public subscribeToSlots(callback: () => void): () => void {
    this.slotSubscribers.push(callback);
    return () => {
      this.slotSubscribers = this.slotSubscribers.filter((cb) => cb !== callback);
    };
  }

  private notifySlotSubscribers() {
    this.slotSubscribers.forEach((cb) => {
      try {
        cb();
      } catch (err) {
        console.error("Error notifying slot subscriber:", err);
      }
    });
  }

  /**
   * Dispatches an event to all enabled plugins listening for it.
   */
  public emit(event: string, ...args: any[]) {
    const list = this.eventListeners.get(event);
    if (!list) return;
    list.forEach(({ handler }) => {
      try {
        handler(...args);
      } catch (err) {
        console.error(`Error in plugin event handler for [${event}]:`, err);
      }
    });
  }

  /**
   * Retrieves all actions contributed by currently enabled plugins for a specific UI slot.
   */
  public getActionsForSlot(slot: string): PluginSlotAction[] {
    return this.registeredActions
      .filter((a) => a.slot === slot)
      .map(({ id, label, icon, title, onClick }) => ({
        id,
        label,
        icon,
        title,
        onClick,
      }));
  }

  /**
   * Retrieves all dynamic Play Actions contributed by enabled plugins that apply to `game`.
   */
  public getPlayActionsForGame(game: Game | null | undefined): ResolvedPluginPlayAction[] {
    if (!game) return [];
    const matched: ResolvedPluginPlayAction[] = [];

    for (const action of this.registeredPlayActions) {
      try {
        if (!action.appliesTo(game)) continue;
        const isPrimary =
          typeof action.isPrimary === "function"
            ? Boolean(action.isPrimary(game))
            : Boolean(action.isPrimary);
        matched.push({
          actionId: action.fullActionId,
          pluginId: action.pluginId,
          id: action.id,
          name: action.name,
          description: action.description,
          icon: action.icon,
          isPrimary,
        });
      } catch (err) {
        console.error(
          `Error evaluating plugin play action [${action.pluginId}:${action.id}]:`,
          err
        );
      }
    }

    return matched;
  }

  /**
   * Executes a registered plugin Play Action by its full prefixed ID (`plugin:<pluginId>:<id>`).
   */
  public async executePlayAction(fullActionId: string, game: Game): Promise<string | void> {
    const action = this.registeredPlayActions.find((a) => a.fullActionId === fullActionId);
    if (!action) {
      throw new Error(`Plugin launch action '${fullActionId}' is no longer available.`);
    }
    return await action.onLaunch(game);
  }

  /**
   * Initializes, hot-reloads, and cleans up all plugins returned from the backend.
   */
  public async syncWithBackend(): Promise<void> {
    try {
      const plugins = await invoke<PluginInfo[]>("get_installed_plugins");
      const seenIds = new Set<string>();

      for (const plugin of plugins || []) {
        const pluginId = plugin.manifest.id;
        seenIds.add(pluginId);

        if (plugin.is_enabled) {
          const mergedConfig = buildMergedConfig(plugin);
          const fingerprint = JSON.stringify({
            version: plugin.manifest.version,
            permissions: plugin.manifest.permissions || [],
            config: mergedConfig,
            entry: plugin.entry_content || "",
          });
          const existing = this.activeInstances.get(pluginId);
          if (!existing || existing.fingerprint !== fingerprint) {
            this.loadPlugin(plugin, mergedConfig, fingerprint);
          }
        } else if (this.activeInstances.has(pluginId)) {
          this.unloadPlugin(pluginId);
        }
      }

      // Unload any plugins that were uninstalled since the last sync
      for (const activeId of Array.from(this.activeInstances.keys())) {
        if (!seenIds.has(activeId)) {
          this.unloadPlugin(activeId);
        }
      }
    } catch (err) {
      console.warn("Failed to sync plugins with backend:", err);
    }
  }

  /**
   * Loads and executes a plugin's entry code.
   */
  public loadPlugin(
    plugin: PluginInfo,
    mergedConfig?: Record<string, any>,
    fingerprint?: string
  ) {
    if (!plugin.is_enabled || !plugin.entry_content) return;

    this.unloadPlugin(plugin.manifest.id);

    const config = mergedConfig ?? buildMergedConfig(plugin);
    const permissions = new Set(
      (plugin.manifest.permissions || []).map((p) => p.toLowerCase())
    );
    const fp =
      fingerprint ??
      JSON.stringify({
        version: plugin.manifest.version,
        permissions: plugin.manifest.permissions || [],
        config,
        entry: plugin.entry_content || "",
      });

    const instance: PluginInstance = {
      pluginId: plugin.manifest.id,
      fingerprint: fp,
      config,
      permissions,
      unsubscribers: [],
      intervals: [],
    };
    this.activeInstances.set(plugin.manifest.id, instance);

    try {
      // Evaluate entrypoint script in isolated function context
      const runner = new Function("OpenPlay", plugin.entry_content);
      runner((window as any).OpenPlay);
    } catch (err) {
      console.error(`Failed to execute plugin "${plugin.manifest.name}" (${plugin.manifest.id}):`, err);
    }
  }

  /**
   * Completely unloads a plugin: stops watchers, unregisters UI buttons & play actions, and removes event listeners.
   */
  public unloadPlugin(pluginId: string) {
    const instance = this.activeInstances.get(pluginId);
    if (instance) {
      instance.intervals.forEach((id) => clearInterval(id));
      instance.unsubscribers.forEach((unsub) => unsub());
      this.activeInstances.delete(pluginId);
    }

    // Remove slot actions
    const prevActionCount = this.registeredActions.length;
    this.registeredActions = this.registeredActions.filter((a) => a.pluginId !== pluginId);

    // Remove dynamic play actions
    const prevPlayActionCount = this.registeredPlayActions.length;
    this.registeredPlayActions = this.registeredPlayActions.filter((a) => a.pluginId !== pluginId);

    // Remove event listeners
    this.eventListeners.forEach((list, key) => {
      this.eventListeners.set(
        key,
        list.filter((l) => l.pluginId !== pluginId)
      );
    });

    if (
      this.registeredActions.length !== prevActionCount ||
      this.registeredPlayActions.length !== prevPlayActionCount
    ) {
      this.notifySlotSubscribers();
    }
  }

  private executePluginFactory(pluginId: string, factory: (api: any) => void) {
    const instance = this.activeInstances.get(pluginId);
    if (!instance) return;

    // Create sandbox API for this specific plugin
    const api = {
      pluginId,
      getConfig: () => ({ ...instance.config }),
      hasPermission: (permission: string) => instance.permissions.has(permission.toLowerCase()),
      registerAction: (slot: string, action: PluginSlotAction) => {
        this.registeredActions.push({
          ...action,
          pluginId,
          slot,
        });
        this.notifySlotSubscribers();
      },
      registerPlayAction: (action: PluginPlayAction) => {
        if (!action || !action.id || !action.name || typeof action.appliesTo !== "function" || typeof action.onLaunch !== "function") {
          console.warn(`Plugin [${pluginId}] attempted to register an invalid play action.`);
          return;
        }
        const fullActionId = `plugin:${pluginId}:${action.id}`;
        this.registeredPlayActions = this.registeredPlayActions.filter(
          (existing) => existing.fullActionId !== fullActionId
        );
        this.registeredPlayActions.push({
          ...action,
          pluginId,
          fullActionId,
        });
        this.notifySlotSubscribers();
      },
      getLaunchContext: async (gameId: string): Promise<PluginLaunchContext> => {
        return invoke<PluginLaunchContext>("get_plugin_launch_context", {
          pluginId,
          gameId,
        });
      },
      launchGame: async (gameId: string, command: PluginLaunchCommand): Promise<string> => {
        return invoke<string>("launch_game_via_plugin", {
          pluginId,
          gameId,
          executable: command.executable,
          args: command.args || [],
          workingDir: command.workingDir || null,
          env: command.env || {},
        });
      },
      runCommand: async (request: PluginCommandRequest): Promise<PluginCommandResult> => {
        return invoke<PluginCommandResult>("run_plugin_command", {
          pluginId,
          executable: request.executable,
          args: request.args || [],
          workingDir: request.workingDir || null,
          timeoutMs: request.timeoutMs ?? null,
        });
      },
      on: (event: string, handler: EventHandler) => {
        let list = this.eventListeners.get(event);
        if (!list) {
          list = [];
          this.eventListeners.set(event, list);
        }
        list.push({ pluginId, handler });
        instance.unsubscribers.push(() => {
          const cur = this.eventListeners.get(event);
          if (cur) {
            this.eventListeners.set(
              event,
              cur.filter((item) => item.handler !== handler)
            );
          }
        });
      },
      setInterval: (callback: () => void, ms: number) => {
        const id = setInterval(callback, ms);
        instance.intervals.push(id);
        return id;
      },
      clearInterval: (id: ReturnType<typeof setInterval>) => {
        clearInterval(id);
        instance.intervals = instance.intervals.filter((i) => i !== id);
      },
    };

    try {
      factory(api);
    } catch (err) {
      console.error(`Error in plugin factory [${pluginId}]:`, err);
    }
  }
}

export const pluginRuntime = new PluginRuntimeManager();
