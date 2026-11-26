import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import {
  computeUnifiedMenuOrigin,
  getFocusableContextItems,
  resolveInitialContextFocusIdx,
  shouldHandleContextMenuActivateKey,
  stepUnifiedContextFocus,
  UnifiedContextMenu,
  type UnifiedContextEntry,
} from './UnifiedContextMenu';
import { resolveExplorerMenuInitialFocusId } from './explorer/ExplorerContextMenu';
import { buildExplorerContextMenuItems } from '../lib/explorerContextMenuLogic';

describe('UnifiedContextMenu keyboard focus helpers and Obsidian Glass markup', () => {
  it('filters only enabled action items and steps circularly across ArrowUp/ArrowDown', () => {
    const entries: UnifiedContextEntry[] = [
      { kind: 'label', id: 'lbl', text: 'Секция', variant: 'sub' },
      { kind: 'item', id: 'open', label: 'Открыть', onSelect: () => {} },
      { kind: 'item', id: 'disabled-act', label: 'Недоступно', disabled: true, onSelect: () => {} },
      { kind: 'separator', id: 'sep-1' },
      {
        kind: 'row',
        id: 'power-row',
        ariaLabel: 'Питание',
        items: [
          { kind: 'item', id: 'lock', label: 'Блок', onSelect: () => {} },
          { kind: 'item', id: 'shutdown', label: 'Выкл', danger: true, onSelect: () => {} },
        ],
      },
      { kind: 'item', id: 'delete', label: 'Удалить', danger: true, onSelect: () => {} },
    ];

    const focusable = getFocusableContextItems(entries);
    expect(focusable.map((i) => i.id)).toEqual(['open', 'lock', 'shutdown', 'delete']);

    expect(stepUnifiedContextFocus(-1, 1, focusable.length)).toBe(0);
    expect(stepUnifiedContextFocus(-1, -1, focusable.length)).toBe(3);
    expect(stepUnifiedContextFocus(0, 1, focusable.length)).toBe(1);
    expect(stepUnifiedContextFocus(3, 1, focusable.length)).toBe(0);
    expect(stepUnifiedContextFocus(0, -1, focusable.length)).toBe(3);
    expect(stepUnifiedContextFocus(0, 1, 0)).toBe(-1);

    // Tabbing from "Выкл" to Win+X "Назад" button INSIDE menu MUST NOT trigger stale focusedIdx
    expect(shouldHandleContextMenuActivateKey(2, focusable.length, true)).toBe(false);
    // Focus on the expected menuitem OR on an external background control (e.g. Search input / tray cell)
    // allows Enter/Space to trigger the mouse-hovered menu item cleanly
    expect(shouldHandleContextMenuActivateKey(2, focusable.length, false)).toBe(true);
    expect(shouldHandleContextMenuActivateKey(-1, focusable.length, false)).toBe(false);
  });

  it('renders header, shortcut hints, separators, danger styling and error alert', () => {
    const html = renderToStaticMarkup(
      createElement(UnifiedContextMenu, {
        mode: 'floating',
        phase: 'open',
        header: 'Windropper',
        error: 'Ошибка запуска',
        entries: [
          {
            kind: 'item',
            id: 'native',
            label: 'Меню приложения',
            hint: 'Shift+ПКМ',
            onSelect: () => {},
          },
          { kind: 'separator', id: 'sep' },
          {
            kind: 'item',
            id: 'kill',
            label: 'Завершить задачу',
            danger: true,
            onSelect: () => {},
          },
        ],
      }),
    );

    expect(html).toContain('role="menu"');
    expect(html).toContain('ucm-floating');
    expect(html).toContain('Windropper');
    expect(html).toContain('Меню приложения');
    expect(html).toContain('Shift+ПКМ');
    expect(html).toContain('role="separator"');
    expect(html).toContain('danger');
    expect(html).toContain('Ошибка запуска');
  });

  it('computes origin-aware transform-origin across all 4 viewport flip quadrants', () => {
    expect(computeUnifiedMenuOrigin(false, false)).toBe('top left');
    expect(computeUnifiedMenuOrigin(true, false)).toBe('top right');
    expect(computeUnifiedMenuOrigin(false, true)).toBe('bottom left');
    expect(computeUnifiedMenuOrigin(true, true)).toBe('bottom right');
  });

  it('renders slidingTrack, 1-level sub-panel header, checkboxes, badges, native icons, muted tone, headerBadge, footer, and origin-aware anchor attrs', () => {
    const html = renderToStaticMarkup(
      createElement(UnifiedContextMenu, {
        mode: 'floating',
        phase: 'open',
        anchorX: 240,
        anchorY: 180,
        slidingTrack: true,
        header: 'Explorer',
        headerBadge: createElement('span', { className: 'test-hdr-badge' }, 'PID 4200'),
        subheadTitle: 'Открыть с помощью',
        onSubheadBack: () => {},
        footer: createElement('div', { className: 'test-footer' }, 'Загрузка…'),
        rootDataAttrs: { 'data-ctx-surface': 'explorer-item' },
        entries: [
          {
            kind: 'item',
            id: 'open-with',
            label: 'Открыть с помощью',
            hasSubmenu: true,
            chevron: true,
            dataAction: 'open-with',
            onSelect: () => {},
          },
          {
            kind: 'item',
            id: 'app-vscode',
            label: 'Visual Studio Code',
            subtitle: 'C:\\Program Files\\VSCode\\Code.exe',
            badge: 'Рекомендуется',
            iconData: 'data:image/png;base64,iVBORw0KGgo=',
            dataAction: 'open-with-app',
            onSelect: () => {},
          },
          {
            kind: 'item',
            id: 'opt-hidden',
            label: 'Скрытые файлы',
            checked: true,
            dataAction: 'toggle-hidden',
            onSelect: () => {},
          },
          {
            kind: 'item',
            id: 'opt-muted',
            label: 'Системное меню Windows',
            tone: 'muted',
            badge: 'Shell',
            onSelect: () => {},
          },
        ],
      }),
    );

    expect(html).toContain('data-ctx-surface="explorer-item"');
    expect(html).toContain('left:240px;top:180px;transform-origin:top left');
    expect(html).not.toContain('data-flipped-x="true"');
    expect(html).not.toContain('data-flipped-y="true"');
    expect(html).toContain('data-ctx-track="true"');
    expect(html).toContain('data-ctx-back="true"');
    expect(html).toContain('Открыть с помощью');
    expect(html).toContain('PID 4200');
    expect(html).toContain('Загрузка…');
    expect(html).toContain('aria-haspopup="menu"');
    expect(html).toContain('data-ctx-action="open-with"');
    expect(html).toContain('data-ctx-action="open-with-app"');
    expect(html).toContain('draggable="false"');
    expect(html).toContain('ucm-item-badge');
    expect(html).toContain('Рекомендуется');
    expect(html).toContain('ucm-item-sub');
    expect(html).toContain('role="menuitemcheckbox"');
    expect(html).toContain('aria-checked="true"');
    expect(html).toContain('ucm-item muted');
  });

  it('falls back to unflipped top left transform-origin under SSR even for large anchor coordinates', () => {
    const html = renderToStaticMarkup(
      createElement(UnifiedContextMenu, {
        mode: 'floating',
        phase: 'open',
        anchorX: 1200,
        anchorY: 750,
        entries: [{ kind: 'item', id: 'open', label: 'Открыть', onSelect: () => {} }],
      }),
    );

    expect(html).toContain('left:1200px;top:750px;transform-origin:top left');
    expect(html).not.toContain('data-flipped-x="true"');
    expect(html).not.toContain('data-flipped-y="true"');
  });

  it('resolves sub-panel initial focus to the first enabled action and preserves return focus on root', () => {
    const subItems = buildExplorerContextMenuItems({
      targetKind: 'item',
      dirPath: 'D:\\Projects',
      entries: [
        {
          name: 'notes.txt',
          path: 'D:\\Projects\\notes.txt',
          isDir: false,
          isHidden: false,
          sizeBytes: 120,
          modifiedMs: 1_700_000_000_000,
          extension: 'txt',
          category: 'document',
          hasPreview: true,
        },
      ],
      hasClipboardFiles: false,
      dualPane: false,
      isPinnedFolder: false,
      showHidden: false,
      sortBy: 'name',
      sortDir: 'asc',
      viewMode: 'list',
      extras: {
        editors: [],
        shellVerbs: [],
        fromCache: true,
        openWith: [
          {
            id: 'app-vscode',
            name: 'VS Code',
            exePath: 'C:\\VSCode\\Code.exe',
            iconData: null,
            recommended: true,
          },
          {
            id: 'app-notepad',
            name: 'Блокнот',
            exePath: 'C:\\Windows\\notepad.exe',
            iconData: null,
            recommended: false,
          },
        ],
      },
      extrasLoading: false,
      panel: 'open-with',
      supportsQuickLook: true,
      supportsLockInspector: false,
      supportsTags: false,
    });

    // Sub-panel focuses the first enabled item so ArrowRight -> Enter activates it immediately
    const subInitialId = resolveExplorerMenuInitialFocusId('open-with', subItems, null);
    expect(subInitialId).toBeTruthy();

    const subEntries: UnifiedContextEntry[] = subItems
      .filter((it) => it.kind === 'action')
      .map((it) => ({
        kind: 'item',
        id: it.id,
        label: it.label,
        disabled: it.disabled,
        onSelect: () => {},
      }));
    const focusable = getFocusableContextItems(subEntries);
    const initialIdx = resolveInitialContextFocusIdx(focusable, subInitialId);
    expect(initialIdx).toBe(0);
    expect(shouldHandleContextMenuActivateKey(initialIdx, focusable.length, false)).toBe(true);

    // Returning to root preserves the trigger item id instead of forcing index 0
    expect(resolveExplorerMenuInitialFocusId('root', subItems, 'open-with')).toBe('open-with');
    expect(resolveExplorerMenuInitialFocusId('root', subItems, null)).toBeNull();

    // UnifiedContextMenu applies initialFocusId immediately so the first sub-panel row is focused
    const focusedHtml = renderToStaticMarkup(
      createElement(UnifiedContextMenu, {
        mode: 'floating',
        phase: 'open',
        subheadTitle: 'Открыть с помощью',
        onSubheadBack: () => {},
        initialFocusId: subInitialId,
        entries: subEntries,
      }),
    );
    expect(focusedHtml).toContain('ucm-item focused');
  });
});
