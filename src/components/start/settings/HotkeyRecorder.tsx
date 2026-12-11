import React, { useCallback, useRef, useState } from 'react';
import type { HotkeyBinding } from '../../../lib/toolsIpc';
import {
  formatHotkeyBinding,
  hotkeyBindingsEqual,
  isBareModifierVk,
  keyboardEventToHotkeyBinding,
  SCREENSHOT_HOTKEY_PRESETS,
  validateHotkeyBinding,
} from '../../../lib/toolsSettingsLogic';
import { KeyboardIcon } from '../../Icons';

export interface HotkeyRecorderProps {
  value: HotkeyBinding;
  onChange: (next: HotkeyBinding) => Promise<void> | void;
  disabled?: boolean;
  externalError?: string | null;
}

export const HotkeyRecorder: React.FC<HotkeyRecorderProps> = ({
  value,
  onChange,
  disabled = false,
  externalError = null,
}) => {
  const [recording, setRecording] = useState(false);
  const [liveMods, setLiveMods] = useState<string[]>([]);
  const [localError, setLocalError] = useState<string | null>(null);
  const chipRef = useRef<HTMLButtonElement>(null);

  const stopRecording = useCallback(() => {
    setRecording(false);
    setLiveMods([]);
  }, []);

  const commitBinding = useCallback(
    async (binding: HotkeyBinding) => {
      const check = validateHotkeyBinding(binding);
      if (!check.ok) {
        setLocalError(check.error ?? 'Сочетание клавиш недоступно');
        stopRecording();
        return;
      }
      setLocalError(null);
      stopRecording();
      try {
        await onChange(binding);
      } catch (err) {
        const msg =
          typeof err === 'string'
            ? err
            : err instanceof Error
              ? err.message
              : 'Не удалось сохранить сочетание клавиш';
        setLocalError(msg);
      }
    },
    [onChange, stopRecording],
  );

  const handleChipClick = () => {
    if (disabled) return;
    setLocalError(null);
    if (recording) {
      stopRecording();
    } else {
      setLiveMods([]);
      setRecording(true);
      chipRef.current?.focus();
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLButtonElement>) => {
    if (disabled) return;
    if (!recording) {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        e.stopPropagation();
        setLocalError(null);
        setLiveMods([]);
        setRecording(true);
      }
      return;
    }

    e.preventDefault();
    e.stopPropagation();

    if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
      setLocalError(null);
      stopRecording();
      return;
    }

    const parsed = keyboardEventToHotkeyBinding({
      code: e.code,
      key: e.key,
      ctrlKey: e.ctrlKey,
      altKey: e.altKey,
      shiftKey: e.shiftKey,
      metaKey: e.metaKey,
    });

    if (!parsed) {
      setLocalError('Клавиша не распознана');
      stopRecording();
      return;
    }

    if (isBareModifierVk(parsed.vk)) {
      const mods: string[] = [];
      if (e.ctrlKey || parsed.vk === 0x11) mods.push('Ctrl');
      if (e.altKey || parsed.vk === 0x12) mods.push('Alt');
      if (e.shiftKey || parsed.vk === 0x10) mods.push('Shift');
      if (e.metaKey || parsed.vk === 0x5b || parsed.vk === 0x5c) mods.push('Win');
      setLiveMods(mods);
      return;
    }

    void commitBinding(parsed);
  };

  const handleKeyUp = (e: React.KeyboardEvent<HTMLButtonElement>) => {
    if (!recording || disabled) return;
    // Windows often delivers PrintScreen only on keyup inside WebView2
    if (e.code === 'PrintScreen' || e.key === 'PrintScreen') {
      e.preventDefault();
      e.stopPropagation();
      void commitBinding({
        vk: 0x2c,
        ctrl: Boolean(e.ctrlKey),
        alt: Boolean(e.altKey),
        shift: Boolean(e.shiftKey),
        win: Boolean(e.metaKey),
      });
      return;
    }
    if (
      e.key === 'Control' ||
      e.key === 'Alt' ||
      e.key === 'Shift' ||
      e.key === 'Meta' ||
      e.key === 'OS'
    ) {
      const mods: string[] = [];
      if (e.ctrlKey) mods.push('Ctrl');
      if (e.altKey) mods.push('Alt');
      if (e.shiftKey) mods.push('Shift');
      if (e.metaKey) mods.push('Win');
      setLiveMods(mods);
    }
  };

  const displayLabel = recording
    ? liveMods.length > 0
      ? `${liveMods.join('+')}+…`
      : 'Нажмите клавишу…'
    : formatHotkeyBinding(value);

  const shownError = localError || externalError;

  return (
    <div className="tools-hotkey-wrap">
      <div className="tools-hotkey-main">
        <button
          ref={chipRef}
          type="button"
          className={`tools-hotkey-chip${recording ? ' is-recording' : ''}`}
          disabled={disabled}
          aria-pressed={recording}
          aria-label={`Горячая клавиша скриншота: ${formatHotkeyBinding(value)}`}
          onClick={handleChipClick}
          onKeyDown={handleKeyDown}
          onKeyUp={handleKeyUp}
          onBlur={stopRecording}
        >
          {recording ? (
            <span className="tools-hotkey-dot" aria-hidden="true" />
          ) : (
            <KeyboardIcon className="ic14" />
          )}
          <span>{displayLabel}</span>
        </button>

        <div className="tools-hotkey-presets" role="group" aria-label="Быстрые сочетания">
          {SCREENSHOT_HOTKEY_PRESETS.map((preset) => {
            const active = hotkeyBindingsEqual(value, preset.binding);
            return (
              <button
                key={preset.id}
                type="button"
                className={`tools-preset-chip${active ? ' is-active' : ''}`}
                aria-pressed={active}
                disabled={disabled}
                onClick={() => {
                  if (!active) {
                    void commitBinding(preset.binding);
                  } else {
                    setLocalError(null);
                  }
                }}
              >
                {preset.label}
              </button>
            );
          })}
        </div>
      </div>

      {shownError && (
        <div className="tools-inline-error" role="alert">
          {shownError}
        </div>
      )}
    </div>
  );
};
