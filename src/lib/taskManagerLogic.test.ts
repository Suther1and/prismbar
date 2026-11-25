import React from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { TaskManagerView } from '../components/taskmanager/TaskManagerView';
import {
  buildTelemetryStripCells,
  createMockHelperStatus,
  createMockUnifiedTelemetry,
  cycleTaskManagerSection,
  deriveHelperViewModel,
  filterTopProcesses,
  formatDiskThroughput,
  formatNetworkSpeedRu,
  formatPollIntervalLabel,
  formatRamPairRu,
  formatTempHonest,
  formatUptimeRu,
  normalizePollIntervalMs,
  normalizeTaskManagerSection,
  normalizeTaskManagerSubsystem,
  reduceTaskManagerHandoff,
  resolveTaskManagerShortcut,
  TASK_MANAGER_SECTIONS,
} from './taskManagerLogic';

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
  });
});
