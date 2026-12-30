'use client';

import { useEffect, useMemo, useState, type CSSProperties, type ReactNode } from 'react';
import { Button, Search, Toggle } from '../components/ui';
import { SAVEINSTANCE_DEFAULTS, type BlocklistEntry, type SaveInstanceConfig } from '../lib/host';
import {
  addFile, changeSaveInstance, copy, dispatchModule, emulatorConsole, emulatorSeed, fail, flushDraft,
  flushSaveInstance, loadAutoExec, loadBlocklist, loadEmulator, loadModuleState, loadSaveInstance, openFile, openTab,
  openUrl, readAutoExec, saveAutoExec, setEmulatorFlag, setModuleSetting, toast, toggleAutoExec, toggleBlock,
  unloadModule, updaterTrigger, useStore,
} from '../lib/store';

const TABS = [
  { id: 'interface', name: 'Interface', note: 'Overlay, keybind and diagnostic options' },
  { id: 'performance', name: 'Performance', note: 'FPS cap, AFK rendering and server tools' },
  { id: 'saveinstance', name: 'SaveInstance', note: 'Save place defaults, filters and performance' },
  { id: 'autoexec', name: 'Auto-Exec', note: 'Global and per-place auto-exec scripts' },
  { id: 'libraries', name: 'Libraries', note: 'Runtime library toggles' },
  { id: 'emulator', name: 'Emulator', note: 'Emulator flags, console and HWID profile' },
  { id: 'updates', name: 'Updates', note: 'Module updates and unloading' },
  { id: 'blocklist', name: 'Blocklist', note: 'Choose which APIs and services are blocked for scripts' },
] as const;
type TabId = (typeof TABS)[number]['id'];

function Row({ title, desc, children, className = '' }: { title: string; desc?: string; children: ReactNode; className?: string }) {
  return (
    <div className={`row mod-row ${className}`}>
      <div><strong>{title}</strong>{desc && <small>{desc}</small>}</div>
      {children}
    </div>
  );
}

function Range({ label, value, min, max, unit, onChange, onCommit }: {
  label: string; value: number; min: number; max: number; unit: string; onChange: (n: number) => void; onCommit?: () => void;
}) {
  const pct = ((value - min) / (max - min)) * 100;
  return (
    <div className="slider mod-range">
      <input
        type="range" aria-label={label} min={min} max={max} value={value}
        style={{ '--at': `${pct}%` } as CSSProperties}
        onChange={(e) => onChange(Number(e.target.value))}
        onPointerUp={onCommit}
        onKeyUp={onCommit}
      />
      <output>{value}{unit}</output>
    </div>
  );
}

function InfoCard({ title, desc, warn }: { title: string; desc: string; warn?: boolean }) {
  return (
    <div className="card mod-info">
      <strong>{title}</strong>
      <small className={warn ? 'mod-warn' : ''}>{desc}</small>
    </div>
  );
}

let perfDisable3d = false;
let perfFpsCap = 0;
let perfCustomFps = '';
let hwidProfile = '';

export function ModuleSettings() {
  const [tab, setTab] = useState<TabId>('interface');
  const active = useMemo(() => TABS.find((t) => t.id === tab)!, [tab]);
  const placeId = useStore((s) => s.client?.placeId ?? 0);
  const ready = useStore((s) => s.client?.ready ?? false);

  // Reload tab data when it opens or when the attached client changes place or readiness.
  useEffect(() => {
    if (tab === 'saveinstance') void loadSaveInstance();
    else if (tab === 'autoexec') { void loadAutoExec(); void loadModuleState(); }
    else if (tab === 'blocklist') void loadBlocklist();
    else if (tab === 'emulator') void loadEmulator();
    else void loadModuleState();
  }, [tab, placeId, ready]);

  // Refresh live emulator/update state while those tabs are open.
  useEffect(() => {
    if (tab !== 'updates' && tab !== 'emulator') return;
    const t = setInterval(() => {
      if (tab === 'updates') void loadModuleState();
      else void loadEmulator();
    }, 1800);
    return () => clearInterval(t);
  }, [tab]);

  return (
    <div className="module-settings">
      <div className="page-head mod-head">
        <div>
          <h1>{active.name}</h1>
          <p>{active.note}</p>
        </div>
      </div>
      <div className="mod-tabs" role="tablist" aria-label="Module settings">
        {TABS.map((t) => (
          <button type="button" key={t.id} role="tab" aria-selected={tab === t.id} onClick={() => setTab(t.id)}>
            {t.name}
          </button>
        ))}
      </div>
      <div className="mod-body" key={tab}>
        {tab === 'interface' && <InterfaceTab />}
        {tab === 'performance' && <PerformanceTab />}
        {tab === 'saveinstance' && <SaveInstanceTab />}
        {tab === 'autoexec' && <AutoExecTab />}
        {tab === 'libraries' && <LibrariesTab />}
        {tab === 'emulator' && <EmulatorTab />}
        {tab === 'updates' && <UpdatesTab />}
        {tab === 'blocklist' && <BlocklistTab />}
      </div>
    </div>
  );
}

// ---- Interface -------------------------------------------------------------

function InterfaceTab() {
  const settings = useStore((s) => s.module?.settings);
  const mcp = useStore((s) => s.module?.mcp);
  const [listening, setListening] = useState(false);
  const mcpUp = !!mcp?.running;

  useEffect(() => {
    if (!listening) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat) return;
      const vk = e.keyCode;
      if (vk === 27) {
        setListening(false);
        return;
      }
      if (vk >= 0x08 && vk <= 0xfe) {
        setListening(false);
        setModuleSetting('toggleKeyVk', vk);
      }
    };
    addEventListener('keydown', onKey, true);
    return () => removeEventListener('keydown', onKey, true);
  }, [listening]);

  const flag = (key: 'antiAfk' | 'autoExec' | 'fpsOverlay' | 'mcp' | 'logs', label: string, note: string) => (
    <Row title={label} desc={note}>
      <Toggle label={label} on={!!settings?.[key]} onChange={(on) => setModuleSetting(key, on)} />
    </Row>
  );

  const copyMcp = () => {
    if (!mcp?.command) return;
    navigator.clipboard.writeText(mcp.command)
      .then(() => toast('Copied the MCP setup command to the clipboard'))
      .catch(fail);
  };

  return (
    <>
      <h3 className="mod-label">INTERFACE</h3>
      <div className="card rows">
        {flag('antiAfk', 'Anti-AFK', 'Prevent idle disconnect while in game')}
        {flag('autoExec', 'Auto-exec scripts', 'Run global & per-game autoexec scripts when joining')}
        {flag('fpsOverlay', 'FPS counter', 'Show a small FPS readout in the top-right corner')}
        <Row
          title="Toggle keybind"
          desc={listening ? 'Press any key to bind (Esc to cancel)' : 'Primary key to show/hide Orion overlay'}
        >
          <Button className={`mod-keybtn ${listening ? 'on' : ''}`} onClick={() => setListening(!listening)}>
            {listening ? 'Press key...' : settings?.toggleKey ?? 'Insert'}
          </Button>
        </Row>
        {flag('mcp', 'MCP server', mcpUp ? `Listening on ${mcp?.url ?? ''}` : 'Local MCP endpoint so AI tools can use this client')}
        <Row
          title="MCP connection"
          desc={mcpUp ? "Copy the 'claude mcp add' command (contains your access token)" : 'Turn on the MCP server first'}
        >
          <Button className="mod-mcp" disabled={!mcpUp} onClick={copyMcp}>Copy command</Button>
        </Row>
        {flag('logs', 'Diagnostic logs', 'Write diagnostic logs to disk')}
      </div>
    </>
  );
}

// ---- Performance -----------------------------------------------------------

const SERVER_HOP_LUA =
  "task.spawn(function() local HS=game:GetService('HttpService') local TS=game:GetService('TeleportService') " +
  "local ok,body=pcall(function() return game:HttpGet('https://games.roblox.com/v1/games/'..game.PlaceId..'/servers/" +
  "Public?sortOrder=Asc&limit=100') end) if not ok or not body then return end local data=HS:JSONDecode(body) " +
  "if data and data.data then for _,s in ipairs(data.data) do if s.id~=game.JobId and s.playing<s.maxPlayers then " +
  "TS:TeleportToPlaceInstance(game.PlaceId,s.id) return end end end end)";
const REJOIN_LUA = "game:GetService('TeleportService'):TeleportToPlaceInstance(game.PlaceId, game.JobId)";

function PerformanceTab() {
  const self = useStore((s) => s.module?.state?.self);
  const [disable3d, setDisable3dState] = useState(perfDisable3d);
  const [fpsCap, setFpsCapState] = useState(perfFpsCap);
  const [custom, setCustomState] = useState(perfCustomFps);
  const presets = [0, 30, 60, 120, 240];

  const setDisable3d = (on: boolean) => { perfDisable3d = on; setDisable3dState(on); };
  const setFpsCap = (n: number) => { perfFpsCap = n; setFpsCapState(n); };
  const setCustom = (v: string) => { perfCustomFps = v; setCustomState(v); };
  const run = (lua: string) => dispatchModule(lua).catch(fail);
  const setCap = (n: number) => {
    setFpsCap(n);
    void run(`if setfpscap then setfpscap(${n}) end`);
  };
  const placeId = self?.placeId ?? 0;
  const jobId = self?.jobId ?? '';
  const hasServer = placeId !== 0 && jobId !== '';

  return (
    <>
      <h3 className="mod-label">PERFORMANCE &amp; SERVER TOOLS</h3>
      <div className="card rows">
        <Row title="Disable 3D rendering (AFK mode)" desc="Drops GPU/CPU usage when farming or running multi-instance">
          <Toggle
            label="Disable 3D rendering (AFK mode)" on={disable3d}
            onChange={(on) => {
              setDisable3d(on);
              void run(
                on
                  ? "pcall(function() game:GetService('RunService'):Set3dRenderingEnabled(false) end)"
                  : "pcall(function() game:GetService('RunService'):Set3dRenderingEnabled(true) end)",
              );
            }}
          />
        </Row>
        <Row title="FPS cap" desc={fpsCap === 0 ? 'Current target: Uncapped' : `Current target: ${fpsCap} FPS`}>
          <div className="mod-fps-presets">
            {presets.map((n) => (
              <Button
                key={n} className={`mod-chip ${fpsCap === n ? 'active' : ''}`}
                onClick={() => setCap(n)}
              >{n === 0 ? 'Max' : String(n)}</Button>
            ))}
          </div>
        </Row>
        <Row title="Custom FPS cap" desc="Enter a target from 0 to 9999 FPS">
          <div className="mod-fps-custom">
            <div className="input mod-input-sm">
              <input
                value={custom} placeholder="Custom" aria-label="Custom FPS cap" inputMode="numeric" maxLength={15}
                onChange={(e) => setCustom(e.target.value.replace(/[^\d]/g, ''))}
                onKeyDown={(e) => { if (e.key === 'Enter') applyCustom(); }}
              />
            </div>
            <Button look="primary" disabled={!custom} onClick={applyCustom}>Apply</Button>
          </div>
        </Row>
        <Row
          title="Server tools"
          desc={hasServer ? `Place ${placeId}  ·  Job ${jobId.slice(0, 12)}...` : 'Rejoin, hop to another server, or copy JobId'}
        >
          <div className="mod-server-tools">
            <Button
              look="primary"
              onClick={() => {
                dispatchModule(REJOIN_LUA).then(() => toast('Rejoining current server...'), fail);
              }}
            >Rejoin</Button>
            <Button
              onClick={() => {
                dispatchModule(SERVER_HOP_LUA).then(() => toast('Searching for another server...'), fail);
              }}
            >Server Hop</Button>
            <Button
              disabled={!jobId}
              onClick={() => {
                if (!jobId) return;
                navigator.clipboard.writeText(jobId).then(() => toast('Copied JobId to clipboard'), fail);
              }}
            >Copy JobId</Button>
          </div>
        </Row>
      </div>
    </>
  );

  function applyCustom() {
    if (!custom) return;
    const value = Math.min(9999, Math.max(0, parseInt(custom, 10)));
    if (Number.isNaN(value)) return;
    setCustom(String(value));
    setCap(value);
  }
}

// ---- SaveInstance ----------------------------------------------------------

type SiBoolKey = {
  [K in keyof SaveInstanceConfig]: SaveInstanceConfig[K] extends boolean ? K : never
}[keyof SaveInstanceConfig];
type SiNumKey = {
  [K in keyof SaveInstanceConfig]: SaveInstanceConfig[K] extends number ? K : never
}[keyof SaveInstanceConfig];
type SiStrKey = {
  [K in keyof SaveInstanceConfig]: SaveInstanceConfig[K] extends string ? K : never
}[keyof SaveInstanceConfig];

const SI_PRESETS = [
  { label: 'Balanced', start: 5, step: 1, max: 22 },
  { label: 'Fast', start: 10, step: 2, max: 56 },
  { label: 'Turbo', start: 16, step: 4, max: 96 },
  { label: 'Max', start: 24, step: 6, max: 160 },
];

function SaveInstanceTab() {
  const cfg = useStore((s) => s.saveInstance);

  const toggle = (key: SiBoolKey, title: string, desc: string) => (
    <Row title={title} desc={desc}>
      <Toggle label={title} on={cfg[key]} onChange={(v) => changeSaveInstance({ [key]: v }, true)} />
    </Row>
  );
  const input = (key: SiStrKey, title: string, desc: string, placeholder: string) => (
    <Row title={title} desc={desc}>
      <div className="input mod-si-input">
        <input
          value={cfg[key]} placeholder={placeholder} aria-label={title} spellCheck={false}
          onChange={(e) => changeSaveInstance({ [key]: e.target.value }, false)}
          onBlur={() => void flushSaveInstance()}
        />
      </div>
    </Row>
  );
  const multiline = (key: SiStrKey, title: string, desc: string) => (
    <div className="row block mod-ml-row">
      <div><strong>{title}</strong><small>{desc}</small></div>
      <textarea
        className="mod-textarea" rows={2} value={cfg[key]} aria-label={title} spellCheck={false}
        onChange={(e) => changeSaveInstance({ [key]: e.target.value }, false)}
        onBlur={() => void flushSaveInstance()}
      />
    </div>
  );
  const slider = (key: SiNumKey, title: string, desc: string, min: number, max: number, unit: string) => (
    <Row title={title} desc={desc}>
      <Range label={title} min={min} max={max} unit={unit} value={cfg[key]}
        onChange={(n) => changeSaveInstance({ [key]: n }, false)}
        onCommit={() => void flushSaveInstance()}
      />
    </Row>
  );

  return (
    <>
      <h3 className="mod-label">SAVEINSTANCE</h3>
      <div className="card mod-si-profile">
        <div>
          <strong>Quick profiles</strong>
          <small>Frame-budget presets; changes apply on the next saveinstance() call.</small>
        </div>
        <div className="mod-si-profile-actions">
          <div className="mod-preset-row">
            {SI_PRESETS.map((p) => {
              const active = cfg.chunkStartMs === p.start && cfg.chunkStepMs === p.step && cfg.chunkMaxMs === p.max;
              return (
                <Button
                  key={p.label} look={active ? 'primary' : 'soft'} className="mod-chip"
                  onClick={() => changeSaveInstance({ chunkStartMs: p.start, chunkStepMs: p.step, chunkMaxMs: p.max }, true)}
                >{p.label}</Button>
              );
            })}
          </div>
          <Button
            onClick={() => {
              changeSaveInstance(SAVEINSTANCE_DEFAULTS, true);
              toast('Settings reset to defaults');
            }}
          >Reset defaults</Button>
        </div>
      </div>

      <div className="card rows">
        {toggle('useGameName', 'Use game name', 'Resolve experience name from Roblox APIs for default file names')}
        {toggle('addTimestamp', 'Add timestamp', 'Append _YYYY-MM-DD_HH-MM-SS to generated file names')}
        {toggle('uniqueFileNames', 'Unique file names', 'Append _2, _3 instead of overwriting existing saves')}
        {toggle('copyToClipboard', 'Copy to clipboard', 'Copy serialized place XML to clipboard instead of writing a file')}
        {toggle('openFolderAfterSave', 'Open folder after save', 'Open the output folder in Explorer when saving finishes')}
        <Row title="Model format (.rbxmx)" desc="Off: place (.rbxl). On: model (.rbxmx). Output extension follows this.">
          <Toggle
            label="Model format (.rbxmx)" on={cfg.outputFormat === 'rbxmx'}
            onChange={(v) => changeSaveInstance({ outputFormat: v ? 'rbxmx' : 'rbxl' }, true)}
          />
        </Row>
        {toggle('resume', 'Resume checkpoint', 'Persist progress next to the target and resume after cancel or crash')}
        {input('customFileName', 'Custom file name', 'Optional name override (without .rbxl/.rbxmx)', 'game name')}
        {input('outputSubfolder', 'Output subfolder', 'Relative folder inside workspace (empty = workspace root)', 'workspace root')}
      </div>

      <div className="card rows mod-card-gap">
        {toggle('skipSaveInstance', 'Skip save (fake file)', "Don't serialize the game; only write a tiny placeholder file (for tests)")}
        {toggle('decompileScripts', 'Decompile scripts', 'Decompile script bytecode during save (slower)')}
        {slider('decompileLimit', 'Decompile limit', 'Maximum scripts decompiled per save', 0, 256, ' scripts')}
        {input('decompilerFlags', 'Decompiler flags', 'Optional Tovek flag list used when decompiling', 'optional flags')}
        {toggle('savePlayers', 'Save Players service', 'Include the Players service and its children')}
        {toggle('savePlayerCharacters', 'Save player characters', 'Include character models currently parented to Workspace')}
        {toggle('saveNilInstances', 'Save nil instances', 'Include instances from getnilinstances()')}
        {toggle('ignoreArchivable', 'Skip non-Archivable', 'Omit instances with Archivable = false')}
        {toggle('noscripts', 'Omit scripts', 'Skip all script instances entirely')}
      </div>

      <div className="card rows mod-card-gap">
        {toggle('skipDerivedProps', 'Skip derived & internal', 'Absolute*, __* and _xml* computed property descriptors')}
        {toggle('skipPartNoise', 'Skip part noise', 'Mass/inertia, friction, surface inputs and duplicate BasePart fields')}
        {toggle('skipLegacyNoise', 'Skip legacy surface & joint', 'Legacy surfaces, joints, collision-group and old flags')}
        {toggle('skipUiNoise', 'Skip UI state noise', 'Derived layout/text state Studio recomputes')}
        {toggle('skipVisualExtras', 'Skip cosmetic extras', 'Transparency, ZIndex, LayoutOrder, border size and similar')}
        {multiline('ignoreNames', 'Ignore instance names', 'Exact instance.Name matches, comma or newline separated')}
        {multiline('ignoreClasses', 'Ignore classes', 'Exact ClassName matches (whole subtrees skipped)')}
        {multiline('skipProperties', 'Extra skipped properties', 'Exact property names to omit, comma or newline separated')}
      </div>

      <div className="card rows mod-card-gap">
        {slider('chunkMaxMs', 'Frame budget max', 'Maximum Lua time per frame while saving (ms)', 8, 200, ' ms')}
        {slider('chunkStepMs', 'Budget ramp', 'Milliseconds added each chunk until the cap', 0, 20, ' ms')}
        {slider('chunkStartMs', 'Initial budget', 'First chunk time budget (ms)', 4, 80, ' ms')}
        {slider('instanceTimeoutMs', 'Slow-instance timeout', 'Skip an instance taking longer than this (ms)', 100, 10000, ' ms')}
        {toggle('showProgressWindow', 'Progress window', 'Show the floating ORION SAVE INSTANCE window with cancel button')}
      </div>

      <p className="mod-footer-note">
        Settings persist in saveinstance.json next to tabs.json and apply to the next save.
      </p>
    </>
  );
}

// ---- Auto-Exec -------------------------------------------------------------

function AutoExecTab() {
  const list = useStore((s) => s.autoExec);
  const placeId = useStore((s) => s.module?.state?.self?.placeId ?? 0);
  const activeTab = useStore((s) => s.activeTab);
  const files = useStore((s) => s.files);
  const activeFile = files.find((f) => f.id === activeTab);
  const scripts = list?.scripts ?? [];

  const save = (game: boolean) => {
    const file = openFile();
    if (!file) return;
    void saveAutoExec(file.name, file.content, game ? placeId : 0);
  };

  const open = (fullPath: string, name: string) => {
    readAutoExec(fullPath).then((content) => {
      flushDraft();
      const file = addFile(name, content, 'workspace');
      openTab(file.id);
    }).catch(fail);
  };

  return (
    <>
      <h3 className="mod-label">AUTO-EXEC MANAGER</h3>
      <div className="card mod-ae">
        <div className="mod-ae-head">
          <span>Global &amp; per-PlaceId scripts</span>
          <div className="mod-ae-save">
            <Button look="primary" className="mod-ae-global" disabled={!activeFile} onClick={() => save(false)}>
              + Save (Global)
            </Button>
            <Button disabled={!activeFile || placeId === 0} onClick={() => save(true)}>
              + Save (This Game)
            </Button>
          </div>
        </div>
        {scripts.length === 0 ? (
          <div className="mod-ae-empty">No scripts in autoexec folder yet.</div>
        ) : (
          scripts.map((sc, i) => (
            <div className="mod-ae-row" key={`${sc.fullPath}-${i}`}>
              <span className={`mod-tag ${sc.placeId === 0 ? 'global' : 'place'}`}>
                {sc.placeId === 0 ? 'GLOBAL' : String(sc.placeId)}
              </span>
              <span className={`mod-ae-name ${sc.enabled ? '' : 'off'}`}>{sc.name}</span>
              <div className="mod-ae-actions">
                <Button className="mod-ae-open" onClick={() => open(sc.fullPath, sc.name)}>Open</Button>
                <Button
                  className={`mod-ae-toggle ${sc.enabled ? 'on' : ''}`}
                  onClick={() => toggleAutoExec(sc)}
                >{sc.enabled ? 'Enabled' : 'Off'}</Button>
              </div>
            </div>
          ))
        )}
      </div>
    </>
  );
}

// ---- Libraries -------------------------------------------------------------

function LibrariesTab() {
  const settings = useStore((s) => s.module?.settings);
  const row = (key: 'oth' | 'raknet' | 'net', title: string, desc: string) => (
    <Row title={title} desc={desc}>
      <Toggle label={title} on={!!settings?.[key]} onChange={(on) => setModuleSetting(key, on)} />
    </Row>
  );
  return (
    <>
      <h3 className="mod-label">LIBRARIES</h3>
      <div className="card rows">
        {row('oth', 'OTH library', 'Applies next inject / teleport; hookfunction stays enabled')}
        {row('raknet', 'RakNet library', 'Applies next inject / teleport; packet hooks stay off when disabled')}
        {row('net', 'Net library', 'Volt-style packet API; applies next inject / teleport; off by default')}
      </div>
    </>
  );
}

// ---- Emulator --------------------------------------------------------------

function EmulatorTab() {
  const emulator = useStore((s) => s.emulator);
  const [profile, setProfileState] = useState(hwidProfile);
  const setProfile = (value: string) => { hwidProfile = value; setProfileState(value); };

  if (!emulator?.attached) {
    return (
      <>
        <h3 className="mod-label">EMULATOR</h3>
        <div className="card mod-emu-off">
          <strong>Emulator</strong>
          <small>Emulator not attached</small>
        </div>
      </>
    );
  }

  return (
    <>
      <h3 className="mod-label">EMULATOR</h3>
      <div className="card mod-emu">
        <div className="mod-emu-head">
          <div>
            <strong>Emulator</strong>
            <small>{emulator.build || 'attached'}</small>
          </div>
          <span className="mod-attached"><i />Attached</span>
        </div>
        {(emulator.flags ?? []).map((f) => (
          <div className="mod-emu-flag" key={f.name} title={f.note || undefined}>
            <span>
              {f.name}
              {f.effect === 'next launch' && <em>next launch</em>}
            </span>
            <Toggle label={f.name} on={f.value > 0} onChange={(on) => setEmulatorFlag(f, on)} />
          </div>
        ))}
        <div className="mod-emu-control">
          <span>Console</span>
          <div className="mod-emu-buttons">
            <Button onClick={() => emulatorConsole(1)}>Open console</Button>
            <Button onClick={() => emulatorConsole(0)}>Close console</Button>
          </div>
        </div>
        <div className="mod-emu-control mod-emu-hwid">
          <div className="input mod-hwid-input">
            <input
              value={profile} placeholder="HWID profile" aria-label="HWID profile" spellCheck={false}
              onChange={(e) => setProfile(e.target.value)}
              onKeyDown={(e) => { if (e.key === 'Enter' && profile) emulatorSeed(profile); }}
            />
          </div>
          <Button look="primary" disabled={!profile} onClick={() => emulatorSeed(profile)}>Apply</Button>
        </div>
        {!!emulator.status && <div className="mod-emu-status">{emulator.status}</div>}
      </div>
    </>
  );
}

// ---- Updates ---------------------------------------------------------------

function UpdatesTab() {
  const settings = useStore((s) => s.module?.settings);
  const info = useStore((s) => s.updateInfo);
  const upToDate = !info?.message;
  const updating = !!info?.updating;
  const available = !!info?.available;
  const action = updating ? 'Updating...' : available ? 'Update' : 'Check';

  return (
    <>
      <h3 className="mod-label">UPDATES</h3>
      <div className="card rows">
        <Row title="Auto-update" desc="Automatically download new builds on startup">
          <Toggle label="Auto-update" on={!!settings?.autoUpdate} onChange={(on) => setModuleSetting('autoUpdate', on)} />
        </Row>
        <Row title="Module update" desc={upToDate ? 'Up to date' : info!.message}>
          <Button
            look={available ? 'primary' : 'soft'} disabled={updating}
            onClick={() => {
              if (available) void updaterTrigger(true);
              else void updaterTrigger(false);
            }}
          >{action}</Button>
        </Row>
        <Row title="Unload module" desc="Detach and exit process">
          <Button onClick={unloadModule}>Unload</Button>
        </Row>
      </div>
    </>
  );
}

// ---- Blocklist -------------------------------------------------------------

const BLOCKLIST_INFO =
  'Toggle what executor scripts are blocked from using. Changes apply immediately and persist in blocklist.json.';

function BlocklistGroup({ title, names, kind, filter }: {
  title: string; names: BlocklistEntry[]; kind: 'service' | 'function'; filter: string;
}) {
  if (!names.length) return null;
  const q = filter.toLowerCase();
  const shown = q ? names.filter((n) => n.name.toLowerCase().includes(q)) : names;
  if (!shown.length) {
    return (
      <div className="card mod-blk">
        <h4 className="mod-blk-head">{`${title}  (0 matches)`}</h4>
        <div className="mod-blk-empty">No matches</div>
      </div>
    );
  }
  const active = shown.filter((n) => n.blocked).length;
  const heading = filter
    ? `${title}  (${active}/${shown.length} blocked, ${names.length} shown)`
    : `${title}  (${active}/${names.length} blocked)`;
  return (
    <div className="card mod-blk">
      <h4 className="mod-blk-head">{heading}</h4>
      {shown.map((entry) => (
        <div className="mod-blk-row" key={entry.name}>
          <span className={entry.blocked ? 'blocked' : 'allowed'}>{entry.name}</span>
          <Toggle label={entry.name} on={entry.blocked} onChange={() => toggleBlock(entry, kind)} />
        </div>
      ))}
    </div>
  );
}

function BlocklistTab() {
  const blocklist = useStore((s) => s.blocklist);
  const [query, setQuery] = useState('');

  return (
    <>
      <h3 className="mod-label">BLOCKLIST</h3>
      <InfoCard title="API blocklist" desc={BLOCKLIST_INFO} />
      {!!blocklist?.note && (
        <div className="mod-card-gap">
          <InfoCard title="Blocklist config" desc={blocklist.note} warn={!!blocklist.notice} />
        </div>
      )}
      <div className="mod-blk-search">
        <Search value={query} onChange={setQuery} placeholder="Search functions and services..." />
      </div>
      {blocklist && (
        <div className="mod-blk-groups">
          <BlocklistGroup title="SERVICES" names={blocklist.services} kind="service" filter={query} />
          <BlocklistGroup title="FUNCTIONS" names={blocklist.functions} kind="function" filter={query} />
        </div>
      )}
    </>
  );
}

// ---- About -----------------------------------------------------------------

export function ModuleAboutCard() {
  const moduleVersion = useStore((s) => s.module?.state?.version);
  const versions = useStore((s) => s.versions);
  const version = moduleVersion ?? versions?.module ?? versions?.modules?.[0]?.version ?? '';
  const label = version ? `v${version}` : 'v';
  const rows = [
    ['Version', label],
    ['Target Roblox build', 'version-dad5a61e875c45b3'],
    ['Editor', 'ImGuiColorTextEdit (built-in)'],
    ['Icon set', 'Solar bold-duotone'],
  ];
  return (
    <div className="card mod-about mod-about-page">
      <div className="mod-about-head">
        <img src="/orion-logo.png" alt="" className="mod-about-logo" />
        <div>
          <strong>Orion</strong>
          <small>{label}</small>
        </div>
      </div>
      <div className="mod-about-rows">
        {rows.map(([k, v]) => (
          <div className="mod-about-row" key={k}>
            <span>{k}</span>
            <span>{v}</span>
          </div>
        ))}
      </div>
      <div className="mod-about-actions">
        <Button onClick={() => copy(`Orion ${label}, ${navigator.userAgent}`, 'System info')}>Copy system info</Button>
        <Button icon="external" onClick={() => openUrl('https://github.com/Orion-Executor/Module/releases')}>Release notes</Button>
      </div>
      <p className="mod-about-foot">Built for the Roblox client by the Orion project.</p>
    </div>
  );
}
