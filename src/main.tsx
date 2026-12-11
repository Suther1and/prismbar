import React from 'react';
import ReactDOM from 'react-dom/client';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import './styles/fonts.css';
import './styles/tokens.css';
import './styles/themes.css';
import './styles/shell-host.css';
import { TaskbarView } from './components/TaskbarView';
import { StartView } from './components/StartView';
import { FlyoutView } from './components/FlyoutView';
import { ExplorerView } from './components/explorer/ExplorerView';
import { TaskManagerView } from './components/taskmanager/TaskManagerView';
import { ScreenshotEditorView } from './components/screenshot/ScreenshotEditorView';
import { SettingsView } from './components/settings/SettingsView';
import { AltTabView } from './components/overlays/AltTabView';
import { OsdView } from './components/overlays/OsdView';
import { ClipboardView } from './components/overlays/ClipboardView';
import './styles/obsidian-explorer.css';
import './styles/task-manager.css';
import './styles/alttab.css';
import './styles/osd.css';
import './styles/clipboard.css';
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
  normalizeStartStatePayload,
  onEvent,
  type BackdropMode,
  type StartStateEvent,
  type WindowVisibilityEvent,
} from './lib/ipc';
import {
  initialWindowHiddenForView,
  resolveShellView,
  shouldApplyWindowVisibility,
} from './lib/shellHostLogic';

const view = resolveShellView(window.location.search);

function currentWindowLabel(): string {
  if (isTauri()) {
    try {
      const label = getCurrentWebviewWindow().label;
      if (label) return label;
    } catch {
      // fall back to resolved view query parameter
    }
  }
  return view;
}

function applyBackdropMode(mode: unknown) {
  if (mode === 'dcomp' || mode === 'none') {
    document.documentElement.dataset.backdrop = mode;
  }
}

function setDocumentWindowHidden(hidden: boolean) {
  document.documentElement.dataset.windowHidden = hidden ? 'true' : 'false';
}

if (typeof document !== 'undefined') {
  const tauriEnv = isTauri();
  const winLabel = currentWindowLabel();
  document.documentElement.dataset.backdrop = 'dcomp';
  document.documentElement.dataset.shellView = view;
  setDocumentWindowHidden(initialWindowHiddenForView(view, tauriEnv, winLabel));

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

  if (tauriEnv) {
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
    void onEvent<WindowVisibilityEvent>('window-visibility', (payload) => {
      if (shouldApplyWindowVisibility(winLabel, payload)) {
        setDocumentWindowHidden(!payload.visible);
      }
    });
    if (view === 'start') {
      void onEvent<boolean | StartStateEvent>('start-state', (payload) => {
        const next = normalizeStartStatePayload(payload);
        if (next.open) setDocumentWindowHidden(false);
      });
    } else if (view === 'flyout') {
      void onEvent<unknown>('flyout-show', () => setDocumentWindowHidden(false));
      void onEvent<unknown>('flyout-hide-immediate', () => setDocumentWindowHidden(true));
    } else if (view === 'alttab') {
      void onEvent<unknown>('alttab-show', () => setDocumentWindowHidden(false));
      void onEvent<unknown>('alttab-hide', () => setDocumentWindowHidden(true));
    } else if (view === 'osd') {
      void onEvent<unknown>('osd-show', () => setDocumentWindowHidden(false));
      void onEvent<unknown>('osd-hidden', () => setDocumentWindowHidden(true));
    } else if (view === 'clipboard') {
      void onEvent<unknown>('clipboard-show', () => setDocumentWindowHidden(false));
      void onEvent<unknown>('clipboard-hide', () => setDocumentWindowHidden(true));
    } else if (view === 'settings') {
      void onEvent<unknown>('settings-navigate', () => setDocumentWindowHidden(false));
    }
  }
}

const Root: React.FC = () => {
  switch (view) {
    case 'start':
      return <StartView />;
    case 'flyout':
      return <FlyoutView />;
    case 'explorer':
      return <ExplorerView />;
    case 'task_manager':
      return <TaskManagerView />;
    case 'screenshot_editor':
      return <ScreenshotEditorView />;
    case 'settings':
      return <SettingsView />;
    case 'alttab':
      return <AltTabView />;
    case 'osd':
      return <OsdView />;
    case 'clipboard':
      return <ClipboardView />;
    default:
      return <TaskbarView />;
  }
};

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <Root />
  </React.StrictMode>,
);
