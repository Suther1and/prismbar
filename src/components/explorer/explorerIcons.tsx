import React from 'react';
import {
  AppsGridIcon,
  BookmarkIcon,
  BriefcaseIcon,
  ClockRecentIcon,
  CloudIcon,
  DesktopMonitorIcon,
  DownloadIcon,
  DriveIcon,
  FileArchiveIcon,
  FileCodeIcon,
  FileDocIcon,
  FileImageIcon,
  FileVideoIcon,
  FolderSvg,
  GlobeSvg,
  HeartIcon,
  HomeIcon,
  MusicNoteIcon,
  StarOutlineIcon,
  TerminalIcon,
  TrashIcon,
} from '../Icons';
import type { ExplorerTabIconKind } from '../../lib/explorerSessionLogic';

export type FavoriteIconId =
  | 'folder'
  | 'desktop'
  | 'download'
  | 'doc'
  | 'image'
  | 'video'
  | 'home'
  | 'clock'
  | 'star'
  | 'code'
  | 'briefcase'
  | 'music'
  | 'archive'
  | 'terminal'
  | 'bookmark'
  | 'heart'
  | 'cloud';

export const FAVORITE_ICON_OPTIONS: ReadonlyArray<{ id: FavoriteIconId; label: string }> = [
  { id: 'folder', label: 'Папка' },
  { id: 'desktop', label: 'Рабочий стол' },
  { id: 'download', label: 'Загрузки' },
  { id: 'doc', label: 'Документы' },
  { id: 'image', label: 'Изображения' },
  { id: 'video', label: 'Видео' },
  { id: 'home', label: 'Домашняя' },
  { id: 'clock', label: 'Недавние' },
  { id: 'star', label: 'Звезда' },
  { id: 'code', label: 'Код' },
  { id: 'briefcase', label: 'Работа' },
  { id: 'music', label: 'Музыка' },
  { id: 'archive', label: 'Архив' },
  { id: 'terminal', label: 'Терминал' },
  { id: 'bookmark', label: 'Закладка' },
  { id: 'heart', label: 'Избранное' },
  { id: 'cloud', label: 'Облако' },
];

export const FAVORITE_COLOR_SWATCHES: ReadonlyArray<{ id: string; label: string; color: string }> = [
  { id: 'crimson', label: 'Красный', color: '#e5484d' },
  { id: 'terracotta', label: 'Терракота', color: '#d95826' },
  { id: 'orange', label: 'Оранжевый', color: '#eb8a34' },
  { id: 'amber', label: 'Янтарный', color: '#d9912b' },
  { id: 'gold', label: 'Золотой', color: '#d9c142' },
  { id: 'lime', label: 'Лайм', color: '#84c93b' },
  { id: 'emerald', label: 'Изумрудный', color: '#2ea06b' },
  { id: 'mint', label: 'Мятный', color: '#2ec4a6' },
  { id: 'cyan', label: 'Бирюзовый', color: '#2eb8cf' },
  { id: 'sky', label: 'Небесный', color: '#38bdf8' },
  { id: 'blue', label: 'Синий', color: '#4f7cff' },
  { id: 'indigo', label: 'Индиго', color: '#7467f0' },
  { id: 'violet', label: 'Фиолетовый', color: '#9b7bf7' },
  { id: 'orchid', label: 'Пурпурный', color: '#cf6ee8' },
  { id: 'rose', label: 'Розовый', color: '#e05a7a' },
  { id: 'slate', label: 'Серый', color: '#94a3b8' },
];

export function defaultFavoriteIconForKind(kind?: string | null): FavoriteIconId {
  switch (kind?.toLowerCase()) {
    case 'recent':
      return 'clock';
    case 'desktop':
      return 'desktop';
    case 'downloads':
      return 'download';
    case 'documents':
      return 'doc';
    case 'pictures':
      return 'image';
    case 'videos':
      return 'video';
    case 'home':
      return 'home';
    default:
      return 'folder';
  }
}

export function renderFavoriteIcon(
  iconId?: string | null,
  className = 'ic14',
  color?: string | null,
): React.ReactNode {
  const icon = (() => {
    switch (iconId) {
      case 'desktop':
        return <DesktopMonitorIcon className={className} />;
      case 'download':
        return <DownloadIcon className={className} />;
      case 'doc':
        return <FileDocIcon className={className} />;
      case 'image':
        return <FileImageIcon className={className} />;
      case 'video':
        return <FileVideoIcon className={className} />;
      case 'home':
        return <HomeIcon className={className} />;
      case 'clock':
        return <ClockRecentIcon className={className} />;
      case 'star':
        return <StarOutlineIcon className={className} />;
      case 'code':
        return <FileCodeIcon className={className} />;
      case 'briefcase':
        return <BriefcaseIcon className={className} />;
      case 'music':
        return <MusicNoteIcon className={className} />;
      case 'archive':
        return <FileArchiveIcon className={className} />;
      case 'terminal':
        return <TerminalIcon className={className} />;
      case 'bookmark':
        return <BookmarkIcon className={className} />;
      case 'heart':
        return <HeartIcon className={className} />;
      case 'cloud':
        return <CloudIcon className={className} />;
      case 'folder':
      default:
        return <FolderSvg className={className} color={color || undefined} />;
    }
  })();

  if (color && iconId && iconId !== 'folder') {
    return (
      <span className="exp-fav-icon-tint" style={{ color }}>
        {icon}
      </span>
    );
  }
  return icon;
}

const TagOutlineGlyph: React.FC<{ className?: string }> = ({ className = 'ic14' }) => (
  <svg
    className={className}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.75"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d="M20.59 13.41l-7.17 7.17a2 2 0 0 1-2.83 0L3 13V4a1 1 0 0 1 1-1h9l7.59 7.59a2 2 0 0 1 0 2.82z" />
    <circle cx="8" cy="8" r="1.25" fill="currentColor" stroke="none" />
  </svg>
);

export function renderExplorerTabIcon(
  iconKind: ExplorerTabIconKind,
  className = 'ic14',
  color?: string | null,
  customIconId?: string | null,
): React.ReactNode {
  if (iconKind === 'folder' && customIconId && customIconId !== 'folder') {
    return renderFavoriteIcon(customIconId, className, color);
  }
  const icon = (() => {
    switch (iconKind) {
      case 'newtab':
        return <AppsGridIcon className={className} />;
      case 'desktop':
        return <DesktopMonitorIcon className={className} />;
      case 'downloads':
        return <DownloadIcon className={className} />;
      case 'documents':
        return <FileDocIcon className={className} />;
      case 'pictures':
        return <FileImageIcon className={className} />;
      case 'music':
        return <MusicNoteIcon className={className} />;
      case 'videos':
        return <FileVideoIcon className={className} />;
      case 'home':
        return <HomeIcon className={className} />;
      case 'drive':
        return <DriveIcon className={className} />;
      case 'recent':
        return <ClockRecentIcon className={className} />;
      case 'trash':
        return <TrashIcon className={className} />;
      case 'network':
        return <GlobeSvg className={className} />;
      case 'tag':
        return <TagOutlineGlyph className={className} />;
      case 'folder':
      default:
        return <FolderSvg className={className} color={color || undefined} />;
    }
  })();

  if (color && iconKind !== 'folder') {
    return (
      <span className="exp-tab-icon-tint" style={{ color }}>
        {icon}
      </span>
    );
  }
  return icon;
}

export type FileIconKind =
  | 'folder'
  | 'pdf'
  | 'spreadsheet'
  | 'csv'
  | 'markdown'
  | 'word'
  | 'presentation'
  | 'text'
  | 'data'
  | 'code'
  | 'image'
  | 'video'
  | 'audio'
  | 'archive'
  | 'app'
  | 'document'
  | 'file';

const PDF_EXTS = new Set(['pdf']);
const SPREADSHEET_EXTS = new Set(['xlsx', 'xls', 'xlsm', 'xlsb', 'xltx', 'ods', 'numbers']);
const CSV_EXTS = new Set(['csv', 'tsv', 'parquet', 'sqlite', 'sqlite3', 'db']);
const MARKDOWN_EXTS = new Set(['md', 'mdx', 'markdown', 'mkd']);
const WORD_EXTS = new Set(['doc', 'docx', 'docm', 'odt', 'rtf', 'pages']);
const PRESENTATION_EXTS = new Set(['ppt', 'pptx', 'pptm', 'odp', 'key']);
const TEXT_EXTS = new Set([
  'txt',
  'log',
  'ini',
  'cfg',
  'conf',
  'env',
  'nfo',
  'srt',
  'vtt',
  'sub',
  'license',
  'readme',
]);
const DATA_EXTS = new Set(['json', 'jsonc', 'json5', 'yaml', 'yml', 'toml', 'xml', 'plist']);
const CODE_EXTS = new Set([
  'ts',
  'tsx',
  'js',
  'jsx',
  'mjs',
  'cjs',
  'rs',
  'py',
  'pyw',
  'go',
  'c',
  'cc',
  'cpp',
  'cxx',
  'h',
  'hpp',
  'cs',
  'java',
  'kt',
  'kts',
  'swift',
  'rb',
  'php',
  'html',
  'htm',
  'css',
  'scss',
  'sass',
  'less',
  'sql',
  'sh',
  'bash',
  'zsh',
  'fish',
  'ps1',
  'psm1',
  'bat',
  'cmd',
  'vue',
  'svelte',
  'astro',
  'lua',
  'zig',
  'dart',
  'r',
  'gradle',
  'cmake',
]);
const IMAGE_EXTS = new Set([
  'png',
  'jpg',
  'jpeg',
  'webp',
  'gif',
  'svg',
  'bmp',
  'ico',
  'avif',
  'heic',
  'heif',
  'tif',
  'tiff',
  'psd',
  'ai',
  'fig',
  'raw',
  'cr2',
  'nef',
]);
const VIDEO_EXTS = new Set(['mp4', 'mkv', 'mov', 'avi', 'webm', 'wmv', 'm4v', 'flv', 'mpeg', 'mpg']);
const AUDIO_EXTS = new Set(['mp3', 'wav', 'flac', 'ogg', 'aac', 'm4a', 'opus', 'wma', 'aiff']);
const ARCHIVE_EXTS = new Set(['zip', 'rar', '7z', 'tar', 'gz', 'tgz', 'bz2', 'xz', 'iso', 'cab', 'zst']);
const APP_EXTS = new Set(['exe', 'msi', 'msix', 'appx', 'lnk', 'app', 'dmg', 'apk', 'deb', 'rpm']);

const EXTENSIONLESS_BASENAMES: Record<string, FileIconKind> = {
  dockerfile: 'code',
  makefile: 'code',
  cmakelists: 'code',
  vagrantfile: 'code',
  readme: 'markdown',
  license: 'text',
  copying: 'text',
  changelog: 'markdown',
  '.env': 'text',
  '.gitignore': 'text',
  '.gitattributes': 'text',
  '.editorconfig': 'text',
};

function extractNormalizedExtension(extensionOrName?: string | null): {
  ext: string;
  base: string;
} {
  if (!extensionOrName) return { ext: '', base: '' };
  const trimmed = extensionOrName.trim();
  if (!trimmed) return { ext: '', base: '' };
  const slashIdx = Math.max(trimmed.lastIndexOf('\\'), trimmed.lastIndexOf('/'));
  const segment = slashIdx >= 0 ? trimmed.slice(slashIdx + 1) : trimmed;
  const lower = segment.toLowerCase();
  if (!lower.includes('.')) {
    return { ext: lower, base: lower };
  }
  if (lower.startsWith('.') && lower.indexOf('.', 1) === -1) {
    return { ext: lower.slice(1), base: lower };
  }
  const dotIdx = lower.lastIndexOf('.');
  return {
    ext: dotIdx >= 0 ? lower.slice(dotIdx + 1) : '',
    base: lower,
  };
}

export function resolveFileIconKind(
  category: string,
  isDir: boolean,
  extensionOrName?: string | null,
): FileIconKind {
  if (isDir || category === 'folder') {
    return 'folder';
  }
  const { ext, base } = extractNormalizedExtension(extensionOrName);
  if (base && EXTENSIONLESS_BASENAMES[base]) {
    return EXTENSIONLESS_BASENAMES[base];
  }
  if (ext) {
    if (PDF_EXTS.has(ext)) return 'pdf';
    if (SPREADSHEET_EXTS.has(ext)) return 'spreadsheet';
    if (CSV_EXTS.has(ext)) return 'csv';
    if (MARKDOWN_EXTS.has(ext)) return 'markdown';
    if (WORD_EXTS.has(ext)) return 'word';
    if (PRESENTATION_EXTS.has(ext)) return 'presentation';
    if (TEXT_EXTS.has(ext)) return 'text';
    if (DATA_EXTS.has(ext)) return 'data';
    if (CODE_EXTS.has(ext)) return 'code';
    if (IMAGE_EXTS.has(ext)) return 'image';
    if (VIDEO_EXTS.has(ext)) return 'video';
    if (AUDIO_EXTS.has(ext)) return 'audio';
    if (ARCHIVE_EXTS.has(ext)) return 'archive';
    if (APP_EXTS.has(ext)) return 'app';
  }
  switch (category) {
    case 'image':
      return 'image';
    case 'video':
      return 'video';
    case 'audio':
      return 'audio';
    case 'code':
      return 'code';
    case 'archive':
      return 'archive';
    case 'document':
      return 'document';
    case 'app':
      return 'app';
    default:
      return 'file';
  }
}

export function formatGridExtensionBadge(
  extensionOrName?: string | null,
  isDir = false,
): string | null {
  if (isDir) return null;
  const { ext } = extractNormalizedExtension(extensionOrName);
  if (!ext || ext.length > 5 || !/^[a-z0-9]+$/i.test(ext)) return null;
  return ext.toUpperCase();
}

const SHEET_OUTLINE_PATH =
  'M14 2.5H6.5A2 2 0 0 0 4.5 4.5v15a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2V8Z';

interface FileGlyphProps {
  className: string;
}

const PdfFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="pdf"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d={SHEET_OUTLINE_PATH} fill="currentColor" fillOpacity="0.12" />
    <polygon points="14 2.5 14 8 19.5 8" fill="currentColor" fillOpacity="0.24" stroke="none" />
    <polyline points="14 2.5 14 8 19.5 8" />
    <path
      d="M8.3 2.5v8l1.85-1.45L12 10.5v-8"
      fill="currentColor"
      fillOpacity="0.46"
      strokeWidth="1.35"
    />
    <rect
      x="7.6"
      y="14.4"
      width="8.8"
      height="3.2"
      rx="1"
      fill="currentColor"
      fillOpacity="0.88"
      stroke="none"
    />
  </svg>
);

const SpreadsheetFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="spreadsheet"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d={SHEET_OUTLINE_PATH} fill="currentColor" fillOpacity="0.12" />
    <polygon points="14 2.5 14 8 19.5 8" fill="currentColor" fillOpacity="0.24" stroke="none" />
    <polyline points="14 2.5 14 8 19.5 8" />
    <rect
      x="7.6"
      y="10.8"
      width="8.8"
      height="2.5"
      rx="0.5"
      fill="currentColor"
      fillOpacity="0.36"
      stroke="none"
    />
    <rect x="7.6" y="10.8" width="8.8" height="7.4" rx="1.1" strokeWidth="1.35" />
    <line x1="7.6" y1="14.5" x2="16.4" y2="14.5" strokeWidth="1.25" />
    <line x1="11.6" y1="10.8" x2="11.6" y2="18.2" strokeWidth="1.25" />
  </svg>
);

const CsvFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="csv"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d={SHEET_OUTLINE_PATH} fill="currentColor" fillOpacity="0.11" />
    <polygon points="14 2.5 14 8 19.5 8" fill="currentColor" fillOpacity="0.22" stroke="none" />
    <polyline points="14 2.5 14 8 19.5 8" />
    <line x1="7.8" y1="11.4" x2="10.4" y2="11.4" strokeWidth="1.5" />
    <line x1="12.6" y1="11.4" x2="16.2" y2="11.4" strokeWidth="1.5" />
    <line x1="7.8" y1="14.6" x2="10.4" y2="14.6" strokeWidth="1.5" />
    <line x1="12.6" y1="14.6" x2="16.2" y2="14.6" strokeWidth="1.5" />
    <line x1="7.8" y1="17.8" x2="10.4" y2="17.8" strokeWidth="1.5" />
    <line x1="12.6" y1="17.8" x2="14.8" y2="17.8" strokeWidth="1.5" />
  </svg>
);

const MarkdownFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="markdown"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d={SHEET_OUTLINE_PATH} fill="currentColor" fillOpacity="0.13" />
    <polygon points="14 2.5 14 8 19.5 8" fill="currentColor" fillOpacity="0.25" stroke="none" />
    <polyline points="14 2.5 14 8 19.5 8" />
    <line x1="7.8" y1="8.1" x2="11.2" y2="8.1" strokeWidth="1.4" />
    <path d="M7.8 17.6V11.6L12 15.6l4.2-4v6" strokeWidth="1.75" />
  </svg>
);

const WordFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="word"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d={SHEET_OUTLINE_PATH} fill="currentColor" fillOpacity="0.12" />
    <polygon points="14 2.5 14 8 19.5 8" fill="currentColor" fillOpacity="0.24" stroke="none" />
    <polyline points="14 2.5 14 8 19.5 8" />
    <rect
      x="7.8"
      y="9.8"
      width="5.2"
      height="2"
      rx="0.7"
      fill="currentColor"
      fillOpacity="0.9"
      stroke="none"
    />
    <line x1="7.8" y1="14.2" x2="16.2" y2="14.2" strokeWidth="1.45" />
    <line x1="7.8" y1="17.4" x2="14" y2="17.4" strokeWidth="1.45" />
  </svg>
);

const PresentationFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="presentation"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect
      x="3.2"
      y="4.5"
      width="17.6"
      height="12.2"
      rx="2.2"
      fill="currentColor"
      fillOpacity="0.12"
    />
    <line x1="12" y1="16.7" x2="12" y2="20" />
    <line x1="8.5" y1="20" x2="15.5" y2="20" />
    <line x1="8" y1="13.4" x2="8" y2="11" strokeWidth="1.75" />
    <line x1="12" y1="13.4" x2="12" y2="8.6" strokeWidth="1.75" />
    <line x1="16" y1="13.4" x2="16" y2="10" strokeWidth="1.75" />
  </svg>
);

const TextFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="text"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.55"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect
      x="4.8"
      y="3"
      width="14.4"
      height="18"
      rx="2.2"
      fill="currentColor"
      fillOpacity="0.07"
    />
    <line x1="8.2" y1="8.6" x2="15.8" y2="8.6" strokeWidth="1.45" />
    <line x1="8.2" y1="12.1" x2="15.8" y2="12.1" strokeWidth="1.45" />
    <line x1="8.2" y1="15.6" x2="13.2" y2="15.6" strokeWidth="1.45" />
  </svg>
);

const DataFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="data"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d={SHEET_OUTLINE_PATH} fill="currentColor" fillOpacity="0.11" />
    <polygon points="14 2.5 14 8 19.5 8" fill="currentColor" fillOpacity="0.22" stroke="none" />
    <polyline points="14 2.5 14 8 19.5 8" />
    <path
      d="M10.4 11.2c-1 0-1.3.5-1.3 1.3v1.1c0 .6-.4 1-.9 1 .5 0 .9.4.9 1v1.1c0 .8.3 1.3 1.3 1.3"
      strokeWidth="1.45"
    />
    <path
      d="M13.6 11.2c1 0 1.3.5 1.3 1.3v1.1c0 .6.4 1 .9 1-.5 0-.9.4-.9 1v1.1c0 .8-.3 1.3-1.3 1.3"
      strokeWidth="1.45"
    />
  </svg>
);

const CodeFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="code"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect
      x="3.2"
      y="4.2"
      width="17.6"
      height="15.6"
      rx="2.6"
      fill="currentColor"
      fillOpacity="0.11"
    />
    <polyline points="9.2 9.4 6.6 12 9.2 14.6" strokeWidth="1.6" />
    <polyline points="14.8 9.4 17.4 12 14.8 14.6" strokeWidth="1.6" />
    <line x1="13" y1="8.4" x2="11" y2="15.6" strokeWidth="1.5" />
  </svg>
);

const ImageFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="image"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect
      x="3.5"
      y="4"
      width="17"
      height="16"
      rx="2.5"
      fill="currentColor"
      fillOpacity="0.11"
    />
    <circle cx="8.8" cy="9.2" r="1.4" fill="currentColor" stroke="none" />
    <path
      d="M20.5 16.5 15.5 11.2 7.5 19.5h10.5a2.5 2.5 0 0 0 2.5-2.5Z"
      fill="currentColor"
      fillOpacity="0.24"
      stroke="none"
    />
    <polyline points="20.5 16 15.5 11 7 19.5" />
  </svg>
);

const VideoFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="video"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect
      x="3.2"
      y="4.5"
      width="17.6"
      height="15"
      rx="2.5"
      fill="currentColor"
      fillOpacity="0.11"
    />
    <polygon
      points="10 9 16 12 10 15"
      fill="currentColor"
      fillOpacity="0.36"
      strokeWidth="1.5"
    />
  </svg>
);

const AudioFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="audio"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d="M9.5 17V6.2L19.5 4.2v10.8" />
    <circle cx="7" cy="17" r="2.5" fill="currentColor" fillOpacity="0.28" />
    <circle cx="17" cy="15" r="2.5" fill="currentColor" fillOpacity="0.28" />
  </svg>
);

const ArchiveFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="archive"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect
      x="4"
      y="3.5"
      width="16"
      height="17"
      rx="2.5"
      fill="currentColor"
      fillOpacity="0.11"
    />
    <line x1="12" y1="3.5" x2="12" y2="14.5" />
    <line x1="10" y1="7" x2="12" y2="7" />
    <line x1="12" y1="10" x2="14" y2="10" />
    <line x1="10" y1="13" x2="12" y2="13" />
    <rect
      x="9.8"
      y="14.5"
      width="4.4"
      height="3.2"
      rx="0.9"
      fill="currentColor"
      fillOpacity="0.34"
    />
  </svg>
);

const AppFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="app"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <rect
      x="3.5"
      y="4.5"
      width="17"
      height="15"
      rx="2.5"
      fill="currentColor"
      fillOpacity="0.1"
    />
    <path
      d="M6 4.5h12a2.5 2.5 0 0 1 2.5 2.5v2.5h-17V7A2.5 2.5 0 0 1 6 4.5Z"
      fill="currentColor"
      fillOpacity="0.24"
      stroke="none"
    />
    <line x1="3.5" y1="9.5" x2="20.5" y2="9.5" />
    <polyline points="8.5 13 11 15 8.5 17" />
    <line x1="13" y1="17" x2="16" y2="17" />
  </svg>
);

const DocumentFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="document"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d={SHEET_OUTLINE_PATH} fill="currentColor" fillOpacity="0.1" />
    <polygon points="14 2.5 14 8 19.5 8" fill="currentColor" fillOpacity="0.2" stroke="none" />
    <polyline points="14 2.5 14 8 19.5 8" />
    <line x1="8.2" y1="12.8" x2="15.8" y2="12.8" strokeWidth="1.45" />
    <line x1="8.2" y1="16.4" x2="13.6" y2="16.4" strokeWidth="1.45" />
  </svg>
);

const GenericFileGlyph: React.FC<FileGlyphProps> = ({ className }) => (
  <svg
    className={className}
    data-file-kind="file"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.55"
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d={SHEET_OUTLINE_PATH} fill="currentColor" fillOpacity="0.06" />
    <polyline points="14 2.5 14 8 19.5 8" />
  </svg>
);

export function renderFileCategoryIcon(
  category: string,
  isDir: boolean,
  className = 'ic16',
  extensionOrName?: string | null,
): React.ReactNode {
  const kind = resolveFileIconKind(category, isDir, extensionOrName);
  switch (kind) {
    case 'folder':
      return <FolderSvg className={className} />;
    case 'pdf':
      return <PdfFileGlyph className={className} />;
    case 'spreadsheet':
      return <SpreadsheetFileGlyph className={className} />;
    case 'csv':
      return <CsvFileGlyph className={className} />;
    case 'markdown':
      return <MarkdownFileGlyph className={className} />;
    case 'word':
      return <WordFileGlyph className={className} />;
    case 'presentation':
      return <PresentationFileGlyph className={className} />;
    case 'text':
      return <TextFileGlyph className={className} />;
    case 'data':
      return <DataFileGlyph className={className} />;
    case 'code':
      return <CodeFileGlyph className={className} />;
    case 'image':
      return <ImageFileGlyph className={className} />;
    case 'video':
      return <VideoFileGlyph className={className} />;
    case 'audio':
      return <AudioFileGlyph className={className} />;
    case 'archive':
      return <ArchiveFileGlyph className={className} />;
    case 'app':
      return <AppFileGlyph className={className} />;
    case 'document':
      return <DocumentFileGlyph className={className} />;
    case 'file':
    default:
      return <GenericFileGlyph className={className} />;
  }
}
