import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { TaskManagerView } from '../components/taskmanager/TaskManagerView';
import {
  buildProcessRows,
  buildTelemetryStripCells,
  createMockHelperStatus,
  createMockProcessesSnapshot,
  createMockUnifiedTelemetry,
  cycleTaskManagerSection,
  deriveHelperViewModel,
  filterTopProcesses,
  formatDiskThroughput,
  formatMemoryMbRu,
  formatNetworkSpeedRu,
  formatPollIntervalLabel,
  formatPortsSummary,
  formatPriorityLabelRu,
  formatProcessActionErrorRu,
  formatProcessNetRu,
  formatRamPairRu,
  formatTempHonest,
  formatUptimeRu,
  isCriticalOsProcess,
  isUngroupedCliProcess,
  normalizePollIntervalMs,
  normalizeProcessesViewMode,
  normalizeTaskManagerSection,
  normalizeTaskManagerSubsystem,
  reconcileFrozenProcessRows,
  reduceTaskManagerHandoff,
  resolveProcessTargetForFocus,
  resolveTaskManagerShortcut,
  SAFE_PROCESS_PRIORITIES,
  TASK_MANAGER_SECTIONS,
} from './taskManagerLogic';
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

    // Chip counters match hung & GPU subsets accurately
    expect(grouped.chipCounts.hung).toBe(1);
    expect(grouped.chipCounts.gpu).toBeGreaterThanOrEqual(4);
    expect(grouped.chipCounts.apps + grouped.chipCounts.background).toBe(grouped.chipCounts.all);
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
