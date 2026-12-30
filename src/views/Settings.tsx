'use client';

import { Fragment, useEffect, useRef, useState, type MouseEvent, type ReactNode } from 'react';
import { flushSync } from 'react-dom';
import { ThemeEditor } from '../components/ThemeEditor';
import { ModuleAboutCard, ModuleSettings } from './ModuleSettings';
import { Button, Empty, Icon, Search, Select, Slider, Toggle } from '../components/ui';
import { uid } from '../lib/format';
import { host } from '../lib/host';
import type { IconName } from '../lib/icons.gen';
import {
  change, DEFAULT_SETTINGS, fail, loadVersions, pickWallpaper, reinstallFiles, setExploitMethod, toast, useStore, type Page, type Settings as Values,
} from '../lib/store';
import { accentOf, ACCENTS, SCENE_OPTIONS, themeById, THEMES, WALLPAPERS, type Theme } from '../lib/themes';
import { useWallpaperSrc } from '../lib/wallpaper';

type Key = keyof Values;
type BoolKey = { [K in Key]: Values[K] extends boolean ? K : never }[Key];
type Row = { title: string; note: string; keys?: Key[]; control: (v: Values) => ReactNode; below?: (v: Values) => ReactNode; block?: boolean };
interface Section { id: string; name: string; note: string; icon: IconName; groups: { name: string; rows: Row[] }[] }

const flag = (key: BoolKey, title: string, note: string): Row => ({
  title, note, keys: [key],
  control: (v) => <Toggle label={title} on={v[key]} onChange={(on) => change({ [key]: on })} />,
});
type Choice<K extends Key> = Values[K] & (string | number);
const choice = <K extends Key>(key: K, title: string, note: string, options: { value: Choice<K>; label: string; image?: string }[]): Row => ({
  title, note, keys: [key],
  control: (v) => <Select label={title} value={v[key] as Choice<K>} options={options} onChange={(value) => change({ [key]: value })} />,
});
const same = <T extends string | number>(...values: T[]) => values.map((value) => ({ value, label: String(value) }));

const START_PAGES: { value: Page; label: string }[] = [
  { value: 'home', label: 'Home' },
  { value: 'editor', label: 'Editor' },
  { value: 'scripts', label: 'Scripts' },
  { value: 'accounts', label: 'Accounts' },
];
const SHORTCUTS = [
  ['Execute', 'Ctrl Enter'], ['Search everything', 'Ctrl K'], ['New script', 'Ctrl N'], ['Open file', 'Ctrl O'],
  ['Export script', 'Ctrl S'], ['Close tab', 'Ctrl W'], ['Switch page', 'Ctrl 1 to 5'],
];

const saveLog = () => {
  const text = useStore.getState().log.map((l) => `${new Date(l.at).toISOString()} [${l.level}] ${l.text}`).join('\n');
  host.saveFile('orion.log', text).then((name) => name && toast(`Saved ${name}`), fail);
};

export const SECTIONS: Section[] = [
  {
    id: 'general', name: 'General', note: 'Startup and Discord.', icon: 'settings',
    groups: [
      { name: 'Startup', rows: [
        choice('startPage', 'Start page', 'The page shown when Orion opens.', START_PAGES),
        flag('confirmClose', 'Ask before closing', 'Only asks while a client is attached.'),
      ] },
      { name: 'Launch', rows: [
        {
          title: 'Exploit method', note: 'Emulator runs the modified DLL. Injection swaps the stock DLL into RobloxPlayerBeta.dll, renames the emulator DLL to RobloxPlayerBeta.dll.emu, then injects; picking Emulator swaps them back.', keys: ['exploitMethod'],
          control: (v) => <Select label="Exploit method" value={v.exploitMethod} options={[{ value: 'emulator', label: 'Emulator' }, { value: 'injection', label: 'Injection' }]} onChange={(value) => void setExploitMethod(value as Values['exploitMethod'])} />,
        },
        { title: 'Roblox folder', note: 'Auto-detected from Roblox, Bloxstrap, Fishstrap, ExploitStrap and other launchers. Pick a folder to override; Orion writes its files into that single folder and swaps the DLLs there.', control: () => <RobloxFolder /> },
      ] },
      { name: 'Files', rows: [
        { title: 'Reinstall files', note: 'Download every Orion file again and rewrite Orion\'s copies and your selected Roblox folder.', control: () => <FileAction kind="reinstall" />, below: () => <ReinstallProgress /> },
        { title: 'Delete files', note: 'Remove downloaded Orion files, Orion\'s copies of Roblox and the install manifest. Your selected Roblox folder is not changed.', control: () => <FileAction kind="delete" /> },
        { title: 'Restore Roblox', note: 'Put the original RobloxPlayerBeta.dll back from RobloxPlayerBeta.dll.bak and remove Orion files from your selected Roblox folder.', control: () => <FileAction kind="restore" /> },
      ] },
      { name: 'Discord', rows: [
        flag('discord', 'Discord status', 'Show Orion on your Discord profile while it is open.'),
        flag('discordGame', 'Show the game', 'Include the name of the game you are in.'),
      ] },
    ],
  },
  {
    id: 'editor', name: 'Editor', note: 'Text and display.', icon: 'editor',
    groups: [
      { name: 'Text', rows: [
        choice('fontSize', 'Font size', 'Text size in the script editor.', same(11, 12, 13, 14, 15, 16, 18)),
        choice('lineSpacing', 'Line spacing', 'Room between lines.', same('Compact', 'Normal', 'Relaxed')),
        choice('whitespace', 'Show whitespace', 'Draws dots where spaces are.', same('None', 'Selection', 'All')),
        flag('wordWrap', 'Word wrap', 'Wrap long lines instead of scrolling sideways.'),
      ] },
      { name: 'Typing', rows: [flag('autocomplete', 'Autocomplete', 'Suggest Luau, Roblox and executor names.')] },
      { name: 'Display', rows: [
        flag('lineNumbers', 'Line numbers', 'Number each line on the left.'),
        flag('minimap', 'Minimap', 'An outline of the script by the scrollbar.'),
        flag('lineHighlight', 'Highlight current line', 'Tint the line the caret is on.'),
        flag('indentGuides', 'Indent guides', 'Vertical lines for each indent level.'),
        flag('bracketColors', 'Bracket colors', 'Color matching brackets by depth.'),
      ] },
    ],
  },
  {
    id: 'execution', name: 'Execution', note: 'How scripts run on attached clients.', icon: 'bolt',
    groups: [
      { name: 'Running', rows: [
        flag('clearOnRun', 'Clear console on execute', 'Start every run with an empty console.'),
        flag('confirmDetach', 'Ask before detaching', 'Scripts that already ran keep going.'),
      ] },
    ],
  },
  {
    id: 'module', name: 'Module', note: 'Overlay, performance, SaveInstance and module tools.', icon: 'cpu',
    groups: [],
  },
  {
    id: 'console', name: 'Console', note: 'Output, timestamps and history.', icon: 'terminal',
    groups: [{ name: 'Output', rows: [
      flag('timestamps', 'Timestamps', 'Start each line with the time.'),
      flag('autoScroll', 'Follow output', 'Keep the newest line in view.'),
      flag('clearOnAttach', 'Clear on attach', 'Start with an empty console for every client.'),
      choice('history', 'History', 'Lines kept before the oldest are dropped.', [200, 1000, 5000].map((value) => ({ value, label: `${value.toLocaleString('en')} lines` }))),
      { title: 'Export log', note: 'Save every console line to a file.', control: () => <Button onClick={saveLog}>Export</Button> },
    ] }],
  },
  {
    id: 'appearance', name: 'Appearance', note: 'Theme, glass, background and motion.', icon: 'palette',
    groups: [
      { name: 'Theme', rows: [{ title: 'Theme', note: 'Colors for the whole app, editor included.', keys: ['theme'], block: true, control: (v) => <Themes values={v} /> }] },
      { name: 'Accent', rows: [{ title: 'Accent color', note: 'Main buttons, switches and selected items.', keys: ['accent'], control: (v) => <Accents values={v} /> }] },
      { name: 'Background', rows: [
        { title: 'Background', note: 'A picture of yours, or one of these.', keys: ['wallpaper', 'wallpaperDim', 'wallpaperBlur'], block: true, control: (v) => <Wallpapers values={v} /> },
        choice('backdrop', 'Animation', 'Pauses while Orion is not focused.', SCENE_OPTIONS),
      ] },
      { name: 'Effects', rows: [
        flag('glass', 'Liquid glass', 'Glass panels, buttons and menus. Off uses solid colors.'),
        flag('motion', 'Animations', 'Transitions, smooth typing and moving backgrounds.'),
        flag('coverArt', 'Game artwork', 'Show Roblox covers on Home.'),
      ] },
    ],
  },
  {
    id: 'about', name: 'About', note: 'Version, target build, credits and shortcuts.', icon: 'info',
    groups: [
      { name: 'Shortcuts', rows: SHORTCUTS.map(([title, keys]) => ({ title, note: '', control: () => <kbd>{keys}</kbd> })) },
    ],
  },
];

export function Settings() {
  const values = useStore((s) => s.settings);
  const active = useStore((s) => s.settingsSection);
  const [query, setQuery] = useState('');
  const q = query.trim().toLowerCase();
  const section = SECTIONS.find((s) => s.id === active) ?? SECTIONS[0];
  const hits = q
    ? SECTIONS.map((s) => ({ name: s.name, rows: s.groups.flatMap((g) => g.rows).filter((r) => `${r.title} ${r.note}`.toLowerCase().includes(q)) })).filter((g) => g.rows.length)
    : null;
  const moduleView = !q && section.id === 'module';
  const keys = section.groups.flatMap((g) => g.rows).flatMap((r) => r.keys ?? []);
  const changed = keys.some((k) => values[k] !== DEFAULT_SETTINGS[k]);
  const reset = () => {
    change(Object.fromEntries(keys.map((k) => [k, DEFAULT_SETTINGS[k]])));
    toast(`${section.name} settings reset`);
  };

  return (
    <div className="settings">
      <aside className="side">
        <Search value={query} onChange={setQuery} placeholder="Search settings" />
        {SECTIONS.map((s) => (
          <button type="button" key={s.id} aria-current={!q && s === section} onClick={() => { setQuery(''); useStore.setState({ settingsSection: s.id }); }}>
            <Icon name={s.icon} /><span>{s.name}</span>
          </button>
        ))}
      </aside>
      <div className={`settings-main ${moduleView ? 'module-main' : ''}`} key={q ? 'search' : section.id}>
        {moduleView ? <ModuleSettings /> : (
          <>
            <div className="page-head">
              <div>
                <h1>{q ? 'Search results' : section.name}</h1>
                <p>{q ? `Settings that match "${query.trim()}"` : section.note}</p>
              </div>
              {!q && changed && <Button icon="rejoin" look="ghost" onClick={reset}>Reset to defaults</Button>}
            </div>
            {!q && section.id === 'about' && <ModuleAboutCard />}
            {(hits ?? section.groups).map((g) => (
              <section key={g.name}>
                <h3>{g.name}</h3>
                <div className="card rows">
                  {g.rows.map((r) => (
                    <Fragment key={r.title}>
                      <div className={r.block ? 'row block' : 'row'}>
                        <div><strong>{r.title}</strong>{r.note && <small>{r.note}</small>}</div>
                        {r.control(values)}
                      </div>
                      {r.below?.(values)}
                    </Fragment>
                  ))}
                </div>
              </section>
            ))}
            {hits?.length === 0 && <Empty icon="search" title="No setting found" body="Try a shorter word." />}
          </>
        )}
      </div>
    </div>
  );
}

function RobloxFolder() {
  const versions = useStore((s) => s.versions);
  const manual = versions?.installations.find((i) => i.manual);
  const source = versions?.source;
  const state = !versions ? 'Checking'
    : source ? `${source.launcher} · ${source.version}`
    : manual ? `Folder build ${manual.version || 'unknown'} does not match`
    : 'Not found — Orion will download it';
  const refresh = () => loadVersions().catch(fail);
  const choose = () => host.pickRobloxFolder().then((picked) => {
    if (!picked) return;
    toast('Roblox folder selected');
    return refresh();
  }, fail);
  const auto = () => host.clearRobloxFolder().then(() => {
    toast('Roblox detection set to automatic');
    return refresh();
  }, fail);
  return (
    <div className="inline roblox-folder">
      <span title={source?.path ?? manual?.path}>{state}</span>
      {manual && <Button look="ghost" onClick={auto}>Auto</Button>}
      <Button icon="folder" onClick={choose}>Choose folder</Button>
    </div>
  );
}

type FileActionKind = 'reinstall' | 'delete' | 'restore';
const FILE_ACTIONS: Record<FileActionKind, {
  label: string; busy: string; title: string; body: string; toast: (restored: number) => string; run: () => Promise<unknown>;
}> = {
  reinstall: {
    label: 'Reinstall',
    busy: 'Reinstalling...',
    title: 'Reinstall Orion files?',
    body: 'Every Orion file is downloaded again and written into your Roblox folder, with the stock DLL kept as RobloxPlayerBeta.dll.bak. Close Roblox first.',
    toast: () => 'Orion files reinstalled',
    run: () => host.reinstall(),
  },
  delete: {
    label: 'Delete files',
    busy: 'Deleting...',
    title: 'Delete Orion files?',
    body: 'Downloaded Orion files, Orion\'s own Roblox copy and the install manifest are removed. Your selected Roblox folder is not touched. Close Roblox first.',
    toast: () => 'Orion files deleted',
    run: () => host.deleteFiles(),
  },
  restore: {
    label: 'Restore Roblox',
    busy: 'Restoring...',
    title: 'Restore Roblox to normal?',
    body: 'The original RobloxPlayerBeta.dll is put back as RobloxPlayerBeta.dll, RobloxPlayerBeta.dll.emu is removed, and Module.dll, emu.ini and OrionInjector.exe are removed from the Roblox folder. Close Roblox first.',
    toast: (restored) => restored > 0 ? 'Roblox restored to normal' : 'Orion files removed from the Roblox folder',
    run: () => host.restoreRoblox(),
  },
};

function FileAction({ kind }: { kind: FileActionKind }) {
  const reinstalling = useStore((s) => !!s.reinstall);
  const [busy, setBusy] = useState(false);
  const action = FILE_ACTIONS[kind];
  const active = busy || (kind === 'reinstall' && reinstalling);
  const run = () => {
    if (kind === 'reinstall') {
      void reinstallFiles();
      return;
    }
    setBusy(true);
    action.run()
      .then((result) => {
        toast(action.toast(typeof result === 'number' ? result : 0));
        return loadVersions();
      }, fail)
      .finally(() => setBusy(false));
  };
  const ask = () => useStore.setState({
    confirm: { title: action.title, body: action.body, action: action.label, run },
  });
  return (
    <Button
      icon={kind === 'reinstall' ? 'refresh' : kind === 'delete' ? 'trash' : 'rejoin'}
      look={kind === 'reinstall' ? 'soft' : 'danger'}
      disabled={active}
      onClick={ask}
    >
      {active ? action.busy : action.label}
    </Button>
  );
}

const INSTALL_LABELS: Record<string, string> = {
  'Module.dll': 'Orion module',
  'RobloxPlayerBeta.dll': 'Emulator',
  'emu.ini': 'Emulator settings',
  'OrionInjector.exe': 'Injector',
};
const fileSize = (bytes: number) =>
  bytes >= 1073741824 ? `${(bytes / 1073741824).toFixed(2)} GB`
    : bytes >= 102400 ? `${(bytes / 1048576).toFixed(1)} MB`
    : `${(bytes / 1024).toFixed(1)} KB`;

function ReinstallProgress() {
  const state = useStore((s) => s.reinstall);
  const versions = useStore((s) => s.versions);
  const [now, setNow] = useState(Date.now());
  const samples = useRef<{ at: number; got: number }[]>([]);
  const active = !!state;
  const files = versions?.files ?? [];
  const source = versions?.source ?? null;
  const received = state?.received ?? [];
  const isLocal = (i: number) => files[i]?.name === 'Roblox' && !!source;
  const total = active ? files.reduce((n, f, i) => n + (isLocal(i) ? 0 : f.size), 0) : 0;
  const got = active
    ? files.reduce((n, f, i) => n + (isLocal(i) ? 0 : Math.min(received[i] ?? 0, f.size)), 0)
    : 0;

  useEffect(() => {
    if (!state) {
      samples.current = [];
      return;
    }
    const at = Date.now();
    const list = samples.current;
    list.push({ at, got });
    while (list.length > 2 && at - list[0].at > 3000) list.shift();
  }, [state?.started, got]);

  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 250);
    return () => window.clearInterval(timer);
  }, [active]);

  if (!state) return null;

  const at = Math.max(now, samples.current.at(-1)?.at ?? 0);
  const timeline = [...samples.current.filter((s) => s.at >= at - 3000), { at, got }];
  const first = timeline[0];
  const span = Math.max(0.05, (at - first.at) / 1000);
  const speed = Math.max(0, (got - first.got) / span);
  const elapsed = Math.max(0, (at - state.started) / 1000);
  const complete = total > 0 && got >= total;
  const percent = total > 0 ? Math.min(100, Math.floor((got / total) * 100)) : 0;

  let current = -1;
  for (let i = 0; i < files.length; i++) {
    if (isLocal(i)) continue;
    const n = Math.min(received[i] ?? 0, files[i].size);
    if (n > 0 && n < files[i].size) {
      current = i;
      break;
    }
  }
  const currentFile = current >= 0 ? files[current] : null;
  const currentBytes = current >= 0 ? Math.min(received[current] ?? 0, files[current].size) : 0;
  const stage = complete
    ? 'Putting files in place...'
    : currentFile
      ? `Downloading ${INSTALL_LABELS[currentFile.name] ?? currentFile.name} — ${fileSize(currentBytes)} of ${fileSize(currentFile.size)}`
      : elapsed > 1 && got === 0
        ? 'Connecting to the download server...'
        : 'Preparing download...';
  const secondsLeft = complete ? 0 : speed > 0 ? Math.ceil((total - got) / speed) : null;
  const eta = secondsLeft === null
    ? 'Calculating ETA'
    : secondsLeft >= 60
      ? `${Math.floor(secondsLeft / 60)}m ${secondsLeft % 60}s left`
      : `${secondsLeft}s left`;
  const pace = complete
    ? 'Verifying'
    : speed > 0
      ? `${fileSize(speed)}/s`
      : got > 0 ? 'Measuring...' : 'Connecting...';

  return (
    <div className="row-below">
      <div className="reinstall-progress" role="status" aria-live="polite">
        <div className="reinstall-head">
          <span>{stage}</span>
          <b>{percent}%</b>
        </div>
        <div className="bar"><i style={{ width: `${percent}%` }} /></div>
        <div className="reinstall-meta">
          <span>{total > 0 ? `${fileSize(got)} of ${fileSize(total)}` : 'Loading file list...'}</span>
          <span>{pace}</span>
          <span>{eta}</span>
        </div>
      </div>
    </div>
  );
}

/** The new colors spread out from the click. */
function pickLook(patch: Partial<Values>, e: MouseEvent) {
  if (!useStore.getState().settings.motion) return change(patch);
  document.documentElement.style.setProperty('--vx', `${e.clientX}px`);
  document.documentElement.style.setProperty('--vy', `${e.clientY}px`);
  document.startViewTransition(() => flushSync(() => change(patch)));
}

const TONES = ['All', 'Dark', 'Light'] as const;
function Themes({ values }: { values: Values }) {
  const [tone, setTone] = useState<(typeof TONES)[number]>('All');
  const [all, setAll] = useState(false);
  const [editing, setEditing] = useState<Theme | null>(null);
  const mine = values.customThemes.find((t) => t.id === values.theme);
  const match = [...values.customThemes, ...THEMES].filter((t) => tone === 'All' || t.light === (tone === 'Light'));
  const shown = all ? match : match.filter((t, i) => i < 8 || t.id === values.theme);
  return (
    <>
      <div className="block-tools">
        {mine && <Button look="ghost" icon="pen" onClick={() => setEditing(mine)}>Edit</Button>}
        <Button icon="plus" onClick={() => setEditing({ ...themeById(values.theme), id: `custom-${uid()}`, name: 'My theme' })}>New theme</Button>
        <div className="segments" role="group" aria-label="Show">
          {TONES.map((t) => <button type="button" key={t} aria-pressed={tone === t} onClick={() => setTone(t)}>{t}</button>)}
        </div>
      </div>
      {editing && <ThemeEditor start={editing} onClose={() => setEditing(null)} />}
      <div className="themes" role="radiogroup" aria-label="Theme">
        {shown.map((t) => {
          const accent = accentOf(t, values.accent);
          const tile = (n: number) => `color-mix(in srgb, ${accent} ${n}%, ${t.raised})`;
          return (
            <button type="button" key={t.id} role="radio" aria-checked={values.theme === t.id} onClick={(e) => pickLook({ theme: t.id }, e)}>
              <span className="mini" style={{ background: t.bg, borderColor: t.line }}>
                <i className="mini-side" style={{ background: t.card }}>{[t.text, t.dim, t.dim, t.dim].map((c, i) => <i key={i} style={{ background: c }} />)}</i>
                <i className="mini-hero" style={{ background: t.card }}><i style={{ background: t.text }} /><i style={{ background: accent }} /></i>
                {[45, 30, 15].map((n) => <i key={n} className="mini-tile" style={{ background: tile(n) }} />)}
                <i className="mini-foot" style={{ background: t.card }}><i style={{ background: t.dim }} /></i>
              </span>
              {t.name}
              {values.theme === t.id && <Icon name="check" />}
            </button>
          );
        })}
      </div>
      {match.length > 8 && <Button look="ghost" className="themes-all" onClick={() => setAll(!all)}>{all ? 'Show fewer' : `Show all ${match.length} themes`}</Button>}
    </>
  );
}

function Wallpapers({ values }: { values: Values }) {
  const { wallpaper, wallpaperAt, wallpaperDim, wallpaperBlur } = values;
  const image = useWallpaperSrc(wallpaperAt, wallpaper === 'image');
  const tile = (id: string, name: string, css?: string) => (
    <button type="button" key={id} role="radio" aria-checked={wallpaper === id} onClick={() => change({ wallpaper: id })}>
      <span style={{ background: css }} />
      {name}
      {wallpaper === id && <Icon name="check" />}
    </button>
  );
  return (
    <>
      <div className="block-tools"><Button icon="image" onClick={pickWallpaper}>{wallpaperAt ? 'Change image' : 'Choose image'}</Button></div>
      <div className="wallpapers" role="radiogroup" aria-label="Background">
        {tile('none', 'None')}
        {wallpaperAt > 0 && tile('image', 'Your image', image ? `url("${image}") center / cover` : undefined)}
        {WALLPAPERS.map((w) => tile(w.id, w.name, w.css))}
      </div>
      {wallpaper !== 'none' && (
        <div className="adjust">
          <span>Dim</span><Slider label="Dim" value={wallpaperDim} max={90} unit="%" onChange={(n) => change({ wallpaperDim: n })} />
          <span>Blur</span><Slider label="Blur" value={wallpaperBlur} max={40} unit="px" onChange={(n) => change({ wallpaperBlur: n })} />
        </div>
      )}
    </>
  );
}

function Accents({ values }: { values: Values }) {
  return (
    <div className="accents" role="radiogroup" aria-label="Accent color">
      {ACCENTS.filter((a) => a.color !== themeById(values.theme).accent || a.id === values.accent).map((a) => (
        <button
          type="button" key={a.id} role="radio" aria-checked={values.accent === a.id} aria-label={a.name} title={a.name}
          style={{ background: a.color || themeById(values.theme).accent }} onClick={(e) => pickLook({ accent: a.id }, e)}
        />
      ))}
    </div>
  );
}
