import type { Metadata } from 'next';
import type { ReactNode } from 'react';
import '@fontsource-variable/inter/opsz.css';
import '../styles/base.css';
import '../styles/setup.css';
import '../styles/app.css';

export const metadata: Metadata = {
  title: 'Orion',
  icons: '/orion-icon.png',
};

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en" suppressHydrationWarning>
      <body>
        <div id="root">{children}</div>
      </body>
    </html>
  );
}
