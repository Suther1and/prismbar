import { describe, expect, it } from 'vitest';
import {
  canGoBack,
  canGoForward,
  computeScrollTopForGridIndex,
  computeScrollTopForListIndex,
  computeVisibleBreadcrumbStartIndex,
  computeVirtualGridRange,
  computeVirtualListRange,
  createHistoryState,
  defaultSortDirForField,
  filterDirectoryEntries,
  formatFileDate,
  formatFileSize,
  formatFolderSizeLabel,
  formatItemCountRu,
  formatObjectCountRu,
  formatRussianCount,
  getEntryTypeLabel,
  navigateHistoryBack,
  navigateHistoryForward,
  normalizeHistoryPath,
  pushHistoryPath,
  type FileEntry,
} from './fileExplorerLogic';

function makeEntry(overrides: Partial<FileEntry> & { name: string }): FileEntry {
  const isDir = overrides.isDir ?? false;
  return {
    name: overrides.name,
    path: overrides.path ?? `C:\\Test\\${overrides.name}`,
    isDir,
    isHidden: overrides.isHidden ?? false,
    sizeBytes: overrides.sizeBytes ?? (isDir ? 0 : 1024),
    modifiedMs: overrides.modifiedMs ?? 1_700_000_000_000,
    extension: overrides.extension ?? '',
    category: overrides.category ?? (isDir ? 'folder' : 'file'),
    hasPreview: overrides.hasPreview ?? false,
  };
}

describe('computeVirtualListRange', () => {
  it('returns zeroed range for empty lists', () => {
    expect(
      computeVirtualListRange({
        totalCount: 0,
        scrollTop: 200,
        viewportHeight: 400,
        rowHeight: 36,
        overscan: 4,
      }),
    ).toEqual({
      startIndex: 0,
      endIndex: 0,
      topSpacerPx: 0,
      bottomSpacerPx: 0,
      totalHeightPx: 0,
    });
  });

  it('computes exact visible window and spacers for 2000 items', () => {
    const totalCount = 2000;
    const rowHeight = 36;
    const range = computeVirtualListRange({
      totalCount,
      scrollTop: 36 * 500 + 14, // scrolled into row 500
      viewportHeight: 360, // 10 rows visible (touches row 510 too)
      rowHeight,
      overscan: 3,
    });

    expect(range.totalHeightPx).toBe(2000 * 36);
    expect(range.startIndex).toBe(497);
    expect(range.endIndex).toBe(514);
    expect(range.topSpacerPx).toBe(497 * 36);
    expect(range.bottomSpacerPx).toBe((2000 - 514) * 36);
    expect(
      range.topSpacerPx + (range.endIndex - range.startIndex) * rowHeight + range.bottomSpacerPx,
    ).toBe(range.totalHeightPx);
  });

  it('clamps stale scrollTop past the end after filtering down', () => {
    const range = computeVirtualListRange({
      totalCount: 20,
      scrollTop: 50_000,
      viewportHeight: 360, // 10 rows
      rowHeight: 36,
      overscan: 2,
    });

    expect(range.startIndex).toBe(8);
    expect(range.endIndex).toBe(20);
    expect(range.bottomSpacerPx).toBe(0);
    expect(range.topSpacerPx).toBe(8 * 36);
  });
});

describe('computeVirtualGridRange', () => {
  it('calculates responsive columns and aligned row slices across 1500 items', () => {
    const range = computeVirtualGridRange({
      totalCount: 1500,
      scrollTop: 120 * 40, // row 40
      viewportHeight: 480, // 4 rows
      containerWidth: 500, // fits 4 * 110 + 3 * 12 = 476 <= 500
      cellMinWidth: 110,
      cellGap: 12,
      rowHeight: 120,
      overscan: 1,
    });

    expect(range.columns).toBe(4);
    // 1500 / 4 = 375 rows
    expect(range.totalHeightPx).toBe(375 * 120);
    // visible rows 40..44 -> with overscan 1 -> rows 39..45
    expect(range.startIndex).toBe(39 * 4);
    expect(range.endIndex).toBe(45 * 4);
    expect(range.topSpacerPx).toBe(39 * 120);
    expect(range.bottomSpacerPx).toBe((375 - 45) * 120);
  });

  it('handles partial final grid row cleanly without exceeding totalCount', () => {
    const range = computeVirtualGridRange({
      totalCount: 503,
      scrollTop: 99_999,
      viewportHeight: 300,
      containerWidth: 400,
      cellMinWidth: 100,
      cellGap: 0,
      rowHeight: 100,
      overscan: 1,
    });

    expect(range.columns).toBe(4);
    // 503 / 4 = 126 rows (last row has 3 items)
    expect(range.totalHeightPx).toBe(126 * 100);
    expect(range.endIndex).toBe(503);
    expect(range.bottomSpacerPx).toBe(0);
    expect(range.startIndex % 4).toBe(0);
  });

  it('falls back to 1 column when container is narrower than cellMinWidth', () => {
    const range = computeVirtualGridRange({
      totalCount: 10,
      scrollTop: 0,
      viewportHeight: 200,
      containerWidth: 64,
      cellMinWidth: 120,
      cellGap: 12,
      rowHeight: 100,
      overscan: 0,
    });

    expect(range.columns).toBe(1);
    expect(range.startIndex).toBe(0);
    expect(range.endIndex).toBe(2);
  });
});

describe('history stack reducer', () => {
  it('supports push, back, forward, duplicate skip, and branch truncation', () => {
    let state = createHistoryState('C:\\Users\\Test');
    expect(canGoBack(state)).toBe(false);
    expect(canGoForward(state)).toBe(false);

    // Same-path push (case/slash variant) must be a no-op
    state = pushHistoryPath(state, 'c:/users/test/');
    expect(state.entries).toHaveLength(1);

    state = pushHistoryPath(state, 'C:\\Users\\Test\\Documents');
    state = pushHistoryPath(state, 'C:\\Users\\Test\\Downloads');
    expect(canGoBack(state)).toBe(true);
    expect(canGoForward(state)).toBe(false);

    const back1 = navigateHistoryBack(state);
    state = back1.state;
    expect(back1.path).toBe('C:\\Users\\Test\\Documents');
    expect(canGoBack(state)).toBe(true);
    expect(canGoForward(state)).toBe(true);

    const fwd1 = navigateHistoryForward(state);
    state = fwd1.state;
    expect(fwd1.path).toBe('C:\\Users\\Test\\Downloads');
    expect(canGoForward(state)).toBe(false);

    // Go back once then push a new branch -> truncates forward history
    state = navigateHistoryBack(state).state;
    state = pushHistoryPath(state, 'C:\\Windows');
    expect(canGoForward(state)).toBe(false);
    expect(state.entries).toEqual([
      'C:\\Users\\Test',
      'C:\\Users\\Test\\Documents',
      'C:\\Windows',
    ]);

    // Forward past end returns null cleanly
    const noopFwd = navigateHistoryForward(state);
    expect(noopFwd.path).toBeNull();
  });
});

describe('filterDirectoryEntries with RU<->EN layout mapping', () => {
  const sample: FileEntry[] = [
    makeEntry({ name: 'Projects', isDir: true, category: 'folder' }),
    makeEntry({ name: 'README.md', extension: 'md', category: 'document' }),
    makeEntry({ name: 'Отчет_2026_финал.pdf', extension: 'pdf', category: 'document' }),
    makeEntry({ name: 'screenshot.png', extension: 'png', category: 'image', hasPreview: true }),
  ];

  it('returns full list for empty/whitespace queries', () => {
    expect(filterDirectoryEntries(sample, '   ')).toHaveLength(4);
  });

  it('matches wrong-layout RU query against EN file names and extensions', () => {
    // "куфвьу" on RU keyboard == "readme"
    expect(filterDirectoryEntries(sample, 'куфвьу').map((e) => e.name)).toEqual(['README.md']);
    // "зтп" on RU keyboard == "png"
    expect(filterDirectoryEntries(sample, 'зтп').map((e) => e.name)).toEqual(['screenshot.png']);
  });

  it('matches wrong-layout EN query against Russian file names', () => {
    // "jnxtn" on EN keyboard == "отчет"
    expect(filterDirectoryEntries(sample, 'jnxtn').map((e) => e.name)).toEqual([
      'Отчет_2026_финал.pdf',
    ]);
  });

  it('matches multi-word queries and type labels', () => {
    expect(filterDirectoryEntries(sample, 'отчет 2026').map((e) => e.name)).toEqual([
      'Отчет_2026_финал.pdf',
    ]);
    expect(filterDirectoryEntries(sample, 'папка').map((e) => e.name)).toEqual(['Projects']);
  });
});

describe('formatting helpers', () => {
  it('formats sizes cleanly across B/KB/MB/GB/TB and folders', () => {
    expect(formatFileSize(4096, true)).toBe('—');
    expect(formatFileSize(0, false)).toBe('0 Б');
    expect(formatFileSize(-10, false)).toBe('0 Б');
    expect(formatFileSize(512, false)).toBe('512 Б');
    expect(formatFileSize(1536, false)).toBe('1.5 КБ');
    expect(formatFileSize(2 * 1024 * 1024, false)).toBe('2 МБ');
    expect(formatFileSize(2.5 * 1024 * 1024 * 1024, false)).toBe('2.5 ГБ');
  });

  it('formats Russian/numeric modified dates deterministically', () => {
    const now = new Date(2026, 10, 21, 18, 0, 0).getTime(); // 21.11.2026 18:00
    const todayTs = new Date(2026, 10, 21, 9, 5, 0).getTime();
    const yesterdayTs = new Date(2026, 10, 20, 22, 15, 0).getTime();
    const olderTs = new Date(2025, 0, 7, 8, 3, 0).getTime();

    expect(formatFileDate(0, now)).toBe('—');
    expect(formatFileDate(todayTs, now)).toBe('Сегодня, 09:05');
    expect(formatFileDate(yesterdayTs, now)).toBe('Вчера, 22:15');
    expect(formatFileDate(olderTs, now)).toBe('07.01.2025 08:03');
  });

  it('formats entry type labels cleanly', () => {
    expect(getEntryTypeLabel({ isDir: true, category: 'folder', extension: '' })).toBe('Папка');
    expect(getEntryTypeLabel({ isDir: false, category: 'image', extension: 'png' })).toBe(
      'Изображение PNG',
    );
    expect(getEntryTypeLabel({ isDir: false, category: 'code', extension: 'ts' })).toBe('Код TS');
    expect(getEntryTypeLabel({ isDir: false, category: 'file', extension: '' })).toBe('Файл');
  });
});

describe('POSIX history normalization and navigation', () => {
  it('preserves POSIX forward slashes and strips trailing slashes except root', () => {
    expect(normalizeHistoryPath('/')).toBe('/');
    expect(normalizeHistoryPath('///')).toBe('/');
    expect(normalizeHistoryPath('/Users/alex/Desktop/')).toBe('/Users/alex/Desktop');
    expect(normalizeHistoryPath('/Volumes/WorkSSD///')).toBe('/Volumes/WorkSSD');
    expect(normalizeHistoryPath('C:\\Users\\alex\\')).toBe('c:\\users\\alex');
    expect(normalizeHistoryPath('C:\\')).toBe('c:\\');
    expect(normalizeHistoryPath('\\\\server\\share\\')).toBe('\\\\server\\share');
  });

  it('pushes and navigates POSIX paths without turning / into \\', () => {
    let h = createHistoryState('/');
    h = pushHistoryPath(h, '/'); // duplicate root ignored
    h = pushHistoryPath(h, '///'); // duplicate normalized root ignored
    expect(h.entries).toEqual(['/']);

    h = pushHistoryPath(h, '/Users/alex/Desktop/');
    h = pushHistoryPath(h, '/Users/alex/Desktop'); // trailing-slash duplicate ignored
    h = pushHistoryPath(h, '/Volumes/WorkSSD');
    expect(h.entries).toEqual(['/', '/Users/alex/Desktop/', '/Volumes/WorkSSD']);
    expect(h.index).toBe(2);

    const back1 = navigateHistoryBack(h);
    expect(back1.path).toBe('/Users/alex/Desktop/');
    h = back1.state;

    const back2 = navigateHistoryBack(h);
    expect(back2.path).toBe('/');
    h = back2.state;

    const fwd = navigateHistoryForward(h);
    expect(fwd.path).toBe('/Users/alex/Desktop/');
  });

  it('picks newest/largest desc for date and size and asc for name and type', () => {
    expect(defaultSortDirForField('date')).toBe('desc');
    expect(defaultSortDirForField('size')).toBe('desc');
    expect(defaultSortDirForField('name')).toBe('asc');
    expect(defaultSortDirForField('type')).toBe('asc');
  });

  it('computes scroll-into-view targets for virtualized list and grid indices', () => {
    // Already visible item keeps scrollTop unchanged: (index, currentScrollTop, viewportHeight, rowHeight)
    expect(computeScrollTopForListIndex(5, 100, 360, 36)).toBe(100);
    // Item above viewport scrolls up to item top
    expect(computeScrollTopForListIndex(2, 200, 360, 36)).toBe(72);
    // Item below viewport scrolls minimally so item bottom aligns with viewport bottom
    expect(computeScrollTopForListIndex(50, 0, 360, 36)).toBe(51 * 36 - 360);

    // Grid index 25 with 5 columns -> row 5 (itemBottom = 6 * 140 = 840)
    expect(computeScrollTopForGridIndex(25, 5, 0, 420, 140)).toBe(840 - 420);
    // Already visible grid row stays unchanged
    expect(computeScrollTopForGridIndex(5, 5, 100, 420, 140)).toBe(100);
  });
});

describe('Russian count & folder-size formatters and Start explorer.css invariants', () => {
  it('pluralizes Russian counts cleanly across 0..111 edge cases and sanitizes NaN/negative inputs', () => {
    const itemCases: Array<[number, string]> = [
      [0, '0 элементов'],
      [1, '1 элемент'],
      [2, '2 элемента'],
      [4, '4 элемента'],
      [5, '5 элементов'],
      [11, '11 элементов'],
      [14, '14 элементов'],
      [21, '21 элемент'],
      [22, '22 элемента'],
      [25, '25 элементов'],
      [111, '111 элементов'],
    ];
    for (const [count, expected] of itemCases) {
      expect(formatItemCountRu(count)).toBe(expected);
    }

    const objectCases: Array<[number, string]> = [
      [0, '0 объектов'],
      [1, '1 объект'],
      [2, '2 объекта'],
      [4, '4 объекта'],
      [5, '5 объектов'],
      [11, '11 объектов'],
      [14, '14 объектов'],
      [21, '21 объект'],
      [22, '22 объекта'],
      [25, '25 объектов'],
      [111, '111 объектов'],
    ];
    for (const [count, expected] of objectCases) {
      expect(formatObjectCountRu(count)).toBe(expected);
    }

    expect(formatRussianCount(Number.NaN, 'файл', 'файла', 'файлов')).toBe('0 файлов');
    expect(formatRussianCount(-7, 'файл', 'файла', 'файлов')).toBe('0 файлов');
    expect(formatRussianCount(Number.POSITIVE_INFINITY, 'файл', 'файла', 'файлов')).toBe(
      '0 файлов',
    );
    expect(formatRussianCount(3.9, 'файл', 'файла', 'файлов')).toBe('3 файла');
  });

  it('formats folder size summaries for both truncated and complete scans', () => {
    expect(
      formatFolderSizeLabel({
        sizeBytes: 2 * 1024 * 1024,
        itemCount: 21,
        truncated: false,
      }),
    ).toBe('2 МБ · 21 элемент');

    expect(
      formatFolderSizeLabel({
        sizeBytes: 1536,
        itemCount: 111,
        truncated: true,
      }),
    ).toBe('> 1.5 КБ · 111 элементов');
  });

  it('enforces >= 11px typography floor and readable var(--t3) breadcrumb separators in explorer.css', async () => {
    // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
    const fsMod = await import('node:fs');
    const css: string = fsMod.readFileSync(
      new URL('../styles/explorer.css', import.meta.url),
      'utf8',
    );

    const fontSizes = [...css.matchAll(/font-size:\s*([0-9.]+)px/g)].map((m) => Number(m[1]));
    expect(fontSizes.length).toBeGreaterThan(0);
    for (const px of fontSizes) {
      expect(px).toBeGreaterThanOrEqual(11);
    }

    const sepMatch = css.match(/\.fx-crumb-sep\s*\{([^}]*)\}/);
    expect(sepMatch).not.toBeNull();
    expect(sepMatch?.[1]).toContain('color: var(--t3)');
    expect(sepMatch?.[1]).not.toContain('var(--t4)');
  });

  it('collapses leading ancestor breadcrumbs only when segments exceed available width', () => {
    // Everything fits: C: (42), Users (68), loki2 (62), .t3 (46), projects (78), app (52) => 348 + 5*1 = 353
    const widths = [42, 68, 62, 46, 78, 52];
    expect(computeVisibleBreadcrumbStartIndex(widths, 400, 44, 1)).toBe(0);
    expect(computeVisibleBreadcrumbStartIndex(widths, 353, 44, 1)).toBe(0);

    // Tighter width: budget = 220 - 44 - 1 = 175 => fits app (52) + 1 + projects (78) = 131; + 1 + .t3 (46) = 178 > 175
    expect(computeVisibleBreadcrumbStartIndex(widths, 220, 44, 1)).toBe(4);

    // Medium width: budget = 240 - 44 - 1 = 195 => fits .t3 (46) + projects (78) + app (52) + 2 = 178 <= 195
    expect(computeVisibleBreadcrumbStartIndex(widths, 240, 44, 1)).toBe(3);

    // Narrow width where even current folder exceeds budget: always keeps current (last) segment
    expect(computeVisibleBreadcrumbStartIndex(widths, 80, 44, 1)).toBe(5);

    // Single-segment and empty paths never collapse
    expect(computeVisibleBreadcrumbStartIndex([120], 80, 44, 1)).toBe(0);
    expect(computeVisibleBreadcrumbStartIndex([], 80, 44, 1)).toBe(0);
  });
});
