import type { Game } from "./game";

export interface PluginSetting {
  id: string;
  label: string;
  type: "boolean" | "select" | "string" | "number" | "file" | "directory";
  default: any;
  options?: string[];
  placeholder?: string;
  description?: string;
  filter?: string;
}

export interface PluginManifest {
  id: string;
  name: string;
  version: string;
  author: string;
  description: string;
  icon: string; // MANDATORY
  screenshots?: string[];
  entry: string; // MANDATORY e.g. "index.js"
  permissions?: string[];
  settings?: PluginSetting[];
}

export interface PluginInfo {
  manifest: PluginManifest;
  is_enabled: boolean;
  resolved_icon?: string;
  resolved_screenshots?: string[];
  config_values: Record<string, any>;
  entry_content?: string;
}

export interface PluginLaunchContext {
  game_id: string;
  title: string;
  source: string;
  source_id?: string | null;
  executable_path?: string | null;
  install_directory?: string | null;
  launch_arguments?: string | null;
  emulator_id?: string | null;
  emulator_name?: string | null;
  emulator_type?: string | null;
  resolved_emulator_command?: string | null;
  resolved_emulator_exe?: string | null;
  resolved_emulator_args: string[];
  core_name?: string | null;
  is_flatpak: boolean;
  is_installed: boolean;
  cover_image?: string | null;
  background_image?: string | null;
  logo_image?: string | null;
  icon_image?: string | null;
}

export interface PluginCommandRequest {
  executable: string;
  args?: string[];
  workingDir?: string;
  timeoutMs?: number;
}

export interface PluginCommandResult {
  exit_code: number;
  stdout: string;
  stderr: string;
}

export interface PluginLaunchCommand {
  executable: string;
  args?: string[];
  workingDir?: string;
  env?: Record<string, string>;
}

export interface PluginPlayAction {
  id: string;
  name: string;
  description?: string;
  icon?: string;
  isPrimary?: boolean | ((game: Game) => boolean);
  appliesTo: (game: Game) => boolean;
  onLaunch: (game: Game) => Promise<string | void> | string | void;
}

export interface ResolvedPluginPlayAction {
  actionId: string; // "plugin:<pluginId>:<id>"
  pluginId: string;
  id: string;
  name: string;
  description?: string;
  icon?: string;
  isPrimary: boolean;
}
