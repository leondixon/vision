import type { TranscriptDetailMode } from '../../types';

const platform =
  typeof window !== 'undefined'
    ? (window.clankers?.platform ?? (/mac/i.test(navigator.platform) ? 'darwin' : 'other'))
    : 'other';

export const isMac = platform === 'darwin';
export const isWin = platform === 'win32';
export const isElectron = typeof window !== 'undefined' && Boolean(window.clankers?.isElectron);

export function shortcut(key: string): string {
  return isMac ? `⌘${key}` : `Ctrl+${key}`;
}

export const TRANSCRIPT_MODE_LABELS: Record<TranscriptDetailMode, string> = {
  normal: 'Normal',
  thinking: 'Thinking',
  verbose: 'Verbose'
};
