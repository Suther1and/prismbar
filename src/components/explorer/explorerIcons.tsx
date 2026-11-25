import React from 'react';
import {
  FileArchiveIcon,
  FileAudioIcon,
  FileCodeIcon,
  FileDocIcon,
  FileExeIcon,
  FileImageIcon,
  FileSvg,
  FileVideoIcon,
  FolderSvg,
} from '../Icons';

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
