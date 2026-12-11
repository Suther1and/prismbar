import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { TaskManagerView } from '../components/taskmanager/TaskManagerView';
import { LockInspectorWorkspace } from '../components/taskmanager/LockInspectorWorkspace';
import { StartupWorkspace } from '../components/taskmanager/StartupWorkspace';
import {
  PerformanceWorkspace,
  Tier3OptInModal,
} from '../components/taskmanager/PerformanceWorkspace';
import {
  CopyGlyph,
  FolderGlyph,
  GenericProcessGlyph,
  PowerGlyph,
  RefreshGlyph,
  ShieldGlyph,
} from '../components/taskmanager/taskManagerIcons';
import {
  buildPerformanceChartSeries,
  buildProcessColumnTotals,
  buildProcessRows,
  buildTelemetryStripCells,
  buildTopConsumersForSubsystem,
  classifyProcessCategory,
  computeStartupFilterCounts,
  createMockHelperStatus,
  createMockLockScanState,
  createMockPerformanceHistory,
  createMockProcessesSnapshot,
  createMockSensorLayer,
  createMockStartupSnapshot,
  createMockUnifiedTelemetry,
  cycleTaskManagerSection,
  deriveHelperViewModel,
  deriveLockStatusMessage,
  deriveSensorTierSummary,
  filterAndSortStartupEntries,
  filterTopProcesses,
  formatBytesTotalRu,
  formatClockMhzRu,
  formatDiskThroughput,
  formatElapsedDurationRu,
  formatFanRpmRu,
  formatLinkSpeedRu,
  formatLockKindRu,
  formatLockTargetLabel,
  formatLockTargetShortLabel,
  formatMemoryMbRu,
  formatNetworkSpeedRu,
  formatPollIntervalLabel,
  formatPortsSummary,
  formatPriorityLabelRu,
  formatProcessActionErrorRu,
  formatProcessGpuPctRu,
  formatProcessNetRu,
  formatRamPairRu,
  formatScanPhaseRu,
  formatStartupImpactRu,
  formatStartupSourceBadgeRu,
  formatStartupSourceDetailTitleRu,
  formatTempHonest,
  formatUptimeRu,
  formatWattsRu,
  isCriticalOsProcess,
  isUngroupedCliProcess,
  isWindowsSystemExePath,
  mergeRecentLockTargets,
  normalizePollIntervalMs,
  normalizeProcessesViewMode,
  normalizeSensorTierMode,
  normalizeTaskManagerSection,
  normalizeTaskManagerSubsystem,
  parseLockTargetInput,
  readPersistedSystemCollapsed,
  reconcileFrozenProcessRows,
  reduceTaskManagerHandoff,
  resolveChartCrosshair,
  resolveProcessTargetForFocus,
  resolveTaskManagerShortcut,
  SAFE_PROCESS_PRIORITIES,
  selectPrimaryGpuIndex,
  STARTUP_FILTER_OPTIONS,
  TASK_MANAGER_SECTIONS,
  TM_SYSTEM_COLLAPSED_STORAGE_KEY,
  validateDroppedStartupPaths,
  writePersistedSystemCollapsed,
} from './taskManagerLogic';
import { buildExplorerContextMenuItems } from './explorerContextMenuLogic';
import {
  VIRTUAL_NETWORK_URI,
  VIRTUAL_RECENT_URI,
  VIRTUAL_TRASH_URI,
} from './explorerSessionLogic';
import { computeVirtualListRange } from './fileExplorerLogic';

describe('taskManagerLogic — sections, shortcuts, honest metrics & helper view-model', () => {
  it('normalizes sections, subsystems, and poll rates cleanly', () => {
    expect(TASK_MANAGER_SECTIONS.map((s) => s.id)).toEqual([
      'processes',
      'performance',
      'startup',
      'locks',
    ]);
    expect(normalizeTaskManagerSection('PERFORMANCE')).toBe('performance');
    expect(normalizeTaskManagerSection('startup')).toBe('startup');
    expect(normalizeTaskManagerSection('locks')).toBe('locks');
    expect(normalizeTaskManagerSection('invalid')).toBe('processes');

    expect(normalizeTaskManagerSubsystem('GPU')).toBe('gpu');
    expect(normalizeTaskManagerSubsystem('net')).toBe('net');
    expect(normalizeTaskManagerSubsystem('unknown')).toBe('cpu');

    expect(normalizePollIntervalMs(0)).toBe(0);
    expect(normalizePollIntervalMs(450)).toBe(500);
    expect(normalizePollIntervalMs(1000)).toBe(1000);
    expect(normalizePollIntervalMs(3500)).toBe(2000);

    expect(formatPollIntervalLabel(500)).toBe('Опрос 0.5 с');
    expect(formatPollIntervalLabel(1000)).toBe('Опрос 1 с');
    expect(formatPollIntervalLabel(2000)).toBe('Опрос 2 с');
    expect(formatPollIntervalLabel(0)).toBe('Остановлено');
  });

  it('resolves keyboard shortcuts 1-3, Ctrl+Tab, Ctrl+L, Ctrl+F, and cascading Esc', () => {
    const baseCtx = {
      activeSection: 'processes' as const,
      searchQuery: '',
      hasOpenPopover: false,
    };

    expect(resolveTaskManagerShortcut({ key: '1' }, baseCtx)).toEqual({
      type: 'switch_section',
      section: 'processes',
    });
    expect(resolveTaskManagerShortcut({ key: '2' }, baseCtx)).toEqual({
      type: 'switch_section',
      section: 'performance',
    });
    expect(resolveTaskManagerShortcut({ key: '3' }, baseCtx)).toEqual({
      type: 'switch_section',
      section: 'startup',
    });
    // Numeric shortcuts must NOT steal typing inside search inputs
    expect(resolveTaskManagerShortcut({ key: '2', isEditingInput: true }, baseCtx)).toBeNull();

    // Ctrl+Tab & Ctrl+Shift+Tab cycle all 4 views
    expect(resolveTaskManagerShortcut({ key: 'Tab', ctrlKey: true }, baseCtx)).toEqual({
      type: 'switch_section',
      section: 'performance',
    });
    expect(
      resolveTaskManagerShortcut({ key: 'Tab', ctrlKey: true, shiftKey: true }, baseCtx),
    ).toEqual({
      type: 'switch_section',
      section: 'locks',
    });
    expect(cycleTaskManagerSection('locks', false)).toBe('processes');

    // Ctrl+L opens Locks even while editing search; Ctrl+F focuses search
    expect(
      resolveTaskManagerShortcut({ key: 'l', ctrlKey: true, isEditingInput: true }, baseCtx),
    ).toEqual({
      type: 'switch_section',
      section: 'locks',
    });
    expect(resolveTaskManagerShortcut({ key: 'f', ctrlKey: true }, baseCtx)).toEqual({
      type: 'focus_search',
    });

    // Esc cascade: close popover -> clear search -> hide window
    expect(
      resolveTaskManagerShortcut(
        { key: 'Escape' },
        { activeSection: 'processes', searchQuery: 'chrome', hasOpenPopover: true },
      ),
    ).toEqual({ type: 'close_popover' });
    expect(
      resolveTaskManagerShortcut(
        { key: 'Escape' },
        { activeSection: 'processes', searchQuery: 'chrome', hasOpenPopover: false },
      ),
    ).toEqual({ type: 'clear_search' });
    expect(resolveTaskManagerShortcut({ key: 'Escape' }, baseCtx)).toEqual({
      type: 'hide_window',
    });
  });

  it('reduces PendingHandoff payloads cleanly (OpenTaskManagerSection, FocusProcess, InspectLock)', () => {
    const start = {
      section: 'processes' as const,
      subsystem: 'cpu' as const,
      searchQuery: 'chrome',
      highlightedPid: null,
      lockTargetInput: '',
    };

    const perf = reduceTaskManagerHandoff(start, {
      kind: 'open_task_manager_section',
      section: 'performance',
      subsystem: 'gpu',
    });
    expect(perf.section).toBe('performance');
    expect(perf.subsystem).toBe('gpu');

    const focused = reduceTaskManagerHandoff(perf, {
      kind: 'focus_process',
      pid: 14820,
    });
    expect(focused.section).toBe('processes');
    expect(focused.highlightedPid).toBe(14820);
    expect(focused.searchQuery).toBe('');

    const lockPort = reduceTaskManagerHandoff(focused, {
      kind: 'inspect_lock',
      target: { targetKind: 'port', value: 3000 },
    });
    expect(lockPort.section).toBe('locks');
    expect(lockPort.lockTargetInput).toBe(':3000');

    const lockPath = reduceTaskManagerHandoff(focused, {
      kind: 'inspect_lock',
      target: { targetKind: 'path', value: 'C:\\Work\\demo.mp4' },
    });
    expect(lockPath.section).toBe('locks');
    expect(lockPath.lockTargetInput).toBe('C:\\Work\\demo.mp4');
  });

  it('maps Helper status snapshots into honest Russian UX copy without emoji', () => {
    const emojiRe = /\p{Extended_Pictographic}/u;

    const nonAdmin = deriveHelperViewModel(createMockHelperStatus('non_admin'));
    expect(nonAdmin.roleLabel).toBe('Обычный');
    expect(nonAdmin.roleTone).toBe('user');
    expect(nonAdmin.elevatedReady).toBe(false);
    expect(nonAdmin.showRegisterButton).toBe(true);
    expect(nonAdmin.showRunOnceButton).toBe(true);
    expect(nonAdmin.sidebarTitle).not.toMatch(emojiRe);

    const adminSched = deriveHelperViewModel(createMockHelperStatus('admin_scheduled'));
    expect(adminSched.roleLabel).toBe('Админ');
    expect(adminSched.roleTone).toBe('admin');
    expect(adminSched.elevatedReady).toBe(true);
    expect(adminSched.showUnregisterButton).toBe(true);

    const adminOnce = deriveHelperViewModel(createMockHelperStatus('admin_once'));
    expect(adminOnce.roleLabel).toBe('Админ');
    expect(adminOnce.elevatedReady).toBe(true);
    expect(adminOnce.showRegisterButton).toBe(true);

    const mismatch = deriveHelperViewModel(createMockHelperStatus('version_mismatch'));
    expect(mismatch.roleLabel).toBe('Обновить');
    expect(mismatch.roleTone).toBe('warn');
    expect(mismatch.elevatedReady).toBe(false);
    expect(mismatch.showRefreshVersionButton).toBe(true);
    expect(mismatch.bannerText).toContain('3.3.1');
    expect(mismatch.bannerText).toContain('3.3.2');
  });

  it('formats telemetry strip honestly with "—" for unavailable/elevated-only metrics', () => {
    expect(formatTempHonest(null)).toBe('—');
    expect(formatTempHonest(0)).toBe('—');
    expect(formatTempHonest(54.4)).toBe('54°C');
    expect(formatDiskThroughput(34_600_000, 13_900_000)).toBe('46.3 МБ/с');
    expect(formatNetworkSpeedRu(1_450_000, 180_000, true)).toBe('13.0 Мбит/с');
    expect(formatNetworkSpeedRu(1_450_000, 180_000, false)).toBe('—');
    expect(formatRamPairRu(18.4, 64)).toBe('18.4 / 64 ГБ');
    expect(formatUptimeRu(24_138)).toBe('06:42:18');
    expect(formatUptimeRu(90_061)).toBe('1д 01:01:01');

    const nonAdminSnap = createMockUnifiedTelemetry(false);
    const nonAdminCells = buildTelemetryStripCells(nonAdminSnap, false);
    expect(nonAdminCells).toHaveLength(5);
    expect(nonAdminCells[0].value).toContain('—'); // CPU temp honestly unavailable
    expect(nonAdminCells[3].value).toContain('—'); // NVMe temp honestly unavailable without Helper

    const adminSnap = createMockUnifiedTelemetry(true);
    const adminCells = buildTelemetryStripCells(adminSnap, true);
    expect(adminCells[3].value).toContain('41°C');

    // Process filter matches name and secondary PIDs
    expect(filterTopProcesses(adminSnap.topProcesses, 'chrome')).toHaveLength(1);
    expect(filterTopProcesses(adminSnap.topProcesses, '8501')).toHaveLength(1);
    expect(filterTopProcesses(adminSnap.topProcesses, 'does-not-exist')).toHaveLength(0);
  });

  it('renders Architectural Obsidian TaskManagerView with 8 resize handles, 5-metric strip, honest fallbacks, and zero emoji', () => {
    const html = renderToStaticMarkup(React.createElement(TaskManagerView));
    // 8 custom resize handles around frameless window
    const resizeHandles = html.match(/class="shell-resize-handle"/g) ?? [];
    expect(resizeHandles).toHaveLength(8);
    // Flat 5-metric telemetry strip
    const stripCells = html.match(/class="tm-tel-cell /g) ?? [];
    expect(stripCells).toHaveLength(5);
    // Role pill and section navigation present in clean Russian
    expect(html).toContain('Диспетчер задач');
    expect(html).toContain('Обычный');
    expect(html).toContain('Процессы');
    expect(html).toContain('Производительность');
    expect(html).toContain('Автозагрузка');
    expect(html).toContain('Блокировки');
    expect(html).toContain('Штатный Диспетчер Windows');
    // Honest "—" fallback for unavailable sensors in non-admin state
    expect(html).toContain('—');
    // Never reference WinRing0 anywhere in UI markup
    expect(html.toLowerCase()).not.toContain('winring0');
    // Zero emoji in rendered markup
    expect(/[\u{1F300}-\u{1FAFF}\u{2600}-\u{27BF}]/u.test(html)).toBe(false);
    // Story 3.2 controls rendered cleanly
    expect(html).toContain('Заморозка списка');
    expect(html).toContain('Перезапустить Проводник Windows');
    expect(html).toContain('Группы');
    expect(html).toContain('Плоский');
    expect(html).toContain('Не отвечает');
    expect(html).toContain('Снять');
  });
});

describe('Story 3.2 — Processes workspace groups, CLI ungrouping, :port search, Freeze, Esc cascade & 300+ perf', () => {
  it('groups multi-process apps while keeping CLI/script interpreters ungrouped and classifying Critical OS processes', () => {
    expect(isUngroupedCliProcess('pwsh.exe')).toBe(true);
    expect(isUngroupedCliProcess('python.exe')).toBe(true);
    expect(isUngroupedCliProcess('node.exe')).toBe(true);
    expect(isUngroupedCliProcess('chrome.exe')).toBe(false);
    expect(isUngroupedCliProcess('Code.exe')).toBe(false);

    for (const crit of [
      'System',
      'csrss.exe',
      'lsass.exe',
      'wininit.exe',
      'smss.exe',
      'services.exe',
      'winlogon.exe',
      'dwm.exe',
    ]) {
      expect(isCriticalOsProcess(crit)).toBe(true);
    }
    expect(isCriticalOsProcess('chrome.exe')).toBe(false);
    expect(normalizeProcessesViewMode('FLAT')).toBe('flat');
    expect(normalizeProcessesViewMode('unknown')).toBe('grouped');

    // Strictly 5 safe priority levels (no Realtime!)
    expect(SAFE_PROCESS_PRIORITIES.map((p) => p.id)).toEqual([
      'idle',
      'below_normal',
      'normal',
      'above_normal',
      'high',
    ]);
    expect(formatPriorityLabelRu('high')).toBe('Высокий');
    expect(formatProcessActionErrorRu('ppl_protected')).toBe('Защищено ядром Windows / античитом');

    const snap = createMockProcessesSnapshot(true, 312);
    expect(snap.processes.length).toBe(312);

    const grouped = buildProcessRows({
      processes: snap.processes,
      viewMode: 'grouped',
      filterChip: 'all',
      searchQuery: '',
      sortBy: 'cpu',
      sortDir: 'desc',
      expandedGroups: new Set(),
      backgroundCollapsed: false,
    });

    // Chrome (14) collapsed into a single group summing CPU/RAM/GPU/VRAM/Disk/Net
    const chromeGroup = grouped.rows.find(
      (r) => r.kind === 'group' && r.rawName.toLowerCase() === 'chrome.exe',
    );
    expect(chromeGroup?.kind).toBe('group');
    if (chromeGroup?.kind === 'group') {
      expect(chromeGroup.count).toBe(14);
      expect(chromeGroup.pids).toHaveLength(14);
      expect(chromeGroup.vramBytes).toBeGreaterThan(0);
      expect(chromeGroup.netBytesPerSec).toBeGreaterThan(0);
    }

    // Single-instance apps render without redundant group chevron
    const premiereRow = grouped.rows.find(
      (r) => r.kind === 'process' && r.entry.pid === 14820,
    );
    expect(premiereRow?.kind).toBe('process');

    // CLI interpreters stay ungrouped individual rows (2× node, 2× pwsh, 2× python)
    const nodeRows = grouped.rows.filter(
      (r) => r.kind === 'process' && r.entry.rawName === 'node.exe',
    );
    const pwshRows = grouped.rows.filter(
      (r) => r.kind === 'process' && r.entry.rawName === 'pwsh.exe',
    );
    const pyRows = grouped.rows.filter(
      (r) => r.kind === 'process' && r.entry.rawName === 'python.exe',
    );
    expect(nodeRows).toHaveLength(2);
    expect(pwshRows).toHaveLength(2);
    expect(pyRows).toHaveLength(2);

    // Chip counters match games, apps, background, system, hung & GPU subsets accurately
    expect(grouped.chipCounts.games).toBeGreaterThanOrEqual(1);
    expect(grouped.chipCounts.system).toBeGreaterThanOrEqual(1);
    expect(grouped.chipCounts.hung).toBe(1);
    expect(grouped.chipCounts.gpu).toBeGreaterThanOrEqual(4);
    expect(
      grouped.chipCounts.games +
        grouped.chipCounts.apps +
        grouped.chipCounts.background +
        grouped.chipCounts.system,
    ).toBe(grouped.chipCounts.all);
  });

  it('filters 300+ rows by :port, PID, title, and path in <= 16 ms and auto-expands matching group children', () => {
    const snap = createMockProcessesSnapshot(true, 350);

    // :3000 matches node.exe listening on TCP :3000
    const t0 = performance.now();
    const portRes = buildProcessRows({
      processes: snap.processes,
      viewMode: 'grouped',
      filterChip: 'all',
      searchQuery: ':3000',
      sortBy: 'cpu',
      sortDir: 'desc',
      expandedGroups: new Set(),
      backgroundCollapsed: true, // search must surface background matches even when collapsed
    });
    const elapsedMs = performance.now() - t0;
    expect(elapsedMs).toBeLessThanOrEqual(16);
    expect(
      portRes.rows.some((r) => r.kind === 'process' && r.entry.pid === 16010),
    ).toBe(true);

    // Searching a child PID inside collapsed Chrome group auto-expands Chrome group
    const childPid = 8412 + 22;
    const childRes = buildProcessRows({
      processes: snap.processes,
      viewMode: 'grouped',
      filterChip: 'all',
      searchQuery: String(childPid),
      sortBy: 'cpu',
      sortDir: 'desc',
      expandedGroups: new Set(),
      backgroundCollapsed: false,
    });
    const chromeGrp = childRes.rows.find(
      (r) => r.kind === 'group' && r.rawName === 'chrome.exe',
    );
    expect(chromeGrp?.kind === 'group' && chromeGrp.expanded).toBe(true);
    expect(
      childRes.rows.some((r) => r.kind === 'process' && r.isChild && r.entry.pid === childPid),
    ).toBe(true);

    // Virtualization windowing over 350 flat rows renders only a tiny visible slice
    const flatRes = buildProcessRows({
      processes: snap.processes,
      viewMode: 'flat',
      filterChip: 'all',
      searchQuery: '',
      sortBy: 'ram',
      sortDir: 'desc',
      expandedGroups: new Set(),
      backgroundCollapsed: false,
    });
    expect(flatRes.rows).toHaveLength(350);
    const vr = computeVirtualListRange({
      totalCount: flatRes.rows.length,
      scrollTop: 720,
      viewportHeight: 432,
      rowHeight: 36,
      overscan: 6,
    });
    expect(vr.endIndex - vr.startIndex).toBeLessThanOrEqual(26);
    expect(vr.topSpacerPx + (vr.endIndex - vr.startIndex) * 36 + vr.bottomSpacerPx).toBe(
      vr.totalHeightPx,
    );
  });

  it('reconciles Space Freeze rows in place without shifting order and marks exited PIDs cleanly', () => {
    const snap = createMockProcessesSnapshot(true, 40);
    const built = buildProcessRows({
      processes: snap.processes,
      viewMode: 'flat',
      filterChip: 'all',
      searchQuery: '',
      sortBy: 'cpu',
      sortDir: 'desc',
      expandedGroups: new Set(),
      backgroundCollapsed: false,
    });
    const originalIds = built.rows.map((r) => r.id);

    // Next tick: boost a lower-ranked process CPU to 99% and remove PID 14820
    const nextProcs = snap.processes
      .filter((p) => p.pid !== 14820)
      .map((p) => (p.pid === 5510 ? { ...p, cpuPct: 99.0 } : p));

    const frozen = reconcileFrozenProcessRows(built.rows, nextProcs);
    // Exact order & length preserved (zero row jump!)
    expect(frozen.map((r) => r.id)).toEqual(originalIds);

    const exitedRow = frozen.find((r) => r.kind === 'process' && r.entry.pid === 14820);
    expect(exitedRow?.kind === 'process' && exitedRow.exited).toBe(true);

    const updatedRow = frozen.find((r) => r.kind === 'process' && r.entry.pid === 5510);
    expect(updatedRow?.kind === 'process' && updatedRow.entry.cpuPct).toBe(99.0);
  });

  it('resolves focus_process handoff targets and full cascading Esc / Processes shortcuts', () => {
    const snap = createMockProcessesSnapshot(false, 60);
    // Child PID inside Chrome group resolves to apps + expand grp:chrome.exe
    const chromeChild = resolveProcessTargetForFocus(8412 + 11, snap.processes, 'grouped');
    expect(chromeChild).toEqual({
      found: true,
      category: 'apps',
      expandGroupKey: 'grp:chrome.exe',
      rowId: `proc:${8412 + 11}`,
    });

    // Background CLI process resolves to background + no group expansion needed
    const bgNode = resolveProcessTargetForFocus(16010, snap.processes, 'grouped');
    expect(bgNode).toEqual({
      found: true,
      category: 'background',
      expandGroupKey: null,
      rowId: 'proc:16010',
    });

    // Unknown PID reports found: false cleanly
    expect(resolveProcessTargetForFocus(999_999, snap.processes, 'grouped').found).toBe(false);

    // Exact cascading Esc order: modal -> context menu -> popover -> search -> Details -> hide
    expect(
      resolveTaskManagerShortcut(
        { key: 'Escape' },
        {
          activeSection: 'processes',
          searchQuery: 'chrome',
          hasOpenPopover: true,
          hasOpenModal: true,
          hasOpenContextMenu: true,
          hasOpenDetails: true,
        },
      ),
    ).toEqual({ type: 'close_modal' });
    expect(
      resolveTaskManagerShortcut(
        { key: 'Escape' },
        {
          activeSection: 'processes',
          searchQuery: 'chrome',
          hasOpenPopover: true,
          hasOpenModal: false,
          hasOpenContextMenu: true,
          hasOpenDetails: true,
        },
      ),
    ).toEqual({ type: 'close_context_menu' });
    expect(
      resolveTaskManagerShortcut(
        { key: 'Escape' },
        {
          activeSection: 'processes',
          searchQuery: '',
          hasOpenPopover: false,
          hasOpenModal: false,
          hasOpenContextMenu: false,
          hasOpenDetails: true,
        },
      ),
    ).toEqual({ type: 'close_details' });

    // Modified Escape combos (especially Ctrl+Shift+Esc) MUST NOT match plain Escape actions
    for (const modEvt of [
      { key: 'Escape', ctrlKey: true, shiftKey: true },
      { key: 'Escape', ctrlKey: true },
      { key: 'Escape', shiftKey: true },
      { key: 'Escape', altKey: true },
      { key: 'Escape', metaKey: true },
    ]) {
      expect(
        resolveTaskManagerShortcut(modEvt, {
          activeSection: 'processes',
          searchQuery: '',
          hasOpenPopover: false,
          hasOpenModal: false,
          hasOpenContextMenu: false,
          hasOpenDetails: false,
        }),
      ).toBeNull();
    }

    // Space Freeze, Del, Shift+Del, arrows, and type-anywhere on Processes
    const procCtx = {
      activeSection: 'processes' as const,
      searchQuery: '',
      hasOpenPopover: false,
    };
    expect(resolveTaskManagerShortcut({ key: ' ' }, procCtx)).toEqual({ type: 'toggle_freeze' });
    expect(resolveTaskManagerShortcut({ key: ' ', isInteractiveWidget: true }, procCtx)).toBeNull();
    expect(resolveTaskManagerShortcut({ key: 'Enter' }, procCtx)).toEqual({ type: 'open_details' });
    expect(
      resolveTaskManagerShortcut({ key: 'Enter', isInteractiveWidget: true }, procCtx),
    ).toBeNull();
    // 1-3 still switch sections cleanly even when a sidebar button/tab is focused,
    // while typing digits inside search input (isEditingInput: true) never switches tabs
    expect(resolveTaskManagerShortcut({ key: '3', isInteractiveWidget: true }, procCtx)).toEqual({
      type: 'switch_section',
      section: 'startup',
    });
    expect(resolveTaskManagerShortcut({ key: '3', isEditingInput: true }, procCtx)).toBeNull();
    expect(resolveTaskManagerShortcut({ key: 'Delete' }, procCtx)).toEqual({ type: 'soft_kill' });
    expect(resolveTaskManagerShortcut({ key: 'Delete', shiftKey: true }, procCtx)).toEqual({
      type: 'kill_tree',
    });
    expect(resolveTaskManagerShortcut({ key: '/' }, procCtx)).toEqual({ type: 'focus_search' });
    expect(resolveTaskManagerShortcut({ key: ':' }, procCtx)).toEqual({
      type: 'type_to_search',
      char: ':',
    });
    expect(resolveTaskManagerShortcut({ key: 'c' }, procCtx)).toEqual({
      type: 'type_to_search',
      char: 'c',
    });
    expect(resolveTaskManagerShortcut({ key: 'ArrowRight' }, procCtx)).toEqual({
      type: 'expand_group',
    });
    expect(resolveTaskManagerShortcut({ key: 'ArrowLeft' }, procCtx)).toEqual({
      type: 'collapse_group',
    });

    // Honest non-admin ETW network formatting & memory/ports formatting
    expect(formatProcessNetRu(null)).toBe('—');
    expect(formatProcessNetRu(850_000)).toBe('6.8 Мбит/с');
    expect(formatMemoryMbRu(512 * 1024 * 1024)).toBe('512 МБ');
    expect(formatMemoryMbRu(2.5 * 1024 * 1024 * 1024)).toBe('2.5 ГБ');
    expect(formatPortsSummary([{ protocol: 'TCP', localPort: 3000, state: 'LISTEN' }])).toBe(
      'TCP :3000',
    );
    expect(formatPortsSummary([])).toBe('—');
  });
});

describe('Story 3.3 — Performance workspace, 60s crosshair charts, multi-GPU & 3-tier Sensor Layer', () => {
  it('shows primary dGPU % + VRAM + temp in the flat 5-metric strip and selects dGPU before iGPU', () => {
    const tel = createMockUnifiedTelemetry(true, 'tier2_hwinfo');
    expect(tel.gpus && tel.gpus.length).toBeGreaterThanOrEqual(2);
    expect(selectPrimaryGpuIndex(tel.gpus)).toBe(0);
    // Even if iGPU appears first, selectPrimaryGpuIndex chooses the discrete GPU
    const reversed = [...(tel.gpus ?? [])].reverse();
    expect(selectPrimaryGpuIndex(reversed)).toBe(reversed.length - 1);

    const cells = buildTelemetryStripCells(tel, true);
    expect(cells).toHaveLength(5);
    // GPU cell includes load %, VRAM pair, and temperature
    expect(cells[2].value).toContain('%');
    expect(cells[2].value).toContain('ГБ');
    expect(cells[2].value).toContain('°C');
    // CPU cell reflects real Tier 2 HWiNFO temp when present
    expect(cells[0].value).toContain('°C');
    // Disk cell shows NVMe temp when elevated
    expect(cells[3].value).toContain('41°C');
  });

  it('builds 1-sample and 60-sample crosshair chart series with zero NaN and clamped tooltips', () => {
    const hist = createMockPerformanceHistory(true, 'tier2_hwinfo', 60);
    const single = [hist[hist.length - 1]];

    for (const sub of ['cpu', 'ram', 'gpu', 'disk', 'net'] as const) {
      const s60 = buildPerformanceChartSeries({ history: hist, subsystem: sub, gpuIndex: 0 });
      expect(s60.points).toHaveLength(60);
      expect(s60.linePath).not.toContain('NaN');
      expect(s60.areaPath).not.toContain('NaN');
      if (s60.secondaryLinePath) {
        expect(s60.secondaryLinePath).not.toContain('NaN');
      }

      // Single sample stays valid and renders flat line without NaN
      const s1 = buildPerformanceChartSeries({ history: single, subsystem: sub, gpuIndex: 0 });
      expect(s1.points).toHaveLength(1);
      expect(s1.linePath).not.toContain('NaN');
      expect(s1.areaPath).not.toContain('NaN');

      // Crosshair at far left (0.0), middle (0.5), and far right (1.0) clamps strictly within bounds
      for (const rel of [0, 0.5, 1]) {
        const hit = resolveChartCrosshair(s60, rel, 640, 168);
        expect(hit).not.toBeNull();
        expect(hit!.tooltipLeftPx).toBeGreaterThanOrEqual(8);
        expect(hit!.tooltipLeftPx).toBeLessThanOrEqual(640 - 168 - 8);
      }
    }

    // Empty history stays safe
    const empty = buildPerformanceChartSeries({ history: [], subsystem: 'cpu' });
    expect(empty.points).toHaveLength(0);
    expect(resolveChartCrosshair(empty, 0.5, 600)).toBeNull();

    // Disk & Net include dual secondary series
    const diskSeries = buildPerformanceChartSeries({ history: hist, subsystem: 'disk' });
    expect(diskSeries.secondaryLabel).toBe('Запись');
    expect(diskSeries.secondaryLinePath).toBeTruthy();

    const netSeries = buildPerformanceChartSeries({ history: hist, subsystem: 'net' });
    expect(netSeries.secondaryLabel).toBe('Отдача');
    expect(netSeries.secondaryLinePath).toBeTruthy();
  });

  it('computes grouped Top-3 consumers per subsystem while keeping CLI tools ungrouped', () => {
    const tel = createMockUnifiedTelemetry(true, 'tier2_hwinfo');
    const procs = createMockProcessesSnapshot(true, 180).processes;

    const cpuTop = buildTopConsumersForSubsystem('cpu', tel, procs, 3);
    expect(cpuTop).toHaveLength(3);
    expect(cpuTop[0].pid).toBeGreaterThan(0);

    const ramTop = buildTopConsumersForSubsystem('ram', tel, procs, 3);
    expect(ramTop).toHaveLength(3);
    // Chrome processes are grouped together with count > 1
    const chromeGroup = ramTop.find((c) => c.name.toLowerCase().includes('chrome'));
    expect(chromeGroup?.count).toBeGreaterThan(1);

    // CLI node.exe processes remain ungrouped (count === 1)
    const cliOnly = procs.filter((p) => p.rawName.toLowerCase() === 'node.exe');
    const cliTop = buildTopConsumersForSubsystem('cpu', tel, cliOnly, 3);
    expect(cliTop.length).toBeGreaterThanOrEqual(2);
    expect(cliTop.every((c) => c.count === 1)).toBe(true);

    const gpuTop = buildTopConsumersForSubsystem('gpu', tel, procs, 3);
    expect(gpuTop.length).toBeGreaterThan(0);
    const diskTop = buildTopConsumersForSubsystem('disk', tel, procs, 3);
    expect(diskTop.length).toBeGreaterThan(0);
    const netTop = buildTopConsumersForSubsystem('net', tel, procs, 3);
    expect(netTop.length).toBeGreaterThan(0);
  });

  it('formats RU telemetry units and derives honest 3-tier sensor summaries', () => {
    expect(normalizeSensorTierMode('TIER3')).toBe('tier3');
    expect(normalizeSensorTierMode('invalid')).toBe('tier2');
    expect(formatLinkSpeedRu(2_500_000_000)).toBe('2.5 Гбит/с');
    expect(formatLinkSpeedRu(100_000_000)).toBe('100 Мбит/с');
    expect(formatLinkSpeedRu(null)).toBe('—');
    expect(formatBytesTotalRu(0)).toBe('0 Б');
    expect(formatBytesTotalRu(1_536 * 1024 * 1024)).toBe('1.50 ГБ');
    expect(formatFanRpmRu(1120)).toBe('1 120 об/мин');
    expect(formatFanRpmRu(null)).toBe('—');
    expect(formatWattsRu(142.4)).toBe('142 Вт');
    expect(formatWattsRu(null)).toBe('—');
    expect(formatClockMhzRu(2580)).toBe('2 580 МГц');
    expect(formatClockMhzRu(null)).toBe('—');

    const sTier1 = deriveSensorTierSummary(createMockSensorLayer(false, 'tier1'), 'tier1', false);
    expect(sTier1.badgeLabel).toBe('Штатные (Уровень 1)');
    expect(sTier1.showCpuSourceLink).toBe(true);

    const sTier2Absent = deriveSensorTierSummary(
      createMockSensorLayer(false, 'tier2_absent'),
      'tier2',
      false,
    );
    expect(sTier2Absent.showCpuSourceLink).toBe(true);
    expect(sTier2Absent.showUninstallPawnIo).toBe(false);

    const sTier2Hwinfo = deriveSensorTierSummary(
      createMockSensorLayer(true, 'tier2_hwinfo'),
      'tier2',
      true,
    );
    expect(sTier2Hwinfo.badgeLabel).toContain('HWiNFO');
    expect(sTier2Hwinfo.showCpuSourceLink).toBe(false);

    const sTier3 = deriveSensorTierSummary(
      createMockSensorLayer(true, 'tier3_pawnio'),
      'tier3',
      true,
    );
    expect(sTier3.badgeLabel).toContain('PawnIO');
    expect(sTier3.showUninstallPawnIo).toBe(true);
    expect(sTier3.showRebootRequired).toBe(false);

    const sTier3Reboot = deriveSensorTierSummary(
      createMockSensorLayer(true, 'tier3_reboot'),
      'tier3',
      true,
    );
    expect(sTier3Reboot.showRebootRequired).toBe(true);
    expect(sTier3Reboot.showUninstallPawnIo).toBe(true);
  });

  it('SSR renders PerformanceWorkspace (all subsystems) & Tier3OptInModal with zero WinRing0 and zero emoji', () => {
    const hist = createMockPerformanceHistory(true, 'tier2_hwinfo', 60);
    const tel = hist[hist.length - 1];
    const procs = createMockProcessesSnapshot(true, 120).processes;
    const noop = () => {};

    const cpuHtml = renderToStaticMarkup(
      React.createElement(PerformanceWorkspace, {
        subsystem: 'cpu',
        onSelectSubsystem: noop,
        pollIntervalMs: 1000,
        onChangePollInterval: noop,
        telemetry: tel,
        history: hist,
        processes: procs,
        elevatedReady: true,
        windowVisible: true,
        sensorTierSetting: 'tier2',
        sensorBusy: false,
        tier3ModalOpen: false,
        tier3Error: null,
        onOpenTier3Modal: noop,
        onCloseTier3Modal: noop,
        onSelectSensorTier: noop,
        onConfirmInstallTier3: noop,
        onUninstallTier3: noop,
        onResetNetworkSession: noop,
        onFocusProcess: noop,
        onOpenHelperPanel: noop,
      }),
    );
    expect(cpuHtml).toContain('data-testid="cpu-core-grid"');
    expect(cpuHtml).toContain('Слой датчиков');
    expect(cpuHtml).toContain('Штатные');
    expect(cpuHtml).toContain('Расширенные');
    expect(cpuHtml).toContain('Полные');
    expect(cpuHtml.toLowerCase()).not.toContain('winring0');
    expect(cpuHtml).not.toMatch(/\p{Extended_Pictographic}/u);

    const gpuHtml = renderToStaticMarkup(
      React.createElement(PerformanceWorkspace, {
        subsystem: 'gpu',
        onSelectSubsystem: noop,
        pollIntervalMs: 1000,
        onChangePollInterval: noop,
        telemetry: tel,
        history: hist,
        processes: procs,
        elevatedReady: true,
        windowVisible: true,
        sensorTierSetting: 'tier2',
        sensorBusy: false,
        tier3ModalOpen: false,
        tier3Error: null,
        onOpenTier3Modal: noop,
        onCloseTier3Modal: noop,
        onSelectSensorTier: noop,
        onConfirmInstallTier3: noop,
        onUninstallTier3: noop,
        onResetNetworkSession: noop,
        onFocusProcess: noop,
        onOpenHelperPanel: noop,
      }),
    );
    expect(gpuHtml).toContain('data-testid="multi-gpu-selector"');
    expect(gpuHtml).toContain('RTX 4080');
    expect(gpuHtml).toContain('Radeon Graphics');

    const netHtml = renderToStaticMarkup(
      React.createElement(PerformanceWorkspace, {
        subsystem: 'net',
        onSelectSubsystem: noop,
        pollIntervalMs: 1000,
        onChangePollInterval: noop,
        telemetry: tel,
        history: hist,
        processes: procs,
        elevatedReady: true,
        windowVisible: true,
        sensorTierSetting: 'tier2',
        sensorBusy: false,
        tier3ModalOpen: false,
        tier3Error: null,
        onOpenTier3Modal: noop,
        onCloseTier3Modal: noop,
        onSelectSensorTier: noop,
        onConfirmInstallTier3: noop,
        onUninstallTier3: noop,
        onResetNetworkSession: noop,
        onFocusProcess: noop,
        onOpenHelperPanel: noop,
      }),
    );
    expect(netHtml).toContain('Сбросить счётчик');
    expect(netHtml).toContain('2.5 Гбит/с');

    const modalHtml = renderToStaticMarkup(
      React.createElement(Tier3OptInModal, {
        open: true,
        elevatedReady: true,
        busy: false,
        errorMessage: null,
        onCancel: noop,
        onConfirmInstall: noop,
      }),
    );
    expect(modalHtml).toContain('role="alertdialog"');
    expect(modalHtml).toContain('FACEIT Anti-Cheat');
    expect(modalHtml).toContain('Riot Vanguard');
    expect(modalHtml).toContain('Easy Anti-Cheat (EAC)');
    expect(modalHtml).toContain('Отмена');
    expect(modalHtml.toLowerCase()).not.toContain('winring0');
  });

  it('covers review fixes: external PawnIO without modules, stale >65s filtering, sub-0.5GB VRAM, disk/net empty fallback, primary NVML tile & scaleX RAM bar', () => {
    // 1. External PawnIO active without PrismBar verified modules must NOT report active Tier 3 or hide CPU CTA
    const extPawnIoSensors = {
      ...createMockSensorLayer(true, 'tier2_absent'),
      requestedTier: 'tier3' as const,
      activeTier: 'tier1' as const,
      cpuTempC: null,
      tier3Status: {
        installed: true,
        active: true,
        rebootRequired: false,
        moduleLoaded: null,
        detail: 'PawnIO активен, но подписанные модули не установлены в staging',
      },
    };
    const extSummary = deriveSensorTierSummary(extPawnIoSensors, 'tier3', true);
    expect(extSummary.activeTier).not.toBe('tier3');
    expect(extSummary.showCpuSourceLink).toBe(true);

    // 2. Stale >65s samples are excluded so 60s crosshair never displays multi-hour ages
    const now = Date.now();
    const base = createMockUnifiedTelemetry(true, 'tier2_hwinfo');
    const staleAndFresh = [
      { ...base, timestampMs: now - 3_600_000, cpuPct: 90 }, // 1 hour old (must drop)
      { ...base, timestampMs: now - 20_000, cpuPct: 30 },
      { ...base, timestampMs: now - 10_000, cpuPct: 40 },
      { ...base, timestampMs: now, cpuPct: 50 },
    ];
    const filteredSeries = buildPerformanceChartSeries({
      history: staleAndFresh,
      subsystem: 'cpu',
    });
    expect(filteredSeries.points).toHaveLength(3);
    expect(filteredSeries.points.every((p) => p.ageSecs <= 65)).toBe(true);

    // 3. Sub-0.5 GB iGPU VRAM formats with 1 decimal instead of rounding down to "0 ГБ"
    const igpuOnlyTel = {
      ...base,
      gpus: [
        {
          id: 'igpu-0',
          name: 'Intel UHD',
          vendor: 'Intel',
          isDiscrete: false,
          luidHigh: 0,
          luidLow: 1,
          utilizationPct: 8,
          tempC: null,
          vramUsedGb: 0.1,
          vramTotalGb: 0.4,
          vramPct: 25,
          sharedVramUsedGb: 0.5,
          sharedVramTotalGb: 16,
          powerW: null,
          clockMhz: null,
          encodePct: 0,
          decodePct: 0,
        },
      ],
    };
    const igpuCells = buildTelemetryStripCells(igpuOnlyTel, true);
    expect(igpuCells[2].value).toContain('0.1/0.4 ГБ');
    expect(igpuCells[2].value).not.toContain('/0 ГБ');

    // 4. Empty processes list returns [] for disk and net instead of falling back to topCpuProcesses
    expect(buildTopConsumersForSubsystem('disk', base, [], 3)).toEqual([]);
    expect(buildTopConsumersForSubsystem('net', base, [], 3)).toEqual([]);
    expect(buildTopConsumersForSubsystem('cpu', base, [], 3).length).toBeGreaterThan(0);

    // 5. RAM bar uses GPU-composited scaleX transform (not layout width), and NVML tile stays bound to primary dGPU
    const ramHtml = renderToStaticMarkup(
      React.createElement(PerformanceWorkspace, {
        subsystem: 'ram',
        onSelectSubsystem: () => {},
        pollIntervalMs: 1000,
        onChangePollInterval: () => {},
        telemetry: base,
        history: [base],
        processes: [],
        elevatedReady: true,
        windowVisible: true,
        sensorTierSetting: 'tier2',
        sensorBusy: false,
        tier3ModalOpen: false,
        tier3Error: null,
        onOpenTier3Modal: () => {},
        onCloseTier3Modal: () => {},
        onSelectSensorTier: () => {},
        onConfirmInstallTier3: () => {},
        onUninstallTier3: () => {},
        onResetNetworkSession: () => {},
        onFocusProcess: () => {},
        onOpenHelperPanel: () => {},
      }),
    );
    expect(ramHtml).toContain('transform:scaleX(');
    expect(ramHtml).toContain('ГП Ядро (NVML)');
    expect(ramHtml).toContain('52°C');
  });
});

describe('Story 3.4 — Lock & Port Inspector parser, status model, shortcuts, SSR & Explorer wiring', () => {
  const EMOJI_RE = /\p{Extended_Pictographic}/u;

  it('parses file paths, folder paths, and TCP/UDP :port syntaxes while rejecting invalid ports', () => {
    expect(parseLockTargetInput(':3000')).toEqual({
      ok: true,
      target: { targetKind: 'port', value: 3000 },
      displayLabel: ':3000',
    });
    expect(parseLockTargetInput('localhost:5173')).toEqual({
      ok: true,
      target: { targetKind: 'port', value: 5173 },
      displayLabel: ':5173',
    });
    expect(parseLockTargetInput('127.0.0.1:8080')).toEqual({
      ok: true,
      target: { targetKind: 'port', value: 8080 },
      displayLabel: ':8080',
    });
    expect(parseLockTargetInput('[::1]:3000')).toEqual({
      ok: true,
      target: { targetKind: 'port', value: 3000 },
      displayLabel: ':3000',
    });
    expect(parseLockTargetInput('  "C:/Work/PrismBar/demo.mp4"  ')).toEqual({
      ok: true,
      target: { targetKind: 'path', value: 'C:\\Work\\PrismBar\\demo.mp4' },
      displayLabel: 'C:\\Work\\PrismBar\\demo.mp4',
    });
    expect(parseLockTargetInput('\\\\?\\D:\\Projects\\App\\')).toEqual({
      ok: true,
      target: { targetKind: 'path', value: 'D:\\Projects\\App' },
      displayLabel: 'D:\\Projects\\App',
    });

    for (const bad of [':0', ':65536', ':99999', ':abc', 'localhost:0', '127.0.0.1:70000', '[::1]:0']) {
      const res = parseLockTargetInput(bad);
      expect(res.ok).toBe(false);
      if (!res.ok) {
        expect(res.error).toBe('Укажите корректный номер порта от 1 до 65535');
      }
    }
    expect(parseLockTargetInput('   ').ok).toBe(false);
  });

  it('formats lock kinds, phases, durations, recent targets dedup, and Ctrl+L input focus', () => {
    expect(formatLockKindRu('file_handle')).toBe('Дескриптор файла');
    expect(formatLockKindRu('restart_manager')).toBe('Restart Manager');
    expect(formatLockKindRu('tcp_port')).toBe('TCP-порт');
    expect(formatLockKindRu('udp_port')).toBe('UDP-порт');
    expect(formatScanPhaseRu('handles')).toBe('Сканирование открытых дескрипторов…');
    expect(formatElapsedDurationRu(42)).toBe('42 мс');
    expect(formatElapsedDurationRu(1500)).toBe('1.5 с');
    expect(formatElapsedDurationRu(1450)).toBe('1.4 с');
    expect(formatLockTargetLabel({ targetKind: 'port', value: 3000 })).toBe(':3000');
    expect(formatLockTargetShortLabel({ targetKind: 'path', value: 'D:\\Work\\demo.mp4' })).toBe(
      'demo.mp4',
    );

    // Case-insensitive recent target deduplication & limit
    const recent = mergeRecentLockTargets(
      [
        { targetKind: 'path', value: 'C:\\Work\\Demo.mp4' },
        { targetKind: 'port', value: 3000 },
      ],
      { targetKind: 'path', value: 'c:\\work\\demo.mp4\\' },
      4,
    );
    expect(recent).toHaveLength(2);
    expect(recent[0]).toEqual({ targetKind: 'path', value: 'c:\\work\\demo.mp4' });

    // Ctrl+L switches to locks from other tabs and focuses input when already on locks
    expect(
      resolveTaskManagerShortcut(
        { key: 'l', ctrlKey: true },
        { activeSection: 'processes', searchQuery: '', hasOpenPopover: false },
      ),
    ).toEqual({ type: 'switch_section', section: 'locks' });
    expect(
      resolveTaskManagerShortcut(
        { key: 'l', ctrlKey: true },
        { activeSection: 'locks', searchQuery: '', hasOpenPopover: false },
      ),
    ).toEqual({ type: 'focus_lock_input' });
  });

  it('derives accurate Russian status messages across found, free, released, timeout, canceled, and non-admin states', () => {
    const freeState = createMockLockScanState('free', true)!;
    expect(
      deriveLockStatusMessage({
        state: freeState,
        scanning: false,
        releasedJustNow: false,
        elevatedReady: true,
      }).title,
    ).toBe('Ресурс никем не занят');

    expect(
      deriveLockStatusMessage({
        state: freeState,
        scanning: false,
        releasedJustNow: true,
        elevatedReady: true,
      }).title,
    ).toBe('Ресурс освобождён — блокировок не осталось');

    const timeoutState = createMockLockScanState('timeout', true)!;
    const timeoutMsg = deriveLockStatusMessage({
      state: timeoutState,
      scanning: false,
      releasedJustNow: false,
      elevatedReady: true,
    });
    expect(timeoutMsg.tone).toBe('timeout');
    expect(timeoutMsg.title).toContain('Лимит 8 с достигнут');

    const canceledMsg = deriveLockStatusMessage({
      state: { ...freeState, canceled: true, phase: 'canceled' },
      scanning: false,
      releasedJustNow: false,
      elevatedReady: true,
    });
    expect(canceledMsg.tone).toBe('canceled');
    expect(canceledMsg.title).toBe('Сканирование отменено');

    const nonAdminState = createMockLockScanState('nonadmin', false)!;
    const nonAdminMsg = deriveLockStatusMessage({
      state: nonAdminState,
      scanning: false,
      releasedJustNow: false,
      elevatedReady: false,
    });
    expect(nonAdminMsg.title).toBe('Ресурс никем не занят');
    expect(nonAdminMsg.subtitle).toContain('текущего пользователя');
  });

  it('renders LockInspectorWorkspace across found, port, free, scanning (scaleX), timeout, and non-admin states with zero emoji', () => {
    const noop = () => {};
    const mkProps = (
      preset: 'found' | 'port' | 'free' | 'scanning' | 'timeout' | 'nonadmin',
      elevatedReady: boolean,
    ) => {
      const scanState = createMockLockScanState(preset, elevatedReady);
      return {
        inputRef: { current: null },
        targetInput: formatLockTargetLabel(scanState?.target),
        onTargetInputChange: noop,
        validationError: null,
        scanState,
        scanning: preset === 'scanning',
        liveElapsedMs: preset === 'scanning' ? 2400 : 0,
        releasedJustNow: false,
        releasingPid: null,
        dragOverActive: false,
        elevatedReady,
        helperBusy: false,
        recentTargets: scanState ? [scanState.target] : [],
        iconMap: {},
        onStartScanFromInput: noop,
        onStartScanForTarget: noop,
        onCancelScan: noop,
        onPickTarget: noop,
        onShowInProcesses: noop,
        onKillAndRelease: noop,
        onEnableAdminPermanent: noop,
        onRunAdminOnce: noop,
        onCopyText: noop,
      };
    };

    const foundHtml = renderToStaticMarkup(
      React.createElement(LockInspectorWorkspace, mkProps('found', true)),
    );
    expect(foundHtml).toContain('Adobe Premiere Pro');
    expect(foundHtml).toContain('Показать в списке');
    expect(foundHtml).toContain('Снять и освободить');
    expect(foundHtml).not.toMatch(EMOJI_RE);

    const portHtml = renderToStaticMarkup(
      React.createElement(LockInspectorWorkspace, mkProps('port', true)),
    );
    expect(portHtml).toContain(':3000');
    expect(portHtml).toContain('TCP-порт');
    expect(portHtml).toContain('LISTEN');

    const freeHtml = renderToStaticMarkup(
      React.createElement(LockInspectorWorkspace, mkProps('free', true)),
    );
    expect(freeHtml).toContain('Ресурс никем не занят');

    const scanningHtml = renderToStaticMarkup(
      React.createElement(LockInspectorWorkspace, mkProps('scanning', true)),
    );
    expect(scanningHtml).toContain('transform:scaleX(');
    expect(scanningHtml).toContain('Отмена');
    expect(scanningHtml).toContain('8.0 с');

    const nonAdminHtml = renderToStaticMarkup(
      React.createElement(LockInspectorWorkspace, mkProps('nonadmin', false)),
    );
    expect(nonAdminHtml).toContain('Включить режим администратора (один раз)');
    expect(nonAdminHtml).toContain('Запустить один раз (UAC)');
    expect(nonAdminHtml).not.toMatch(EMOJI_RE);

    // Explorer context menu includes live «Кто держит файл?» for real paths and omits it for virtual URIs
    const realItems = buildExplorerContextMenuItems({
      targetKind: 'item',
      dirPath: 'D:\\Projects\\PrismBar',
      entries: [
        {
          name: 'demo.mp4',
          path: 'D:\\Projects\\PrismBar\\demo.mp4',
          isDir: false,
          isHidden: false,
          sizeBytes: 1024,
          modifiedMs: 1_764_000_000_000,
          extension: 'mp4',
          category: 'video',
          hasPreview: false,
        },
      ],
      hasClipboardFiles: false,
      dualPane: false,
      isPinnedFolder: false,
      showHidden: false,
      sortBy: 'name',
      sortDir: 'asc',
      viewMode: 'list',
      extras: null,
      extrasLoading: false,
      panel: 'root',
      supportsLockInspector: true,
    });
    expect(realItems.some((it) => it.kind === 'action' && it.id === 'inspect-lock' && it.label === 'Кто держит файл?')).toBe(true);

    const virtualItems = buildExplorerContextMenuItems({
      targetKind: 'item',
      dirPath: VIRTUAL_TRASH_URI,
      entries: [
        {
          name: 'deleted.txt',
          path: `${VIRTUAL_TRASH_URI}/deleted.txt`,
          isDir: false,
          isHidden: false,
          sizeBytes: 128,
          modifiedMs: 1_764_000_000_000,
          extension: 'txt',
          category: 'document',
          hasPreview: false,
        },
      ],
      hasClipboardFiles: false,
      dualPane: false,
      isPinnedFolder: false,
      showHidden: false,
      sortBy: 'name',
      sortDir: 'asc',
      viewMode: 'list',
      extras: null,
      extrasLoading: false,
      panel: 'root',
      supportsLockInspector: true,
    });
    expect(virtualItems.some((it) => it.kind === 'action' && it.id === 'inspect-lock')).toBe(false);

    // Real filesystem/UNC entry paths inside virtual folders (Trash, Recent, Network) must still omit inspect-lock
    for (const virtualDir of [VIRTUAL_TRASH_URI, VIRTUAL_RECENT_URI, VIRTUAL_NETWORK_URI]) {
      const realEntryInVirtualDir = buildExplorerContextMenuItems({
        targetKind: 'item',
        dirPath: virtualDir,
        entries: [
          {
            name: 'demo.mp4',
            path:
              virtualDir === VIRTUAL_NETWORK_URI
                ? '\\\\nas-server\\share\\demo.mp4'
                : 'D:\\Projects\\PrismBar\\demo.mp4',
            isDir: false,
            isHidden: false,
            sizeBytes: 1024,
            modifiedMs: 1_764_000_000_000,
            extension: 'mp4',
            category: 'video',
            hasPreview: false,
          },
        ],
        hasClipboardFiles: false,
        dualPane: false,
        isPinnedFolder: false,
        showHidden: false,
        sortBy: 'name',
        sortDir: 'asc',
        viewMode: 'list',
        extras: null,
        extrasLoading: false,
        panel: 'root',
        supportsLockInspector: true,
      });
      expect(
        realEntryInVirtualDir.some((it) => it.kind === 'action' && it.id === 'inspect-lock'),
      ).toBe(false);
    }
  });
});

describe('Story 3.5 — Startup Manager pure logic, 4 sources, filters, badges & SSR rendering', () => {
  it('computes accurate filter counts, verbatim Russian source labels, and honest impact/delay readouts', () => {
    const snap = createMockStartupSnapshot(true, 'populated');
    expect(STARTUP_FILTER_OPTIONS.map((o) => o.value)).toEqual([
      'all',
      'folder',
      'registry',
      'task',
      'system',
    ]);

    const counts = computeStartupFilterCounts(snap.entries);
    expect(counts.all).toBe(7);
    expect(counts.folder).toBe(3);
    expect(counts.registry).toBe(3);
    expect(counts.task).toBe(1);
    expect(counts.system).toBe(4);
    expect(counts.newCount).toBe(1);
    expect(counts.brokenCount).toBe(2);

    // Verbatim Russian source labels across all 4 sources
    const byId = new Map(snap.entries.map((e) => [e.id, e]));
    expect(formatStartupSourceBadgeRu(byId.get('folder:user:ObsidianSync.lnk')!)).toBe(
      'Папка · Пользователь',
    );
    expect(formatStartupSourceBadgeRu(byId.get('folder:system:OldCapturePlugin.lnk')!)).toBe(
      'Папка · Система',
    );
    expect(formatStartupSourceBadgeRu(byId.get('reg:hkcu:KapsulaHelper')!)).toBe(
      'Реестр · Пользователь',
    );
    expect(formatStartupSourceBadgeRu(byId.get('reg:hklm:SecurityHealth')!)).toBe(
      'Реестр · Система',
    );
    expect(formatStartupSourceBadgeRu(byId.get('reg:hklm32:LegacyAudioPanel')!)).toBe(
      'Реестр · Система',
    );
    expect(formatStartupSourceDetailTitleRu(byId.get('reg:hklm32:LegacyAudioPanel')!)).toContain(
      'WOW6432Node',
    );
    expect(formatStartupSourceBadgeRu(byId.get('task:\\PrismBar\\ElevatedHelper')!)).toBe(
      'Планировщик',
    );

    // Honest impact/delay readout (real task delay vs honest `—`, never fake numbers)
    expect(formatStartupImpactRu(byId.get('task:\\PrismBar\\ElevatedHelper')!)).toBe('Задержка 15 с');
    expect(formatStartupImpactRu(byId.get('reg:hkcu:KapsulaHelper')!)).toBe('—');
  });

  it('filters by SegmentedControl tab and search query, sorting New and Broken entries prominently first', () => {
    const snap = createMockStartupSnapshot(true, 'populated');

    const allSorted = filterAndSortStartupEntries(snap.entries, 'all', '');
    expect(allSorted[0].isNew).toBe(true);
    expect(allSorted[1].isBroken).toBe(true);
    expect(allSorted[2].isBroken).toBe(true);

    const foldersOnly = filterAndSortStartupEntries(snap.entries, 'folder', '');
    expect(foldersOnly.every((e) => e.sourceKind === 'folder')).toBe(true);
    expect(foldersOnly.length).toBe(3);

    const regOnly = filterAndSortStartupEntries(snap.entries, 'registry', '');
    expect(regOnly.every((e) => e.sourceKind === 'registry')).toBe(true);
    expect(regOnly.length).toBe(3);

    const taskOnly = filterAndSortStartupEntries(snap.entries, 'task', '');
    expect(taskOnly.length).toBe(1);
    expect(taskOnly[0].id).toBe('task:\\PrismBar\\ElevatedHelper');

    const sysOnly = filterAndSortStartupEntries(snap.entries, 'system', '');
    expect(sysOnly.every((e) => e.scope === 'system')).toBe(true);
    expect(sysOnly.length).toBe(4);

    // Search matches name, path, args, and Russian source badge
    expect(filterAndSortStartupEntries(snap.entries, 'all', 'wow6432node').length).toBe(1);
    expect(filterAndSortStartupEntries(snap.entries, 'all', '--tray').length).toBe(1);
    expect(filterAndSortStartupEntries(snap.entries, 'all', 'Планировщик').length).toBe(1);
    expect(filterAndSortStartupEntries(snap.entries, 'all', 'nonexistent_xyz_123').length).toBe(0);
  });

  it('validates dropped Startup files strictly (.exe and .lnk only; rejects folders and other extensions)', () => {
    const valid = validateDroppedStartupPaths([
      'C:\\Tools\\MyApp.exe',
      'C:\\Users\\loki2\\Desktop\\Tool.LNK',
    ]);
    expect(valid.validPaths).toEqual([
      'C:\\Tools\\MyApp.exe',
      'C:\\Users\\loki2\\Desktop\\Tool.LNK',
    ]);
    expect(valid.invalidPaths).toEqual([]);
    expect(valid.errorMessage).toBeNull();

    const mixed = validateDroppedStartupPaths([
      'C:\\Tools\\MyApp.exe',
      'C:\\Users\\loki2\\notes.txt',
      'C:\\Folder\\',
    ]);
    expect(mixed.validPaths).toEqual(['C:\\Tools\\MyApp.exe']);
    expect(mixed.invalidPaths.length).toBe(2);
    expect(mixed.errorMessage).toContain('Пропущено');

    const rejected = validateDroppedStartupPaths(['C:\\Docs\\readme.pdf', 'D:\\Games\\']);
    expect(rejected.validPaths).toEqual([]);
    expect(rejected.errorMessage).toBe('Поддерживаются только файлы .exe и ярлыки .lnk');
  });

  it('renders StartupWorkspace across populated, empty, drag-over, context menu, and modals with zero emoji', () => {
    const noop = () => {};
    const noopAsync = async () => true;
    const snap = createMockStartupSnapshot(true, 'populated');

    const populatedHtml = renderToStaticMarkup(
      React.createElement(StartupWorkspace, {
        snapshot: snap,
        loading: false,
        searchQuery: '',
        onClearSearch: noop,
        dragOverActive: false,
        busyEntryIds: new Set<string>(),
        cleaningBroken: false,
        addingProgram: false,
        iconMap: {},
        onRefresh: noop,
        onToggleEntry: noop,
        onEditEntryArgs: noopAsync,
        onDeleteEntry: noopAsync,
        onCleanBrokenEntries: noop,
        onAcknowledgeNew: noop,
        onOpenStartupFolder: noop,
        onOpenEntryLocation: noop,
        onOpenEntrySource: noop,
        onPickProgram: noop,
        onCopyText: noop,
      }),
    );

    expect(populatedHtml).toContain('Папка · Пользователь');
    expect(populatedHtml).toContain('Папка · Система');
    expect(populatedHtml).toContain('Реестр · Пользователь');
    expect(populatedHtml).toContain('Реестр · Система');
    expect(populatedHtml).toContain('Планировщик');
    expect(populatedHtml).toContain('Новая запись');
    expect(populatedHtml).toContain('Битая запись');
    expect(populatedHtml).toContain('Очистить битые (2)');
    expect(populatedHtml).toContain('Открыть папку автозагрузки');
    expect(populatedHtml).toContain('Добавить программу');
    expect(populatedHtml).toContain('Задержка 15 с');
    expect(populatedHtml).toContain('obs-scrim-surface');
    // Zero emoji policy
    expect(populatedHtml).not.toMatch(/[\u{1F300}-\u{1FAFF}]/u);

    const dragHtml = renderToStaticMarkup(
      React.createElement(StartupWorkspace, {
        snapshot: snap,
        loading: false,
        searchQuery: '',
        onClearSearch: noop,
        dragOverActive: true,
        busyEntryIds: new Set<string>(),
        cleaningBroken: false,
        addingProgram: false,
        iconMap: {},
        onRefresh: noop,
        onToggleEntry: noop,
        onEditEntryArgs: noopAsync,
        onDeleteEntry: noopAsync,
        onCleanBrokenEntries: noop,
        onAcknowledgeNew: noop,
        onOpenStartupFolder: noop,
        onOpenEntryLocation: noop,
        onOpenEntrySource: noop,
        onPickProgram: noop,
        onCopyText: noop,
      }),
    );
    expect(dragHtml).toContain('Отпустите файл .exe или ярлык .lnk');

    const ctxAndEditHtml = renderToStaticMarkup(
      React.createElement(StartupWorkspace, {
        snapshot: snap,
        loading: false,
        searchQuery: '',
        onClearSearch: noop,
        dragOverActive: false,
        busyEntryIds: new Set<string>(),
        cleaningBroken: false,
        addingProgram: false,
        iconMap: {},
        previewOverlay: 'edit',
        onRefresh: noop,
        onToggleEntry: noop,
        onEditEntryArgs: noopAsync,
        onDeleteEntry: noopAsync,
        onCleanBrokenEntries: noop,
        onAcknowledgeNew: noop,
        onOpenStartupFolder: noop,
        onOpenEntryLocation: noop,
        onOpenEntrySource: noop,
        onPickProgram: noop,
        onCopyText: noop,
      }),
    );
    expect(ctxAndEditHtml).toContain('Аргументы запуска');
    expect(ctxAndEditHtml).toContain('Итоговая команда');

    const emptyHtml = renderToStaticMarkup(
      React.createElement(StartupWorkspace, {
        snapshot: createMockStartupSnapshot(true, 'empty'),
        loading: false,
        searchQuery: '',
        onClearSearch: noop,
        dragOverActive: false,
        busyEntryIds: new Set<string>(),
        cleaningBroken: false,
        addingProgram: false,
        iconMap: {},
        onRefresh: noop,
        onToggleEntry: noop,
        onEditEntryArgs: noopAsync,
        onDeleteEntry: noopAsync,
        onCleanBrokenEntries: noop,
        onAcknowledgeNew: noop,
        onOpenStartupFolder: noop,
        onOpenEntryLocation: noop,
        onOpenEntrySource: noop,
        onPickProgram: noop,
        onCopyText: noop,
      }),
    );
    expect(emptyHtml).toContain('Записей автозагрузки нет');
  });
});

async function readRepoText(relPath: string): Promise<string> {
  // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
  const fsMod = await import('node:fs');
  return fsMod.readFileSync(new URL(relPath, import.meta.url), 'utf8');
}

describe('Story 3.6 — Epic 3 Obsidian Task Manager & Helper cleanup contracts', () => {
  it('locks vite.config.ts chunking, main.tsx CSS cascade order, and zero .css imports in taskmanager TSX', async () => {
    const viteConfigSrc = await readRepoText('../../vite.config.ts');
    expect(viteConfigSrc).toContain('cssCodeSplit: false');
    expect(viteConfigSrc).toContain("normalized.endsWith('.css')");
    expect(viteConfigSrc).toContain("return 'view-task-manager'");

    const mainSrc = await readRepoText('../main.tsx');
    const order = [
      "import './styles/fonts.css'",
      "import './styles/tokens.css'",
      "import './styles/themes.css'",
      "import './styles/obsidian-explorer.css'",
      "import './styles/task-manager.css'",
    ];
    let prevIdx = -1;
    for (const stmt of order) {
      const idx = mainSrc.indexOf(stmt);
      expect(idx, `src/main.tsx must contain ${stmt}`).toBeGreaterThan(prevIdx);
      prevIdx = idx;
    }

    // @ts-expect-error -- tsconfig omits @types/node; Vitest resolves node:fs at test runtime
    const fsMod = await import('node:fs');
    const tmDir = new URL('../components/taskmanager/', import.meta.url);
    const files: string[] = fsMod
      .readdirSync(tmDir)
      .filter((name: string) => name.endsWith('.tsx'));
    expect(files.length).toBeGreaterThanOrEqual(8);
    for (const file of files) {
      const src = await readRepoText(`../components/taskmanager/${file}`);
      expect(src, `${file} must not import stylesheets directly`).not.toMatch(
        /import\s+['"][^'"]+\.css['"]/,
      );
    }
  });

  it('renders every shared taskManagerIcons.tsx glyph with aria-hidden and custom size/className props', () => {
    const glyphs = [
      { name: 'GenericProcessGlyph', Component: GenericProcessGlyph },
      { name: 'ShieldGlyph', Component: ShieldGlyph },
      { name: 'RefreshGlyph', Component: RefreshGlyph },
      { name: 'FolderGlyph', Component: FolderGlyph },
      { name: 'CopyGlyph', Component: CopyGlyph },
      { name: 'PowerGlyph', Component: PowerGlyph },
    ];

    for (const { name, Component } of glyphs) {
      const defaultHtml = renderToStaticMarkup(React.createElement(Component));
      expect(defaultHtml, `${name} default render`).toContain('<svg');
      expect(defaultHtml, `${name} aria-hidden`).toContain('aria-hidden="true"');
      expect(defaultHtml, `${name} default dimensions`).toMatch(/width="\d+"/);

      const sizedHtml = renderToStaticMarkup(
        React.createElement(Component, { size: 18, className: 'ic-custom' }),
      );
      expect(sizedHtml, `${name} custom width`).toContain('width="18"');
      expect(sizedHtml, `${name} custom height`).toContain('height="18"');
      expect(sizedHtml, `${name} custom className`).toContain('class="ic-custom"');

      const classOnlyHtml = renderToStaticMarkup(
        React.createElement(Component, { className: 'ic14' }),
      );
      expect(classOnlyHtml, `${name} class-only render`).toContain('class="ic14"');
      expect(classOnlyHtml, `${name} class-only omits inline width on <svg>`).not.toMatch(
        /^<svg[^>]*\swidth=/,
      );
    }
  });

  it('enforces DESIGN.md >= 11px floor, canonical fallback tokens, WCAG AA accent links, GPU transitions, and zero dead CSS', async () => {
    const css = await readRepoText('../styles/task-manager.css');

    // 1. Strict >= 11px font-size floor
    for (const match of css.matchAll(/font-size:\s*([0-9.]+)px/g)) {
      const px = Number(match[1]);
      expect(px, `font-size ${match[0]} drops below 11px floor`).toBeGreaterThanOrEqual(11);
    }

    // 2. Canonical DESIGN.md --accent-soft (0.14) and --accent-border (0.36) fallback tokens
    for (const match of css.matchAll(/var\(--accent-soft,\s*([^)]+\))/g)) {
      expect(match[1].trim()).toBe('rgba(217, 88, 38, 0.14)');
    }
    for (const match of css.matchAll(/var\(--accent-border,\s*([^)]+\))/g)) {
      expect(match[1].trim()).toBe('rgba(217, 88, 38, 0.36)');
    }

    // 3. WCAG 2.2 AA contrast on primary legend readout & inline action link
    expect(css).toMatch(/\.tm-perf-legend-v\.is-primary\s*\{[^}]*color:\s*var\(--accent-hover,\s*#e56c3c\);/);
    expect(css).toMatch(/\.tm-inline-link\s*\{[^}]*color:\s*var\(--accent-hover,\s*#e56c3c\);/);

    // 4. GPU-only / color transitions (zero layout-reflowing or `all` transitions)
    for (const match of css.matchAll(/transition:\s*([^;]+);/g)) {
      const val = match[1].replace(/\s+/g, ' ').trim();
      expect(val, `disallowed layout transition: ${val}`).not.toMatch(
        /\b(all|width|height|top|left|right|bottom|margin|padding|border-radius)\b/i,
      );
    }

    // 5. Zero orphaned Story 3.1 placeholder selectors
    const deadSelectors = [
      '.tm-subbar-meta',
      '.tm-chart-box',
      '.tm-disk-row',
      '.tm-disk-head',
      '.tm-source-grid',
      '.tm-source-item',
      '.tm-kv-wrap',
    ];
    for (const sel of deadSelectors) {
      expect(css, `orphaned placeholder selector ${sel} must remain removed`).not.toContain(sel);
    }
  });

  it('enforces zero #[allow(clippy::too_many_arguments)] across Epic 3 Rust modules and deduplicated picker dispatch', async () => {
    const epic3RustFiles = [
      '../../src-tauri/src/elevated_helper.rs',
      '../../src-tauri/src/telemetry.rs',
      '../../src-tauri/src/sensors.rs',
      '../../src-tauri/src/locks_startup.rs',
    ];
    for (const rel of epic3RustFiles) {
      const src = await readRepoText(rel);
      expect(src, `${rel} must not contain clippy::too_many_arguments suppression`).not.toContain(
        'clippy::too_many_arguments',
      );
    }

    const libSrc = await readRepoText('../../src-tauri/src/lib.rs');
    expect(libSrc).toContain('async fn run_task_manager_modal_picker');
    expect(libSrc).toContain('run_task_manager_modal_picker(app, move || locks_startup::pick_lock_target_dialog(&kind))');
    expect(libSrc).toContain('run_task_manager_modal_picker(app, locks_startup::pick_startup_program_dialog)');
  });

  it('computes live Task Manager process column totals, uniform GPU %, and disconnected-registered reconnect CTA', () => {
    // 1. Null telemetry falls back honestly to — across all 5 resource columns
    const emptyTotals = buildProcessColumnTotals(null);
    expect(emptyTotals.cpu.value).toBe('—');
    expect(emptyTotals.ram.value).toBe('—');
    expect(emptyTotals.gpu.value).toBe('—');
    expect(emptyTotals.disk.value).toBe('—');
    expect(emptyTotals.net.value).toBe('—');

    // 2. Loaded telemetry populates values, tooltips, and semantic warn/danger tones
    const snap = createMockUnifiedTelemetry(true);
    const liveTotals = buildProcessColumnTotals(snap);
    expect(liveTotals.cpu.value).toBe('28%');
    expect(liveTotals.cpu.tone).toBe('normal');
    expect(liveTotals.ram.value).toBe('29%');
    expect(liveTotals.ram.tooltip).toContain('18.4 / 64 ГБ');
    expect(liveTotals.gpu.value).toBe('19%');
    expect(liveTotals.gpu.tooltip).toContain('RTX 4080');
    expect(liveTotals.disk.value).toContain('МБ/с');
    expect(liveTotals.net.value).toContain('Мбит/с');

    // High load >=70% warn and >=88% danger + unavailable GPU + offline network
    const stressed = {
      ...snap,
      cpuPct: 74,
      ramPct: 91,
      gpuAvailable: false,
      gpus: [],
      disks: [{ ...snap.disks[0], activePct: 90 }],
      network: { ...snap.network, online: false, rxBytesPerSec: 0, txBytesPerSec: 0 },
    };
    const stressTotals = buildProcessColumnTotals(stressed);
    expect(stressTotals.cpu.tone).toBe('warn');
    expect(stressTotals.ram.tone).toBe('danger');
    expect(stressTotals.gpu.value).toBe('—');
    expect(stressTotals.disk.tone).toBe('danger');
    expect(stressTotals.net.value).toBe('—');
    expect(stressTotals.net.tone).toBe('warn');

    // Full-duplex per-direction utilization: 450 Mbps RX + 450 Mbps TX on 1 Gbps must stay normal
    const fullDuplexMid = buildProcessColumnTotals({
      ...snap,
      network: {
        ...snap.network,
        online: true,
        linkSpeedBps: 1_000_000_000,
        rxBytesPerSec: 56_250_000, // 450 Mbps
        txBytesPerSec: 56_250_000, // 450 Mbps
      },
    });
    expect(fullDuplexMid.net.tone).toBe('normal');

    const singleDirWarn = buildProcessColumnTotals({
      ...snap,
      network: {
        ...snap.network,
        online: true,
        linkSpeedBps: 1_000_000_000,
        rxBytesPerSec: 93_750_000, // 750 Mbps
        txBytesPerSec: 12_500_000, // 100 Mbps
      },
    });
    expect(singleDirWarn.net.tone).toBe('warn');

    const singleDirDanger = buildProcessColumnTotals({
      ...snap,
      network: {
        ...snap.network,
        online: true,
        linkSpeedBps: 1_000_000_000,
        rxBytesPerSec: 1_250_000, // 10 Mbps
        txBytesPerSec: 115_000_000, // 920 Mbps
      },
    });
    expect(singleDirDanger.net.tone).toBe('danger');

    // 3. GPU % column strictly formats percentages (never mixes МБ VRAM into % column)
    expect(formatProcessGpuPctRu(0)).toBe('0.0%');
    expect(formatProcessGpuPctRu(null)).toBe('0.0%');
    expect(formatProcessGpuPctRu(Number.NaN)).toBe('0.0%');
    expect(formatProcessGpuPctRu(-2)).toBe('0.0%');
    expect(formatProcessGpuPctRu(3.0)).toBe('3.0%');
    expect(formatProcessGpuPctRu(14.04)).toBe('14.0%');
    expect(formatProcessGpuPctRu(125)).toBe('100.0%');

    // 4. Disconnected-registered and path-mismatched helpers expose direct inline recovery actions
    const discReg = createMockHelperStatus('disconnected_registered');
    expect(discReg.connected).toBe(false);
    expect(discReg.taskRegistered).toBe(true);
    const discVm = deriveHelperViewModel(discReg);
    expect(discVm.showReconnectButton).toBe(true);
    expect(discVm.showRefreshVersionButton).toBe(true);
    expect(discVm.sidebarSubtitle).toContain('Переподключить');
    expect(deriveHelperViewModel(createMockHelperStatus('non_admin')).showReconnectButton).toBe(false);
    expect(deriveHelperViewModel(createMockHelperStatus('admin_scheduled')).showReconnectButton).toBe(false);

    const pathMismatch = createMockHelperStatus('task_path_mismatch');
    const pathMismatchVm = deriveHelperViewModel(pathMismatch);
    expect(pathMismatchVm.roleTone).toBe('warn');
    expect(pathMismatchVm.showReconnectButton).toBe(false);
    expect(pathMismatchVm.showRefreshVersionButton).toBe(true);
    expect(pathMismatchVm.bannerText).toContain('другой копии PrismBar');

    // 5. SSR TaskManagerView renders two-line column totals, uniform GPU % cells, and inline helper recovery
    const tmHtml = renderToStaticMarkup(React.createElement(TaskManagerView));
    expect(tmHtml).toContain('data-col-total="cpu"');
    expect(tmHtml).toContain('data-col-total="ram"');
    expect(tmHtml).toContain('data-col-total="gpu"');
    expect(tmHtml).toContain('data-col-total="disk"');
    expect(tmHtml).toContain('data-col-total="net"');
    expect(tmHtml).toContain('--tm-sb-w');

    const prevWindow = (globalThis as { window?: unknown }).window;
    try {
      (globalThis as { window?: unknown }).window = {
        location: { search: '?mockCollapsed=1&mockHelper=disconnected_registered' },
      };
      const collapsedHtml = renderToStaticMarkup(React.createElement(TaskManagerView));
      expect(collapsedHtml).toContain('tm-helper-collapsed-reconnect');
      expect(collapsedHtml).toContain('data-helper-inline-reconnect="true"');
      expect(collapsedHtml).toContain('aria-label="Переподключить помощник"');

      (globalThis as { window?: unknown }).window = {
        location: { search: '?mockHelper=disconnected_registered' },
      };
      const expandedDiscHtml = renderToStaticMarkup(React.createElement(TaskManagerView));
      expect(expandedDiscHtml).toContain('data-helper-inline-reconnect="true"');
      expect(expandedDiscHtml).toContain('data-helper-inline-refresh="true"');

      (globalThis as { window?: unknown }).window = {
        location: { search: '?mockHelper=task_path_mismatch' },
      };
      const pathMismatchHtml = renderToStaticMarkup(React.createElement(TaskManagerView));
      expect(pathMismatchHtml).not.toContain('data-helper-inline-reconnect="true"');
      expect(pathMismatchHtml).toContain('data-helper-inline-refresh="true"');
      expect(pathMismatchHtml).toContain('Обновить задачу (UAC)');
    } finally {
      if (prevWindow === undefined) {
        delete (globalThis as { window?: unknown }).window;
      } else {
        (globalThis as { window?: unknown }).window = prevWindow;
      }
    }
  });

  it('classifies Games, Apps, Background, and System processes and sorts/filters by category cleanly', () => {
    const snap = createMockProcessesSnapshot(true, 120);
    const game = snap.processes.find((p) => p.rawName === 'Cyberpunk2077.exe')!;
    const premiere = snap.processes.find((p) => p.rawName === 'Premiere.exe')!;
    const nodeProc = snap.processes.find((p) => p.rawName === 'node.exe')!;
    const dwm = snap.processes.find((p) => p.rawName === 'dwm.exe')!;

    expect(classifyProcessCategory(game)).toBe('games');
    expect(classifyProcessCategory(premiere)).toBe('apps');
    expect(classifyProcessCategory(nodeProc)).toBe('background');
    expect(classifyProcessCategory(dwm)).toBe('system');

    // Category classification must remain stable when an unknown desktop app spikes GPU/VRAM load
    const gpuAppIdle = {
      ...premiere,
      rawName: 'Custom3DViewer.exe',
      name: 'Custom3DViewer',
      exePath: 'C:\\Tools\\Custom3DViewer\\Custom3DViewer.exe',
      usesGpu: true,
      vramBytes: 128 * 1024 * 1024,
      gpuPct: 1,
    };
    const gpuAppHot = {
      ...gpuAppIdle,
      vramBytes: 2 * 1024 * 1024 * 1024,
      gpuPct: 48,
    };
    expect(classifyProcessCategory(gpuAppIdle)).toBe('apps');
    expect(classifyProcessCategory(gpuAppHot)).toBe('apps');

    // Grouped mode places Игры first, Приложения second, Фоновые third, Системные fourth
    const groupedAsc = buildProcessRows({
      processes: snap.processes,
      viewMode: 'grouped',
      filterChip: 'all',
      searchQuery: '',
      sortBy: 'category',
      sortDir: 'asc',
      expandedGroups: new Set(),
      backgroundCollapsed: false,
      systemCollapsed: false,
    });
    const sectionOrderAsc = groupedAsc.rows
      .filter((r) => r.kind === 'section')
      .map((r) => (r.kind === 'section' ? r.section : ''));
    expect(sectionOrderAsc).toEqual(['games', 'apps', 'background', 'system']);

    // Descending category sort reverses sections (Системные -> Фоновые -> Приложения -> Игры)
    const groupedDesc = buildProcessRows({
      processes: snap.processes,
      viewMode: 'grouped',
      filterChip: 'all',
      searchQuery: '',
      sortBy: 'category',
      sortDir: 'desc',
      expandedGroups: new Set(),
      backgroundCollapsed: false,
      systemCollapsed: false,
    });
    const sectionOrderDesc = groupedDesc.rows
      .filter((r) => r.kind === 'section')
      .map((r) => (r.kind === 'section' ? r.section : ''));
    expect(sectionOrderDesc).toEqual(['system', 'background', 'apps', 'games']);

    // Games chip filters strictly to games; System chip filters strictly to system
    const gamesOnly = buildProcessRows({
      processes: snap.processes,
      viewMode: 'flat',
      filterChip: 'games',
      searchQuery: '',
      sortBy: 'cpu',
      sortDir: 'desc',
      expandedGroups: new Set(),
      backgroundCollapsed: false,
    });
    expect(gamesOnly.rows.length).toBeGreaterThanOrEqual(1);
    expect(gamesOnly.rows.every((r) => r.kind === 'process' && r.category === 'games')).toBe(true);

    const flatCatSort = buildProcessRows({
      processes: snap.processes,
      viewMode: 'flat',
      filterChip: 'all',
      searchQuery: '',
      sortBy: 'category',
      sortDir: 'asc',
      expandedGroups: new Set(),
      backgroundCollapsed: false,
    });
    expect(flatCatSort.rows[0].kind === 'process' && flatCatSort.rows[0].category).toBe('games');
  });

  it('matches Windows system paths drive-letter agnostically and persists systemCollapsed cleanly', () => {
    expect(isWindowsSystemExePath('C:\\Windows\\System32\\customsvc.exe')).toBe(true);
    expect(isWindowsSystemExePath('D:\\Windows\\System32\\customsvc.exe')).toBe(true);
    expect(isWindowsSystemExePath('E:/Windows/SysWOW64/wbem/custom.exe')).toBe(true);
    expect(isWindowsSystemExePath('F:\\Windows\\SystemApps\\ShellHost\\ShellHost.exe')).toBe(true);
    expect(isWindowsSystemExePath('D:\\ProgramData\\Microsoft\\Windows Defender\\Platform\\MsMpEng.exe')).toBe(true);
    // Must not false-positive on spoofed nested paths, UNC shares, or user folders
    expect(isWindowsSystemExePath('D:\\Users\\App\\C:\\Windows\\System32\\fake.exe')).toBe(false);
    expect(isWindowsSystemExePath('\\\\server\\share\\Windows\\System32\\tool.exe')).toBe(false);
    expect(isWindowsSystemExePath('D:\\Games\\Cyberpunk\\bin\\game.exe')).toBe(false);
    expect(isWindowsSystemExePath('')).toBe(false);

    const base = createMockProcessesSnapshot(true, 312).processes[0];
    expect(
      classifyProcessCategory({
        ...base,
        pid: 8801,
        name: 'CustomOsService',
        rawName: 'customosservice.exe',
        exePath: 'D:\\Windows\\System32\\customosservice.exe',
        hasVisibleWindow: false,
        isCritical: false,
      }),
    ).toBe('system');
    expect(
      classifyProcessCategory({
        ...base,
        pid: 8802,
        name: 'Notepad',
        rawName: 'notepad.exe',
        exePath: 'D:\\Windows\\System32\\notepad.exe',
        hasVisibleWindow: true,
        isCritical: false,
      }),
    ).toBe('apps');

    const map = new Map<string, string>();
    const fakeStorage = {
      getItem: (k: string) => map.get(k) ?? null,
      setItem: (k: string, v: string) => {
        map.set(k, v);
      },
    };
    expect(readPersistedSystemCollapsed(null)).toBe(false);
    expect(readPersistedSystemCollapsed(fakeStorage)).toBe(false);
    writePersistedSystemCollapsed(true, fakeStorage);
    expect(map.get(TM_SYSTEM_COLLAPSED_STORAGE_KEY)).toBe('1');
    expect(readPersistedSystemCollapsed(fakeStorage)).toBe(true);
    writePersistedSystemCollapsed(false, fakeStorage);
    expect(map.get(TM_SYSTEM_COLLAPSED_STORAGE_KEY)).toBe('0');
    expect(readPersistedSystemCollapsed(fakeStorage)).toBe(false);
  });
});
