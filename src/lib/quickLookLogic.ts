import { formatFileSize, type FileEntry } from './fileExplorerLogic';
import { normalizeLocationKey } from './explorerSessionLogic';

export const QUICKLOOK_ZOOM_MIN = 0.25;
export const QUICKLOOK_ZOOM_MAX = 4.0;
export const QUICKLOOK_ZOOM_STEP = 0.25;

export const QUICKLOOK_PDF_ZOOM_MIN = 0.5;
export const QUICKLOOK_PDF_ZOOM_MAX = 2.5;
export const QUICKLOOK_PDF_ZOOM_STEP = 0.25;

/** Above this character budget, tail lines stay plain so even 2 MiB code files render in < 16 ms. */
export const QUICKLOOK_HIGHLIGHT_MAX_CHARS = 180_000;
export const QUICKLOOK_HIGHLIGHT_MAX_LINES = 2_500;
/** Above this line count, wrapped mode caps DOM nodes cleanly to keep prose previews instant. */
export const QUICKLOOK_WRAPPED_MAX_LINES = 2_000;

export function shouldDefaultWordWrap(
  language: string | null | undefined,
  extension?: string | null,
): boolean {
  const lang = (language ?? '').trim().toLowerCase();
  const ext = (extension ?? '').trim().toLowerCase().replace(/^\./, '');
  return (
    lang === 'plaintext' ||
    lang === 'text' ||
    lang === 'markdown' ||
    ext === 'txt' ||
    ext === 'md' ||
    ext === 'markdown' ||
    ext === 'log'
  );
}

export type CodeTokenKind =
  | 'plain'
  | 'keyword'
  | 'string'
  | 'number'
  | 'comment'
  | 'type'
  | 'key'
  | 'punctuation'
  | 'tag'
  | 'attr';

export interface CodeToken {
  kind: CodeTokenKind;
  text: string;
}

export interface CodeLine {
  lineNumber: number;
  tokens: CodeToken[];
}

export interface QuickLookPosition {
  index: number;
  total: number;
  canStep: boolean;
}

export function getQuickLookPosition(
  entries: readonly FileEntry[],
  currentPath: string,
): QuickLookPosition {
  const total = entries.length;
  if (total === 0) {
    return { index: -1, total: 0, canStep: false };
  }
  const key = normalizeLocationKey(currentPath);
  const index = entries.findIndex((e) => normalizeLocationKey(e.path) === key);
  return {
    index,
    total,
    canStep: total > 1,
  };
}

export function stepQuickLookNeighbor(
  entries: readonly FileEntry[],
  currentPath: string,
  delta: 1 | -1,
): FileEntry | null {
  if (entries.length <= 1) return null;
  const key = normalizeLocationKey(currentPath);
  const curIdx = entries.findIndex((e) => normalizeLocationKey(e.path) === key);
  if (curIdx < 0) return entries[0] ?? null;
  const nextIdx = (curIdx + delta + entries.length) % entries.length;
  return entries[nextIdx] ?? null;
}

export function clampQuickLookZoom(
  zoom: number,
  min: number = QUICKLOOK_ZOOM_MIN,
  max: number = QUICKLOOK_ZOOM_MAX,
): number {
  if (!Number.isFinite(zoom)) return 1;
  const clamped = Math.max(min, Math.min(max, zoom));
  return Math.round(clamped * 100) / 100;
}

export function stepQuickLookZoom(
  currentZoom: number,
  deltaSteps: number,
  min: number = QUICKLOOK_ZOOM_MIN,
  max: number = QUICKLOOK_ZOOM_MAX,
  step: number = QUICKLOOK_ZOOM_STEP,
): number {
  if (!Number.isFinite(deltaSteps) || deltaSteps === 0) {
    return clampQuickLookZoom(currentZoom, min, max);
  }
  const base = Number.isFinite(currentZoom) ? currentZoom : 1;
  return clampQuickLookZoom(base + deltaSteps * step, min, max);
}

export function formatMediaTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return '00:00';
  const whole = Math.floor(seconds);
  const hrs = Math.floor(whole / 3600);
  const mins = Math.floor((whole % 3600) / 60);
  const secs = whole % 60;
  const mm = String(mins).padStart(2, '0');
  const ss = String(secs).padStart(2, '0');
  return hrs > 0 ? `${hrs}:${mm}:${ss}` : `${mm}:${ss}`;
}

export function formatTruncationBadge(bytesRead: number, totalBytes: number): string {
  const shown = formatFileSize(Math.max(0, bytesRead), false);
  const total = formatFileSize(Math.max(0, totalBytes), false);
  return `≤ 2 МБ · показано ${shown} из ${total}`;
}

export function getQuickLookLanguageLabel(
  language: string | null | undefined,
  extension?: string | null,
): string {
  const lang = (language ?? '').trim().toLowerCase();
  switch (lang) {
    case 'rust':
      return 'Rust';
    case 'typescript':
      return 'TypeScript';
    case 'tsx':
      return 'TSX';
    case 'javascript':
      return 'JavaScript';
    case 'jsx':
      return 'JSX';
    case 'json':
      return 'JSON';
    case 'toml':
      return 'TOML';
    case 'yaml':
      return 'YAML';
    case 'css':
      return 'CSS';
    case 'html':
      return 'HTML / XML';
    case 'markdown':
      return 'Markdown';
    case 'python':
      return 'Python';
    case 'go':
      return 'Go';
    case 'cpp':
      return 'C / C++';
    case 'csharp':
      return 'C#';
    case 'java':
      return 'Java / Kotlin';
    case 'sql':
      return 'SQL';
    case 'shell':
      return 'Shell';
    case 'powershell':
      return 'PowerShell';
    case 'batch':
      return 'Batch';
    case 'ini':
      return 'Config';
    default: {
      const ext = (extension ?? '').trim().replace(/^\./, '').toUpperCase();
      return ext || 'Текст';
    }
  }
}

const JS_TS_KEYWORDS = new Set([
  'import', 'export', 'from', 'default', 'as', 'const', 'let', 'var', 'function', 'return',
  'if', 'else', 'for', 'while', 'do', 'switch', 'case', 'break', 'continue', 'try', 'catch',
  'finally', 'throw', 'new', 'typeof', 'instanceof', 'in', 'of', 'async', 'await', 'class',
  'extends', 'implements', 'interface', 'type', 'enum', 'readonly', 'private', 'public',
  'protected', 'static', 'true', 'false', 'null', 'undefined', 'void', 'this', 'super',
]);

const RUST_KEYWORDS = new Set([
  'use', 'mod', 'pub', 'crate', 'super', 'self', 'Self', 'fn', 'let', 'mut', 'const', 'static',
  'struct', 'enum', 'trait', 'impl', 'type', 'where', 'for', 'in', 'while', 'loop', 'if', 'else',
  'match', 'return', 'break', 'continue', 'async', 'await', 'move', 'ref', 'unsafe', 'extern',
  'as', 'dyn', 'true', 'false',
]);

const RUST_BUILTIN_TYPES = new Set([
  'bool', 'char', 'str', 'u8', 'u16', 'u32', 'u64', 'u128', 'usize', 'i8', 'i16', 'i32', 'i64',
  'i128', 'isize', 'f32', 'f64', 'String', 'Vec', 'Option', 'Result', 'Arc', 'Mutex', 'HashMap',
  'HashSet', 'Path', 'PathBuf', 'Box', 'Slice',
]);

const PYTHON_KEYWORDS = new Set([
  'import', 'from', 'as', 'def', 'class', 'return', 'if', 'elif', 'else', 'for', 'in', 'while',
  'try', 'except', 'finally', 'raise', 'with', 'pass', 'break', 'continue', 'yield', 'lambda',
  'and', 'or', 'not', 'is', 'None', 'True', 'False', 'async', 'await',
]);

const GENERIC_KEYWORDS = new Set([
  'select', 'from', 'where', 'insert', 'into', 'update', 'delete', 'create', 'table', 'index',
  'join', 'left', 'right', 'inner', 'outer', 'on', 'group', 'order', 'by', 'limit', 'as', 'and',
  'or', 'not', 'null', 'true', 'false', 'if', 'then', 'else', 'fi', 'for', 'do', 'done', 'case',
  'esac', 'function', 'return', 'export', 'local', 'package', 'func', 'defer', 'go', 'chan',
  'struct', 'interface', 'class', 'public', 'private', 'protected', 'void', 'int', 'float',
  'double', 'bool', 'string', 'const', 'static', 'namespace', 'using', 'include',
]);

function pushToken(out: CodeToken[], kind: CodeTokenKind, text: string): void {
  if (!text) return;
  const last = out[out.length - 1];
  if (last && last.kind === kind) {
    last.text += text;
  } else {
    out.push({ kind, text });
  }
}

function isIdentStart(ch: string): boolean {
  const c = ch.charCodeAt(0);
  return (
    (c >= 65 && c <= 90) ||
    (c >= 97 && c <= 122) ||
    c === 95 ||
    c === 36
  );
}

function isIdentPart(ch: string): boolean {
  const c = ch.charCodeAt(0);
  return isIdentStart(ch) || (c >= 48 && c <= 57);
}

function isDigit(ch: string): boolean {
  const c = ch.charCodeAt(0);
  return c >= 48 && c <= 57;
}

function scanQuoted(line: string, start: number, quote: string): number {
  let i = start + 1;
  while (i < line.length) {
    const ch = line[i];
    if (ch === '\\') {
      i += 2;
      continue;
    }
    if (ch === quote) {
      return i + 1;
    }
    i += 1;
  }
  return line.length;
}

function tokenizeJsonLine(line: string): CodeToken[] {
  const out: CodeToken[] = [];
  let i = 0;
  while (i < line.length) {
    const ch = line[i];
    if (ch === '"') {
      const end = scanQuoted(line, i, '"');
      let look = end;
      while (look < line.length && (line[look] === ' ' || line[look] === '\t')) look += 1;
      const kind: CodeTokenKind = line[look] === ':' ? 'key' : 'string';
      pushToken(out, kind, line.slice(i, end));
      i = end;
      continue;
    }
    if (ch === '/' && line[i + 1] === '/') {
      pushToken(out, 'comment', line.slice(i));
      break;
    }
    if ((ch === '-' && isDigit(line[i + 1] ?? '')) || isDigit(ch)) {
      let j = i + 1;
      while (j < line.length && /[0-9.eE+-]/.test(line[j])) j += 1;
      pushToken(out, 'number', line.slice(i, j));
      i = j;
      continue;
    }
    if (isIdentStart(ch)) {
      let j = i + 1;
      while (j < line.length && isIdentPart(line[j])) j += 1;
      const word = line.slice(i, j);
      pushToken(
        out,
        word === 'true' || word === 'false' || word === 'null' ? 'keyword' : 'plain',
        word,
      );
      i = j;
      continue;
    }
    if ('{}[],:'.includes(ch)) {
      pushToken(out, 'punctuation', ch);
      i += 1;
      continue;
    }
    pushToken(out, 'plain', ch);
    i += 1;
  }
  return out;
}

function tokenizeKeyValueLine(line: string, lang: 'toml' | 'yaml' | 'ini'): CodeToken[] {
  const out: CodeToken[] = [];
  const trimmed = line.trimStart();
  const leadLen = line.length - trimmed.length;
  if (trimmed.startsWith('#') || (lang === 'ini' && trimmed.startsWith(';'))) {
    pushToken(out, 'comment', line);
    return out;
  }
  if (lang !== 'yaml' && trimmed.startsWith('[')) {
    const closeIdx = line.indexOf(']', leadLen);
    if (closeIdx > leadLen) {
      pushToken(out, 'plain', line.slice(0, leadLen));
      pushToken(out, 'type', line.slice(leadLen, closeIdx + 1));
      if (closeIdx + 1 < line.length) {
        pushToken(out, 'comment', line.slice(closeIdx + 1));
      }
      return out;
    }
  }
  const sepChar = lang === 'yaml' ? ':' : '=';
  const sepIdx = line.indexOf(sepChar, leadLen);
  if (sepIdx > leadLen) {
    const before = line.slice(0, sepIdx);
    const keyPart = before.slice(leadLen);
    if (!keyPart.includes('"') && !keyPart.includes("'")) {
      pushToken(out, 'plain', line.slice(0, leadLen));
      pushToken(out, 'key', keyPart);
      pushToken(out, 'punctuation', sepChar);
      const rest = line.slice(sepIdx + 1);
      tokenizeInlineValue(rest, out, '#');
      return out;
    }
  }
  tokenizeInlineValue(line, out, '#');
  return out;
}

function tokenizeInlineValue(segment: string, out: CodeToken[], commentChar: string): void {
  let i = 0;
  while (i < segment.length) {
    const ch = segment[i];
    if (ch === commentChar) {
      pushToken(out, 'comment', segment.slice(i));
      break;
    }
    if (ch === '"' || ch === "'") {
      const end = scanQuoted(segment, i, ch);
      pushToken(out, 'string', segment.slice(i, end));
      i = end;
      continue;
    }
    if (isDigit(ch) || (ch === '-' && isDigit(segment[i + 1] ?? ''))) {
      let j = i + 1;
      while (j < segment.length && /[0-9._xXa-fA-F]/.test(segment[j])) j += 1;
      pushToken(out, 'number', segment.slice(i, j));
      i = j;
      continue;
    }
    if (isIdentStart(ch)) {
      let j = i + 1;
      while (j < segment.length && isIdentPart(segment[j])) j += 1;
      const word = segment.slice(i, j);
      const kw = word === 'true' || word === 'false' || word === 'null' || word === 'yes' || word === 'no';
      pushToken(out, kw ? 'keyword' : 'plain', word);
      i = j;
      continue;
    }
    if ('{}[],()'.includes(ch)) {
      pushToken(out, 'punctuation', ch);
      i += 1;
      continue;
    }
    pushToken(out, 'plain', ch);
    i += 1;
  }
}

function tokenizeMarkdownLine(line: string, inFence: boolean): CodeToken[] {
  const trimmed = line.trimStart();
  if (trimmed.startsWith('```')) {
    return [{ kind: 'punctuation', text: line }];
  }
  if (inFence) {
    return [{ kind: 'string', text: line }];
  }
  if (/^#{1,6}\s/.test(trimmed)) {
    return [{ kind: 'keyword', text: line }];
  }
  if (trimmed.startsWith('>')) {
    return [{ kind: 'comment', text: line }];
  }
  const out: CodeToken[] = [];
  let i = 0;
  while (i < line.length) {
    if (line[i] === '`') {
      const end = line.indexOf('`', i + 1);
      if (end > i) {
        pushToken(out, 'string', line.slice(i, end + 1));
        i = end + 1;
        continue;
      }
    }
    pushToken(out, 'plain', line[i]);
    i += 1;
  }
  return out;
}

function tokenizeCssLine(
  line: string,
  state: { inBlockComment: boolean },
): CodeToken[] {
  const out: CodeToken[] = [];
  let i = 0;
  while (i < line.length) {
    if (state.inBlockComment) {
      const close = line.indexOf('*/', i);
      if (close < 0) {
        pushToken(out, 'comment', line.slice(i));
        return out;
      }
      pushToken(out, 'comment', line.slice(i, close + 2));
      state.inBlockComment = false;
      i = close + 2;
      continue;
    }
    if (line[i] === '/' && line[i + 1] === '*') {
      state.inBlockComment = true;
      const close = line.indexOf('*/', i + 2);
      if (close < 0) {
        pushToken(out, 'comment', line.slice(i));
        return out;
      }
      pushToken(out, 'comment', line.slice(i, close + 2));
      state.inBlockComment = false;
      i = close + 2;
      continue;
    }
    const ch = line[i];
    if (ch === '"' || ch === "'") {
      const end = scanQuoted(line, i, ch);
      pushToken(out, 'string', line.slice(i, end));
      i = end;
      continue;
    }
    if (ch === '@' || (ch === '-' && line[i + 1] === '-')) {
      let j = i + 1;
      while (j < line.length && /[A-Za-z0-9_-]/.test(line[j])) j += 1;
      pushToken(out, ch === '@' ? 'keyword' : 'attr', line.slice(i, j));
      i = j;
      continue;
    }
    if (ch === '#' && /[0-9a-fA-F]{3,8}/.test(line.slice(i + 1))) {
      let j = i + 1;
      while (j < line.length && /[0-9a-fA-F]/.test(line[j])) j += 1;
      pushToken(out, 'number', line.slice(i, j));
      i = j;
      continue;
    }
    if (isDigit(ch)) {
      let j = i + 1;
      while (j < line.length && /[0-9.%a-zA-Z]/.test(line[j])) j += 1;
      pushToken(out, 'number', line.slice(i, j));
      i = j;
      continue;
    }
    if (isIdentStart(ch) || ch === '.') {
      let j = i + 1;
      while (j < line.length && /[A-Za-z0-9_-]/.test(line[j])) j += 1;
      const word = line.slice(i, j);
      let look = j;
      while (look < line.length && line[look] === ' ') look += 1;
      if (ch === '.') {
        pushToken(out, 'type', word);
      } else if (line[look] === ':') {
        pushToken(out, 'key', word);
      } else {
        pushToken(out, 'plain', word);
      }
      i = j;
      continue;
    }
    if ('{}():;,'.includes(ch)) {
      pushToken(out, 'punctuation', ch);
      i += 1;
      continue;
    }
    pushToken(out, 'plain', ch);
    i += 1;
  }
  return out;
}

function tokenizeHtmlLine(line: string): CodeToken[] {
  const out: CodeToken[] = [];
  let i = 0;
  while (i < line.length) {
    if (line.startsWith('<!--', i)) {
      const end = line.indexOf('-->', i + 4);
      if (end < 0) {
        pushToken(out, 'comment', line.slice(i));
        break;
      }
      pushToken(out, 'comment', line.slice(i, end + 3));
      i = end + 3;
      continue;
    }
    if (line[i] === '<') {
      const close = line.indexOf('>', i + 1);
      const end = close < 0 ? line.length : close + 1;
      const chunk = line.slice(i, end);
      let k = 0;
      while (k < chunk.length) {
        const c = chunk[k];
        if (c === '<' || c === '>' || c === '/' || c === '=') {
          pushToken(out, 'punctuation', c);
          k += 1;
          continue;
        }
        if (c === '"' || c === "'") {
          const sEnd = scanQuoted(chunk, k, c);
          pushToken(out, 'string', chunk.slice(k, sEnd));
          k = sEnd;
          continue;
        }
        if (isIdentStart(c)) {
          let m = k + 1;
          while (m < chunk.length && /[A-Za-z0-9_:-]/.test(chunk[m])) m += 1;
          const prevNonWs = chunk.slice(0, k).trimEnd();
          const isTag = prevNonWs.endsWith('<') || prevNonWs.endsWith('</');
          pushToken(out, isTag ? 'tag' : 'attr', chunk.slice(k, m));
          k = m;
          continue;
        }
        pushToken(out, 'plain', c);
        k += 1;
      }
      i = end;
      continue;
    }
    pushToken(out, 'plain', line[i]);
    i += 1;
  }
  return out;
}

function tokenizeCodeStyleLine(
  line: string,
  lang: string,
  state: { inBlockComment: boolean },
): CodeToken[] {
  const out: CodeToken[] = [];
  const isRust = lang === 'rust';
  const isPython = lang === 'python';
  const isShell = lang === 'shell' || lang === 'powershell';
  const isSql = lang === 'sql';
  const isJsTs = lang === 'typescript' || lang === 'tsx' || lang === 'javascript' || lang === 'jsx';
  const keywords = isRust
    ? RUST_KEYWORDS
    : isPython
      ? PYTHON_KEYWORDS
      : isJsTs
        ? JS_TS_KEYWORDS
        : GENERIC_KEYWORDS;

  let i = 0;
  while (i < line.length) {
    if (state.inBlockComment) {
      const close = line.indexOf('*/', i);
      if (close < 0) {
        pushToken(out, 'comment', line.slice(i));
        return out;
      }
      pushToken(out, 'comment', line.slice(i, close + 2));
      state.inBlockComment = false;
      i = close + 2;
      continue;
    }
    const ch = line[i];
    const next = line[i + 1] ?? '';

    // Line comments
    if (
      (!isPython && !isShell && ch === '/' && next === '/') ||
      ((isPython || isShell) && ch === '#') ||
      (isSql && ch === '-' && next === '-')
    ) {
      pushToken(out, 'comment', line.slice(i));
      break;
    }
    // Block comments
    if (!isPython && !isShell && ch === '/' && next === '*') {
      state.inBlockComment = true;
      const close = line.indexOf('*/', i + 2);
      if (close < 0) {
        pushToken(out, 'comment', line.slice(i));
        return out;
      }
      pushToken(out, 'comment', line.slice(i, close + 2));
      state.inBlockComment = false;
      i = close + 2;
      continue;
    }
    // Rust attributes #[...]
    if (isRust && ch === '#' && next === '[') {
      const close = line.indexOf(']', i + 2);
      const end = close >= 0 ? close + 1 : line.length;
      pushToken(out, 'attr', line.slice(i, end));
      i = end;
      continue;
    }
    // Strings
    if (ch === '"' || ch === '`' || (ch === "'" && !isRust)) {
      const end = scanQuoted(line, i, ch);
      pushToken(out, 'string', line.slice(i, end));
      i = end;
      continue;
    }
    // Rust char literal vs lifetime ('a)
    if (isRust && ch === "'") {
      if (line[i + 2] === "'" || (line[i + 1] === '\\' && line[i + 3] === "'")) {
        const end = scanQuoted(line, i, "'");
        pushToken(out, 'string', line.slice(i, end));
        i = end;
        continue;
      }
      let j = i + 1;
      while (j < line.length && isIdentPart(line[j])) j += 1;
      pushToken(out, 'attr', line.slice(i, j));
      i = j;
      continue;
    }
    // Numbers
    if (isDigit(ch)) {
      let j = i + 1;
      while (j < line.length && /[0-9a-fA-FxXoObB._]/.test(line[j])) j += 1;
      pushToken(out, 'number', line.slice(i, j));
      i = j;
      continue;
    }
    // Identifiers / Keywords / Types
    if (isIdentStart(ch)) {
      let j = i + 1;
      while (j < line.length && isIdentPart(line[j])) j += 1;
      const word = line.slice(i, j);
      const lookup = isSql ? word.toLowerCase() : word;
      if (keywords.has(lookup)) {
        pushToken(out, 'keyword', word);
      } else if (isRust && RUST_BUILTIN_TYPES.has(word)) {
        pushToken(out, 'type', word);
      } else if (word.length > 1 && word[0] >= 'A' && word[0] <= 'Z' && /[a-z]/.test(word)) {
        pushToken(out, 'type', word);
      } else {
        pushToken(out, 'plain', word);
      }
      i = j;
      continue;
    }
    if ('{}[]().,;:+-*/=<>!&|?'.includes(ch)) {
      pushToken(out, 'punctuation', ch);
      i += 1;
      continue;
    }
    pushToken(out, 'plain', ch);
    i += 1;
  }
  return out;
}

/**
 * Pure, zero-HTML syntax tokenizer for QuickLook Text/Code/Config previews.
 * Renders safely as React `<span>` elements (never `dangerouslySetInnerHTML`) and caps
 * per-token scanning on huge (`<= 2 MiB`) files so first paint stays `< 16 ms`.
 */
export function tokenizeCodeLines(code: string, language?: string | null): CodeLine[] {
  const normalized = code.replace(/\r\n/g, '\n');
  const rawLines = normalized.split('\n');
  const lang = (language ?? 'plaintext').trim().toLowerCase();
  const skipAllHighlight = lang === 'plaintext' || lang === 'batch';

  const blockState = { inBlockComment: false };
  let inMarkdownFence = false;
  let scannedChars = 0;

  return rawLines.map((line, idx) => {
    const lineNumber = idx + 1;
    if (
      skipAllHighlight ||
      idx >= QUICKLOOK_HIGHLIGHT_MAX_LINES ||
      scannedChars >= QUICKLOOK_HIGHLIGHT_MAX_CHARS
    ) {
      return {
        lineNumber,
        tokens: line ? [{ kind: 'plain', text: line }] : [],
      };
    }
    scannedChars += line.length + 1;

    if (!line) {
      return { lineNumber, tokens: [] };
    }

    if (lang === 'json') {
      return { lineNumber, tokens: tokenizeJsonLine(line) };
    }
    if (lang === 'toml' || lang === 'yaml' || lang === 'ini') {
      return { lineNumber, tokens: tokenizeKeyValueLine(line, lang) };
    }
    if (lang === 'markdown') {
      const trimmed = line.trimStart();
      const tokens = tokenizeMarkdownLine(line, inMarkdownFence);
      if (trimmed.startsWith('```')) {
        inMarkdownFence = !inMarkdownFence;
      }
      return { lineNumber, tokens };
    }
    if (lang === 'css') {
      return { lineNumber, tokens: tokenizeCssLine(line, blockState) };
    }
    if (lang === 'html') {
      return { lineNumber, tokens: tokenizeHtmlLine(line) };
    }
    return { lineNumber, tokens: tokenizeCodeStyleLine(line, lang, blockState) };
  });
}
