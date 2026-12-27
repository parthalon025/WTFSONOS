import { useLayoutEffect } from 'react';

import './styles/controls.css';
import './styles/layout.css';
import './styles/views.css';
import { type AppWindow, currentWindow } from './contract';
import { AppProvider } from './state';
import { Mini } from './windows/Mini';
import { Shell } from './windows/Shell';

export function App({ window: kind = currentWindow() }: { window?: AppWindow }) {
  // The tokens are tighter in the two small windows.
  useLayoutEffect(() => {
    document.documentElement.dataset['window'] = kind;
  }, [kind]);

  return (
    <AppProvider fresh={kind === 'flyout'}>
      {kind === 'mini' ? <Mini /> : <Shell window={kind} />}
    </AppProvider>
  );
}
