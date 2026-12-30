import { useEffect, useState } from 'react';
import { host } from './host';

/** The picked wallpaper image as a data URL, loaded only while it is in use. */
export function useWallpaperSrc(at: number, on: boolean) {
  const [src, setSrc] = useState('');
  useEffect(() => {
    if (!on || !at) return void setSrc('');
    let live = true;
    host.wallpaperData().then((d) => live && setSrc(d ?? ''), () => {});
    return () => {
      live = false;
    };
  }, [at, on]);
  return src;
}
