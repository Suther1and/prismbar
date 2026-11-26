import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import {
  getFocusableContextItems,
  shouldHandleContextMenuActivateKey,
  stepUnifiedContextFocus,
  UnifiedContextMenu,
  type UnifiedContextEntry,
} from './UnifiedContextMenu';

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
});
