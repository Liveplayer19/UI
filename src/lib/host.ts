import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

// Everything the UI asks of the desktop shell goes through here.

async function call<T>(channel: string, payload?: unknown): Promise<T> {
  return invoke<T>('orion', { channel, payload });
}

function subscribed<T>(event: string) {
  return (cb: (value: T) => void) => {
    let off: (() => void) | null = null;
    let dead = false;
    listen<T>(event, (e) => cb(e.payload)).then((un) => (dead ? un() : void (off = un)));
    return () => {
      dead = true;
      off?.();
    };
  };
}

export interface Game {
  universeId: number;
  placeId: number;
  name: string;
  creator: string;
  playing: number;
  cover: string;
}
export interface RobloxUser {
  id: number;
  name: string;
  displayName: string;
  avatar: string;
}

export interface InstallFile { name: string; size: number; sha256: string; url: string }
export type ExploitMethod = 'emulator' | 'injection';
/** A Roblox build found on this PC, from Roblox itself or a launcher. */
export interface RobloxInstall { name: string; launcher: string; path: string; version: string; manual: boolean }
/** `client` is the folder name of the Roblox copy, empty while there is none. */
export interface Installed { module: string; emulator: string; injector: string; client: string; files: Record<string, string> }
export interface Versions {
  /** The live Windows client, from WEAO. */
  roblox: { version: string; hash: string; at: number } | null;
  modules: { version: string; at: number; url: string; changes: string[] }[];
  module: string | null;
  emulator: { tag: string; roblox: string; url: string } | null;
  injector: { tag: string; url: string } | null;
  /** The Roblox build the emulator is made for. */
  client: { hash: string; version: string } | null;
  /** Everything the installer fetches, Roblox first. */
  files: InstallFile[];
  installed: Installed | null;
  /** Roblox builds already on this PC, automatic and manual. */
  installations: RobloxInstall[];
  /** The local install matching the build Orion needs, when there is one. */
  source: RobloxInstall | null;
}

/** `placeId` is 0 while Roblox shows its own home screen. */
export interface ClientState { pid: number; placeId: number; jobId: string }
/** Another Roblox that has to close before a new one can connect. */
export interface Blocker { pid: number; inGame: boolean }
export interface ConsoleEntry { type: string; text: string }

export type Gate = 'oth' | 'raknet' | 'net' | 'autoexec' | 'internal-ui' | 'fps-overlay' | 'mcp' | 'logs' | 'auto-update';
export type Gates = Record<Gate, boolean>;

export interface ModuleSettings {
  antiAfk: boolean;
  autoExec: boolean;
  internalUI: boolean;
  fpsOverlay: boolean;
  mcp: boolean;
  logs: boolean;
  oth: boolean;
  raknet: boolean;
  net: boolean;
  autoUpdate: boolean;
  toggleKey: string;
  toggleKeyVk: number;
}
export interface ModuleSelf { id: number; ordinal: number; username: string; placeId: number; jobId: string; pid: number; port: number }
export interface ModuleUpdate { message: string; available: boolean; updating: boolean; availableVersion: string }
export interface ModuleState {
  version: string;
  brand: string;
  pid: number;
  self: ModuleSelf;
  settings: ModuleSettings;
  update: ModuleUpdate;
  emulatorAttached: boolean;
}
export interface McpInfo { running: boolean; port: number; url: string; command: string }
/** Mirrors the module bridge `state` response; the module may be absent. */
export interface ModuleSnapshot {
  attached: boolean;
  state: ModuleState | null;
  mcp: McpInfo | null;
  settings: ModuleSettings;
}
export interface ModuleTheme { theme: number; blur: number; alpha: number }

export interface SaveInstanceConfig {
  useGameName: boolean;
  addTimestamp: boolean;
  uniqueFileNames: boolean;
  copyToClipboard: boolean;
  openFolderAfterSave: boolean;
  customFileName: string;
  outputSubfolder: string;
  outputFormat: string;
  resume: boolean;
  skipSaveInstance: boolean;
  decompileScripts: boolean;
  decompileLimit: number;
  decompilerFlags: string;
  savePlayers: boolean;
  savePlayerCharacters: boolean;
  saveNilInstances: boolean;
  ignoreArchivable: boolean;
  noscripts: boolean;
  skipDerivedProps: boolean;
  skipPartNoise: boolean;
  skipLegacyNoise: boolean;
  skipUiNoise: boolean;
  skipVisualExtras: boolean;
  ignoreNames: string;
  ignoreClasses: string;
  skipProperties: string;
  chunkStartMs: number;
  chunkStepMs: number;
  chunkMaxMs: number;
  instanceTimeoutMs: number;
  showProgressWindow: boolean;
}
export const SAVEINSTANCE_DEFAULTS: SaveInstanceConfig = {
  useGameName: true,
  addTimestamp: true,
  uniqueFileNames: false,
  copyToClipboard: false,
  openFolderAfterSave: false,
  customFileName: '',
  outputSubfolder: '',
  outputFormat: 'rbxl',
  resume: true,
  skipSaveInstance: false,
  decompileScripts: true,
  decompileLimit: 1000,
  decompilerFlags: '',
  savePlayers: false,
  savePlayerCharacters: false,
  saveNilInstances: false,
  ignoreArchivable: false,
  noscripts: false,
  skipDerivedProps: true,
  skipPartNoise: true,
  skipLegacyNoise: true,
  skipUiNoise: true,
  skipVisualExtras: false,
  ignoreNames: '',
  ignoreClasses: '',
  skipProperties: '',
  chunkStartMs: 10,
  chunkStepMs: 2,
  chunkMaxMs: 56,
  instanceTimeoutMs: 1000,
  showProgressWindow: true,
};

export interface AutoExecScript { name: string; fullPath: string; placeId: number; enabled: boolean }
export interface AutoExecList { placeId: number; scripts: AutoExecScript[] }

export interface BlocklistEntry { name: string; blocked: boolean }
export interface BlocklistState {
  schema: number;
  migrated: boolean;
  hadInvalid?: boolean;
  incompatible?: boolean;
  notice?: boolean;
  note: string;
  unknownFunctions?: string[];
  unknownServices?: string[];
  services: BlocklistEntry[];
  functions: BlocklistEntry[];
}

export interface EmulatorFlag { name: string; mask: number; effect: string; note: string; value: number }
export interface EmulatorState {
  attached: boolean;
  build?: string;
  flags?: EmulatorFlag[];
  seed?: number;
  moduleStatus?: string;
  status?: string;
  console?: number;
}
export type UpdateInfo = Partial<ModuleUpdate> & Pick<ModuleUpdate, 'message' | 'available' | 'updating'>;

/** Swaps the window between the setup flow and the app; the shell persists state. */
function showWindow(kind: 'setup' | 'app') {
  location.hash = `#${kind}`;
  location.reload();
}

export const host = {
  minimize: () => call<void>('window:minimize'),
  maximize: () => call<void>('window:maximize'),
  close: () => call<void>('window:close'),
  showWindow,
  /** Which window the shell would open right now. */
  windowKind: () => call<'app' | 'setup'>('window:kind'),
  versions: () => call<Versions>('versions'),
  /** Choose a Roblox folder yourself; null when the dialog is closed. */
  pickRobloxFolder: () => call<string | null>('roblox:pick'),
  /** Go back to auto-detecting Roblox installations. */
  clearRobloxFolder: () => call<void>('roblox:source-clear'),
  /** Puts the original Roblox DLL back from .bak and removes Orion files from the selected folder. */
  restoreRoblox: () => call<number>('roblox:restore'),
  install: () => call<void>('install:start'),
  /** Downloads every Orion file again and rebuilds Orion's client copies. */
  reinstall: (method?: ExploitMethod) => call<void>('install:reinstall', { method }),
  /** Removes downloaded Orion files and Orion's client copies. */
  deleteFiles: () => call<void>('install:delete'),
  /** Swaps the emulator and stock DLLs in the installed Roblox folder. */
  setMethod: (method: ExploitMethod) => call<void>('install:method', { method }),
  cancelInstall: () => call<void>('install:cancel'),
  /** Bytes received per file, in the order of Versions.files. */
  onInstallProgress: subscribed<number[]>('install-progress'),
  /** The module's own switches, stored as marker files it reads. */
  gates: () => call<Gates>('gates:get'),
  setGate: (gate: Gate, on: boolean) => call<void>('gates:set', { gate, on }),
  /** Starts Orion's Roblox copy. `replace` is closed first if it is Orion's, `close` in any case. */
  launchClient: (p: { placeId?: number; jobId?: string; replace?: number; close?: number[]; method: ExploitMethod }) =>
    call<{ pid: number; at: number; blocked?: undefined } | { blocked: Blocker }>('client:launch', p),
  /** Injects Module.dll into the stock client Orion just started. */
  injectClient: (pid: number) => call<{ pid: number }>('client:inject', { pid }),
  cancelInject: (pid: number) => call<void>('client:inject-cancel', pid),
  /** The newest client with a working module. */
  findClient: (p: { after?: number; skip?: number[] }) => call<ClientState | null>('client:find', p),
  clientRunning: (pid: number) => call<boolean>('client:running', pid),
  /** Only closes a client Orion started. */
  closeClient: (pid: number) => call<void>('client:close', pid),
  /** null once the client is gone. `ready` means scripts can run. */
  pollClient: (pid: number, since: number) =>
    call<{ state: ClientState; ready: boolean; entries: ConsoleEntry[]; latest: number } | null>('client:poll', { pid, since }),
  execute: (pid: number, source: string) => call<void>('client:execute', { pid, source }),
  /** Resolves to false when the dialog was closed. */
  pickWallpaper: () => call<boolean>('wallpaper:pick'),
  /** The wallpaper as a data URL, or null while none is picked. */
  wallpaperData: () => call<string | null>('wallpaper:data'),
  onWindowState: subscribed<boolean>('window-state'),
  openUrl: (url: string) => call<void>('browser:open', url),
  /** What Discord shows on the profile. null clears it. */
  setPresence: (p: { details: string; state?: string; since: number } | null) => call<void>('discord:presence', p),
  openFile: () => call<{ name: string; content: string } | null>('file:open'),
  saveFile: (name: string, content: string) => call<string | null>('file:save', { name, content }),
  fetchScripts: (query: string, params: Record<string, string>) =>
    call<{ totalPages: number; scripts: any[] }>('scripts:fetch', { query, params }),
  games: (universeIds: number[]) => call<Game[]>('roblox:games', universeIds),
  universeOf: (placeId: number) => call<number | null>('roblox:universe', placeId),
  user: (name: string) => call<RobloxUser | null>('roblox:user', name),

  moduleState: (pid?: number) => call<ModuleSnapshot>('module:state', { pid }),
  setModuleSetting: (key: keyof ModuleSettings, value: boolean | number, pid?: number) =>
    call<ModuleSettings>('module:settings-set', { pid, key, value }),
  moduleDispatch: (pid: number, code: string, mode = 'current') => call<unknown>('module:dispatch', { pid, code, mode }),
  moduleUnload: (pid: number) => call<{ ok: boolean }>('module:unload', { pid }),
  themeGet: () => call<ModuleTheme>('theme:get'),
  themeSet: (patch: Partial<ModuleTheme>) => call<ModuleTheme>('theme:set', patch),
  saveInstanceGet: (pid?: number) => call<SaveInstanceConfig>('saveinstance:get', { pid }),
  saveInstanceSet: (config: Partial<SaveInstanceConfig>, pid?: number) =>
    call<SaveInstanceConfig>('saveinstance:set', { pid, config }),
  saveInstanceRun: (pid: number) => call<{ batchId: number }>('saveinstance:run', { pid }),
  autoExecList: (pid?: number) => call<AutoExecList>('autoexec:list', { pid }),
  autoExecToggle: (pid: number | undefined, fullPath: string, enabled: boolean) =>
    call<{ ok: boolean }>('autoexec:toggle', { pid, fullPath, enabled }),
  autoExecSave: (pid: number | undefined, name: string, content: string, placeId: number) =>
    call<{ ok: boolean; name: string; placeId: number }>('autoexec:save', { pid, name, content, placeId }),
  autoExecRead: (pid: number | undefined, fullPath: string) => call<{ content: string }>('autoexec:read', { pid, fullPath }),
  blocklistGet: (pid?: number) => call<BlocklistState>('blocklist:get', { pid }),
  blocklistSet: (pid: number | undefined, kind: 'function' | 'service', name: string, blocked: boolean) =>
    call<BlocklistState>('blocklist:set', { pid, kind, name, blocked }),
  emulatorState: (pid?: number) => call<EmulatorState>('emulator:state', { pid }),
  emulatorSetFlag: (pid: number, name: string, value: number) =>
    call<{ result: unknown }>('emulator:setflag', { pid, name, value }),
  emulatorConsole: (pid: number, open: 0 | 1) => call<{ result: number; pending?: boolean }>('emulator:console', { pid, open }),
  emulatorSeed: (pid: number, profile: string) => call<{ result: unknown }>('emulator:seed', { pid, profile }),
  updaterCheck: (pid?: number) => call<UpdateInfo>('updater:check', { pid }),
  updaterTrigger: (pid: number, apply: boolean) => call<UpdateInfo>('updater:trigger', { pid, apply }),
};
