'use client';

import { useEffect, useState } from 'react';
import { App } from '../App';
import { host } from '../lib/host';
import { hasScene, useStore } from '../lib/store';
import { applyTheme, setCustomThemes } from '../lib/themes';
import { Setup } from '../setup/Setup';

const applyLook = () => {
  const { settings } = useStore.getState();
  const { theme, accent, glass, motion, customThemes } = settings;
  setCustomThemes(customThemes);
  applyTheme(theme, accent);
  document.documentElement.toggleAttribute('data-solid', !glass);
  document.documentElement.toggleAttribute('data-still', !motion);
  document.documentElement.toggleAttribute('data-scene', hasScene(settings));
};

type Kind = 'app' | 'setup';

export default function Page() {
  const [kind, setKind] = useState<Kind | null>(null);

  useEffect(() => {
    applyLook();
    const off = useStore.subscribe((s, prev) => s.settings !== prev.settings && applyLook());
    const hash = location.hash === '#app' ? 'app' : location.hash === '#setup' ? 'setup' : null;
    if (hash) setKind(hash);
    else host.windowKind().then(setKind, () => setKind('setup'));
    return off;
  }, []);

  if (kind === 'app') return <App />;
  if (kind === 'setup') return <Setup />;
  return null;
}
