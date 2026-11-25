import React from 'react';

export interface TaskManagerIconProps {
  size?: number;
  className?: string;
}

function sizeAttrs(size: number | undefined, className: string | undefined, fallback: number) {
  const px = size ?? (className ? undefined : fallback);
  return px !== undefined ? { width: px, height: px } : {};
}

export const GenericProcessGlyph: React.FC<TaskManagerIconProps> = ({ size, className }) => (
  <svg
    {...sizeAttrs(size, className, 14)}
    className={className}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    aria-hidden="true"
  >
    <rect x="4" y="4" width="16" height="16" rx="3.5" />
    <circle cx="12" cy="12" r="2.2" />
  </svg>
);

export const ShieldGlyph: React.FC<TaskManagerIconProps> = ({ size, className }) => (
  <svg
    {...sizeAttrs(size, className, 14)}
    className={className}
    viewBox="0 0 16 16"
    fill="none"
    aria-hidden="true"
  >
    <path
      d="M8 2L13 4V8.1C13 11 10.9 13.1 8 14C5.1 13.1 3 11 3 8.1V4L8 2Z"
      stroke="currentColor"
      strokeWidth="1.4"
      strokeLinejoin="round"
    />
  </svg>
);

export const RefreshGlyph: React.FC<TaskManagerIconProps> = ({ size, className }) => (
  <svg
    {...sizeAttrs(size, className, 13)}
    className={className}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.7"
    aria-hidden="true"
  >
    <polyline points="23 4 23 10 17 10" strokeLinecap="round" strokeLinejoin="round" />
    <path d="M20.49 15a9 9 0 1 1-2.12-9.36L23 10" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

export const FolderGlyph: React.FC<TaskManagerIconProps> = ({ size, className }) => (
  <svg
    {...sizeAttrs(size, className, 13)}
    className={className}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.7"
    aria-hidden="true"
  >
    <path
      d="M3 6a2 2 0 0 1 2-2h4.6l2 2.4H19a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6z"
      strokeLinejoin="round"
    />
  </svg>
);

export const CopyGlyph: React.FC<TaskManagerIconProps> = ({ size, className }) => (
  <svg
    {...sizeAttrs(size, className, 14)}
    className={className}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.7"
    aria-hidden="true"
  >
    <rect x="9" y="9" width="11" height="11" rx="2" />
    <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
  </svg>
);

export const PowerGlyph: React.FC<TaskManagerIconProps> = ({ size, className }) => (
  <svg
    {...sizeAttrs(size, className, 14)}
    className={className}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth="1.6"
    aria-hidden="true"
  >
    <path d="M12 2v10" strokeLinecap="round" />
    <path d="M18.4 6.6a9 9 0 1 1-12.77.04" strokeLinecap="round" />
  </svg>
);
