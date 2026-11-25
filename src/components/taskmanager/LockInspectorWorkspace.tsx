import React, { useMemo } from 'react';
import type { LockHolder, LockScanProgressEvent, LockTarget } from '../../lib/ipc';
import {
  deriveLockStatusMessage,
  formatElapsedDurationRu,
  formatLockKindRu,
  formatLockTargetLabel,
  formatLockTargetShortLabel,
  formatScanPhaseRu,
  LOCK_SCAN_MAX_TIMEOUT_MS,
  lockTargetCanonicalKey,
} from '../../lib/taskManagerLogic';
import { CloseWindowIcon } from '../Icons';

export interface LockInspectorWorkspaceProps {
  inputRef: React.RefObject<HTMLInputElement | null>;
  targetInput: string;
  onTargetInputChange: (next: string) => void;
  validationError: string | null;
  scanState: LockScanProgressEvent | null;
  scanning: boolean;
  liveElapsedMs: number;
  releasedJustNow: boolean;
  releasingPid: number | null;
  dragOverActive: boolean;
  elevatedReady: boolean;
  helperBusy: boolean;
  recentTargets: readonly LockTarget[];
  iconMap: Record<string, string>;
  onStartScanFromInput: () => void;
  onStartScanForTarget: (target: LockTarget) => void;
  onCancelScan: () => void;
  onPickTarget: (kind: 'file' | 'folder') => void;
  onShowInProcesses: (pid: number) => void;
  onKillAndRelease: (holder: LockHolder) => void;
  onEnableAdminPermanent: () => void;
  onRunAdminOnce: () => void;
  onCopyText: (value: string, label: string) => void;
}

const FilePickGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" strokeLinejoin="round" />
    <polyline points="14 2 14 8 20 8" strokeLinejoin="round" />
  </svg>
);

const FolderPickGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <path d="M3 6a2 2 0 0 1 2-2h4.6l2 2.4H19a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6z" strokeLinejoin="round" />
  </svg>
);

const RefreshGlyph: React.FC = () => (
  <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <polyline points="23 4 23 10 17 10" strokeLinecap="round" strokeLinejoin="round" />
    <path d="M20.49 15a9 9 0 1 1-2.12-9.36L23 10" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

const LockOutlineGlyph: React.FC = () => (
  <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
    <rect x="4" y="11" width="16" height="10" rx="2.5" />
    <path d="M8 11V7a4 4 0 0 1 8 0v4" strokeLinecap="round" />
  </svg>
);

const UnlockCheckGlyph: React.FC = () => (
  <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" aria-hidden="true">
    <circle cx="12" cy="12" r="9" />
    <polyline points="8.5 12.5 11 15 15.8 9.8" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

const GenericProcessGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" aria-hidden="true">
    <rect x="4" y="4" width="16" height="16" rx="3.5" />
    <circle cx="12" cy="12" r="2.2" />
  </svg>
);

const ShieldWarnGlyph: React.FC = () => (
  <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path
      d="M8 2L13 4V8.1C13 11 10.9 13.1 8 14C5.1 13.1 3 11 3 8.1V4L8 2Z"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinejoin="round"
    />
  </svg>
);

export const LockInspectorWorkspace: React.FC<LockInspectorWorkspaceProps> = ({
  inputRef,
  targetInput,
  onTargetInputChange,
  validationError,
  scanState,
  scanning,
  liveElapsedMs,
  releasedJustNow,
  releasingPid,
  dragOverActive,
  elevatedReady,
  helperBusy,
  recentTargets,
  iconMap,
  onStartScanFromInput,
  onStartScanForTarget,
  onCancelScan,
  onPickTarget,
  onShowInProcesses,
  onKillAndRelease,
  onEnableAdminPermanent,
  onRunAdminOnce,
  onCopyText,
}) => {
  const effectiveElapsedMs = scanning
    ? Math.max(scanState?.elapsedMs ?? 0, liveElapsedMs)
    : scanState?.elapsedMs ?? 0;

  const progressRatio = useMemo(() => {
    if (!scanning) return 1;
    const pctFrac = Math.max(0.06, Math.min(0.97, (scanState?.progressPct ?? 8) / 100));
    const timeFrac = Math.max(0.04, Math.min(0.97, effectiveElapsedMs / LOCK_SCAN_MAX_TIMEOUT_MS));
    return Math.max(pctFrac, timeFrac);
  }, [effectiveElapsedMs, scanState?.progressPct, scanning]);

  const statusVm = useMemo(
    () =>
      deriveLockStatusMessage({
        state: scanState,
        scanning,
        releasedJustNow,
        elevatedReady,
      }),
    [elevatedReady, releasedJustNow, scanState, scanning],
  );

  const showNonAdminBanner =
    !elevatedReady &&
    (scanState === null ||
      scanState.target.targetKind === 'path' ||
      scanState.partialDueToPermissions);

  const holders = scanState?.holders ?? [];

  return (
    <div className="tm-scroll" data-lock-inspector="true">
      <div className="tm-stack tm-lock-stack">
        {/* TARGET INPUT & DROPZONE CARD (`lock-inspector-panel`) */}
        <section
          className={`tm-card tm-lock-panel${dragOverActive ? ' is-drag-over' : ''}`}
          aria-label="Выбор цели для проверки блокировок"
        >
          <div className="tm-card-head">
            <span className="tm-card-title">Кто держит файл, папку или :порт?</span>
            <span className="tm-mono tm-card-sub">Лимит сканирования ≤ 8 с</span>
          </div>

          <form
            className="tm-lock-input-row"
            onSubmit={(e) => {
              e.preventDefault();
              if (scanning) onCancelScan();
              else onStartScanFromInput();
            }}
          >
            <div className="tm-lock-input-well">
              <input
                ref={inputRef}
                type="text"
                className="tm-lock-input tm-mono"
                value={targetInput}
                onChange={(e) => onTargetInputChange(e.target.value)}
                placeholder="Путь к файлу/папке или :порт (например, :3000)…"
                aria-label="Путь к файлу, папке или номер порта"
                aria-invalid={validationError ? 'true' : undefined}
              />
              {targetInput && !scanning && (
                <button
                  type="button"
                  className="tm-search-clear"
                  aria-label="Очистить поле цели"
                  onClick={() => {
                    onTargetInputChange('');
                    inputRef.current?.focus({ preventScroll: true });
                  }}
                >
                  <CloseWindowIcon className="ic12" />
                </button>
              )}
            </div>

            <button
              type="submit"
              className="tm-btn tm-btn-primary"
              disabled={scanning || !targetInput.trim()}
            >
              {scanning ? 'Проверка…' : 'Проверить'}
            </button>
          </form>

          {validationError && (
            <div className="tm-lock-inline-error" role="alert">
              {validationError}
            </div>
          )}

          <div className="tm-lock-actions-row">
            <div className="tm-lock-pick-group">
              <button
                type="button"
                className="tm-btn tm-btn-xs"
                disabled={scanning}
                onClick={() => onPickTarget('file')}
              >
                <FilePickGlyph />
                <span>Выбрать файл</span>
              </button>
              <button
                type="button"
                className="tm-btn tm-btn-xs"
                disabled={scanning}
                onClick={() => onPickTarget('folder')}
              >
                <FolderPickGlyph />
                <span>Выбрать папку</span>
              </button>
              {scanState && !scanning && (
                <button
                  type="button"
                  className="tm-btn tm-btn-subtle tm-btn-xs"
                  onClick={() => onStartScanForTarget(scanState.target)}
                >
                  <RefreshGlyph />
                  <span>Повторить</span>
                </button>
              )}
            </div>
            <span className="tm-lock-drop-caption">
              {dragOverActive
                ? 'Отпустите объект для мгновенной проверки'
                : 'Перетащите файл или папку в окно'}
            </span>
          </div>

          {recentTargets.length > 0 && (
            <div className="tm-lock-recent-row" role="list" aria-label="Недавние проверки">
              <span className="tm-lock-recent-label">Недавние</span>
              <div className="tm-lock-recent-pills">
                {recentTargets.map((item) => {
                  const key = lockTargetCanonicalKey(item);
                  const full = formatLockTargetLabel(item);
                  const isActive =
                    scanState !== null && lockTargetCanonicalKey(scanState.target) === key;
                  return (
                    <button
                      key={key}
                      type="button"
                      role="listitem"
                      className={`tm-lock-recent-pill${isActive ? ' is-active' : ''}`}
                      title={full}
                      disabled={scanning}
                      onClick={() => onStartScanForTarget(item)}
                    >
                      <span className="tm-mono">{formatLockTargetShortLabel(item)}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          )}
        </section>

        {/* STREAMING PROGRESS SURFACE (GPU scaleX ONLY — zero width transitions!) */}
        {scanning && (
          <section className="tm-card tm-lock-progress-card" role="status" aria-live="polite">
            <div className="tm-lock-progress-head">
              <div className="tm-lock-progress-meta">
                <span className="tm-lock-progress-phase">
                  {formatScanPhaseRu(scanState?.phase ?? 'handles')}
                </span>
                {scanState && scanState.scannedHandles > 0 && (
                  <span className="tm-mono tm-lock-progress-handles">
                    Дескрипторов: {scanState.scannedHandles}
                  </span>
                )}
              </div>
              <div className="tm-lock-progress-right">
                <span className="tm-mono tm-lock-progress-timer">
                  {formatElapsedDurationRu(effectiveElapsedMs)} / 8.0 с
                </span>
                <button
                  type="button"
                  className="tm-btn tm-btn-danger tm-btn-xs"
                  onClick={onCancelScan}
                >
                  Отмена
                </button>
              </div>
            </div>
            <div className="tm-lock-progress-track" aria-hidden="true">
              <div
                className="tm-lock-progress-fill"
                style={{ transform: `scaleX(${progressRatio.toFixed(3)})` }}
              />
            </div>
          </section>
        )}

        {/* HONEST NON-ADMIN GUIDANCE BANNER */}
        {showNonAdminBanner && (
          <section className="tm-lock-nonadmin-bar" role="note">
            <div className="tm-lock-nonadmin-copy">
              <span className="tm-lock-nonadmin-icon" aria-hidden="true">
                <ShieldWarnGlyph />
              </span>
              <div className="tm-lock-nonadmin-text">
                <strong>Обычный режим</strong>
                <span>
                  Системные и повышенные дескрипторы не проверяются. Доступны Restart Manager,
                  процессы текущего пользователя и проверка портов TCP/UDP.
                </span>
              </div>
            </div>
            <div className="tm-lock-nonadmin-actions">
              <button
                type="button"
                className="tm-btn tm-btn-primary tm-btn-xs"
                disabled={helperBusy}
                onClick={onEnableAdminPermanent}
              >
                Включить режим администратора (один раз)
              </button>
              <button
                type="button"
                className="tm-btn tm-btn-xs"
                disabled={helperBusy}
                onClick={onRunAdminOnce}
              >
                Запустить один раз (UAC)
              </button>
            </div>
          </section>
        )}

        {/* RESULTS LIST OR STATUS SURFACE */}
        <section className="tm-card tm-lock-results-card" aria-label="Результаты проверки блокировок">
          {scanState === null && !scanning ? (
            <div className="tm-lock-empty-state is-idle">
              <span className="tm-lock-empty-icon" aria-hidden="true">
                <LockOutlineGlyph />
              </span>
              <div className="tm-lock-empty-title">{statusVm.title}</div>
              <div className="tm-lock-empty-sub">{statusVm.subtitle}</div>
            </div>
          ) : Boolean(scanState?.done) &&
            holders.length === 0 &&
            !scanning &&
            !scanState?.error &&
            !scanState?.canceled &&
            !scanState?.timedOut ? (
            <div className="tm-lock-empty-state is-free">
              <span className="tm-lock-empty-icon is-ok" aria-hidden="true">
                <UnlockCheckGlyph />
              </span>
              <div className="tm-lock-empty-title">
                {releasedJustNow
                  ? 'Ресурс освобождён — блокировок не осталось'
                  : 'Ресурс никем не занят'}
              </div>
              <div className="tm-lock-empty-sub tm-mono">{statusVm.subtitle}</div>
              {scanState && (
                <div className="tm-lock-empty-meta">
                  <span className="tm-badge is-neutral">
                    {scanState.elevatedScan ? 'Помощник' : 'Обычный'}
                  </span>
                </div>
              )}
            </div>
          ) : (
            <>
              <div className={`tm-lock-status-bar tone-${statusVm.tone}`}>
                <div className="tm-lock-status-left">
                  <span className={`tm-lock-status-dot tone-${statusVm.tone}`} aria-hidden="true" />
                  <div className="tm-lock-status-text">
                    <span className="tm-lock-status-title">{statusVm.title}</span>
                    <span className="tm-lock-status-sub tm-mono">{statusVm.subtitle}</span>
                  </div>
                </div>
                {scanState && (
                  <div className="tm-lock-status-badges">
                    <span className="tm-badge is-neutral">
                      {scanState.elevatedScan ? 'Помощник' : 'Обычный'}
                    </span>
                    {scanState.timedOut && <span className="tm-badge is-warn">Лимит 8 с</span>}
                  </div>
                )}
              </div>

              {holders.length > 0 && (
                <div className="tm-lock-list" role="list">
                  {holders.map((holder) => {
                    const iconUri = holder.iconKey ? iconMap[holder.iconKey] ?? null : null;
                    const isReleasing = releasingPid === holder.pid;
                    const primaryResource =
                      holder.matchedResources[0] ??
                      holder.localAddress ??
                      scanState?.normalizedTarget ??
                      '';
                    const extraResourcesCount = Math.max(0, holder.matchedResources.length - 1);

                    return (
                      <div
                        key={`${holder.pid}-${holder.lockKind}`}
                        role="listitem"
                        className={`tm-lock-row${holder.isSelfProtected ? ' is-protected' : ''}`}
                        data-lock-pid={holder.pid}
                      >
                        <div className="tm-lock-row-main">
                          <span className="tm-proc-icon" aria-hidden="true">
                            {iconUri ? (
                              <img src={iconUri} alt="" className="native-ic-xs" draggable={false} />
                            ) : (
                              <GenericProcessGlyph />
                            )}
                          </span>

                          <div className="tm-lock-row-info">
                            <div className="tm-lock-row-title-line">
                              <span className="tm-lock-proc-name">{holder.name}</span>
                              <span className="tm-mono tm-lock-pid">PID {holder.pid}</span>
                              <span className="tm-badge is-neutral">
                                {formatLockKindRu(holder.lockKind)}
                              </span>
                              {holder.handleCount > 1 && (
                                <span className="tm-mono tm-badge is-neutral">
                                  {holder.handleCount} дескр.
                                </span>
                              )}
                              {holder.socketState && (
                                <span
                                  className={`tm-mono tm-badge ${
                                    holder.socketState === 'LISTEN' ? 'is-ok' : 'is-info'
                                  }`}
                                >
                                  {holder.socketState}
                                </span>
                              )}
                              {holder.isCritical && (
                                <span className="tm-badge is-warn">Критический</span>
                              )}
                              {holder.isPpl && <span className="tm-badge is-neutral">PPL</span>}
                              {holder.isSelfProtected && (
                                <span className="tm-badge is-neutral">PrismBar</span>
                              )}
                            </div>

                            <div className="tm-lock-row-meta">
                              {primaryResource && (
                                <button
                                  type="button"
                                  className="tm-lock-path-btn tm-mono"
                                  title={`${primaryResource} (нажмите, чтобы скопировать)`}
                                  onClick={() => onCopyText(primaryResource, 'Ресурс скопирован')}
                                >
                                  {primaryResource}
                                </button>
                              )}
                              {extraResourcesCount > 0 && (
                                <span className="tm-mono tm-lock-extra-count">
                                  +{extraResourcesCount}
                                </span>
                              )}
                            </div>

                            {holder.exePath && (
                              <div className="tm-lock-exe-path tm-mono" title={holder.exePath}>
                                {holder.exePath}
                              </div>
                            )}
                          </div>
                        </div>

                        <div className="tm-lock-row-actions">
                          <button
                            type="button"
                            className="tm-btn tm-btn-xs"
                            onClick={() => onShowInProcesses(holder.pid)}
                          >
                            Показать в списке
                          </button>
                          <button
                            type="button"
                            className="tm-btn tm-btn-danger tm-btn-xs"
                            disabled={holder.isSelfProtected || isReleasing}
                            title={
                              holder.isSelfProtected
                                ? 'Защищённый системный процесс PrismBar'
                                : holder.isPpl
                                  ? 'Защищено ядром Windows / античитом'
                                  : undefined
                            }
                            onClick={() => onKillAndRelease(holder)}
                          >
                            {isReleasing ? 'Снятие…' : 'Снять и освободить'}
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </>
          )}
        </section>
      </div>
    </div>
  );
};
