import React from 'react';
import ReactDOM from 'react-dom/client';
import './styles/fonts.css';
import './styles/tokens.css';
import './styles/themes.css';
import { TaskbarView } from './components/TaskbarView';
import { StartView } from './components/StartView';
import { FlyoutView } from './components/FlyoutView';
import {
  applyThemeProfileToDocument,
  DEFAULT_THEME_PROFILE,
  shouldApplyThemeUpdate,
  type ThemeProfile,
} from './lib/theme';
import {
  getBackdropMode,
  getThemeProfile,
  isTauri,
  onEvent,
  type BackdropMode,
} from './lib/ipc';

const view = new URLSearchParams(window.location.search).get('view') || 'taskbar';

function applyBackdropMode(mode: unknown) {
  if (mode === 'dcomp' || mode === 'none') {
    document.documentElement.dataset.backdrop = mode;
  }
}

if (typeof document !== 'undefined') {
  document.documentElement.dataset.backdrop = 'dcomp';
  let appliedTheme: ThemeProfile | null = null;
  applyThemeProfileToDocument(DEFAULT_THEME_PROFILE);

  const commitTheme = (next: ThemeProfile | null | undefined) => {
    if (document.documentElement.dataset.themeDragging === '1') {
      return;
    }
    if (!next || !shouldApplyThemeUpdate(appliedTheme, next)) {
      return;
    }
    appliedTheme = applyThemeProfileToDocument(next);
  };

  if (isTauri()) {
    void getBackdropMode()
      .then((mode) => applyBackdropMode(mode))
      .catch(() => {
        applyBackdropMode('none');
      });
    void onEvent<BackdropMode | { mode?: BackdropMode }>('backdrop-mode-updated', (payload) => {
      const mode = typeof payload === 'string' ? payload : payload?.mode;
      applyBackdropMode(mode);
    });
    void getThemeProfile()
      .then((profile) => commitTheme(profile))
      .catch(() => {});
    void onEvent<ThemeProfile>('theme-updated', (profile) => {
      commitTheme(profile);
    });
  }
}

const Root: React.FC = () => {
  if (view === 'start') return <StartView />;
  if (view === 'flyout') return <FlyoutView />;
  return <TaskbarView />;
};

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <Root />
  </React.StrictMode>,
);
