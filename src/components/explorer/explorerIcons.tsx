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
  FileAudioIcon,
  FileCodeIcon,
  FileDocIcon,
  FileExeIcon,
  FileImageIcon,
  FileSvg,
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
  { id: 'terracotta', label: 'Терракота', color: '#d95826' },
  { id: 'amber', label: 'Янтарный', color: '#d9912b' },
  { id: 'emerald', label: 'Изумрудный', color: '#2ea06b' },
  { id: 'sky', label: 'Небесный', color: '#38bdf8' },
  { id: 'violet', label: 'Фиолетовый', color: '#9b7bf7' },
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

export function renderFileCategoryIcon(
  category: string,
  isDir: boolean,
  className = 'ic16',
): React.ReactNode {
  if (isDir || category === 'folder') {
    return <FolderSvg className={className} />;
  }
  switch (category) {
    case 'image':
      return <FileImageIcon className={className} />;
    case 'video':
      return <FileVideoIcon className={className} />;
    case 'audio':
      return <FileAudioIcon className={className} />;
    case 'code':
      return <FileCodeIcon className={className} />;
    case 'archive':
      return <FileArchiveIcon className={className} />;
    case 'document':
      return <FileDocIcon className={className} />;
    case 'app':
      return <FileExeIcon className={className} />;
    default:
      return <FileSvg className={className} />;
  }
}
