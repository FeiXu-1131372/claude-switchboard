import { useState, type ReactNode } from 'react';
import { motion } from 'framer-motion';
import { IconButton } from './ui/IconButton';
import {
  IconAccounts,
  IconCollapse,
  IconExpand,
  IconRefresh,
  IconSettings,
  X,
} from '../lib/icons';
import type { AppView } from '../lib/nav';
import { handleDragStart } from '../lib/window-chrome';

interface ControlBarProps {
  /** Left side: what the bar is showing (tool name, account, view title). */
  identity: ReactNode;
  view: AppView;
  onView: (v: AppView) => void;
  onRefresh: () => Promise<void>;
  /** Tooltip for the Refresh button, e.g. which tool it refreshes. */
  refreshLabel: string;
  expanded: boolean;
  onToggleExpand: () => void;
  onClose: () => void;
  /** Make the bar's empty space drag the window. */
  dragRegion?: boolean;
}

const LIT = 'bg-[var(--color-accent-dim)] text-[color:var(--color-accent-text)]';

function errorText(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === 'string') return err;
  return 'Refresh failed';
}

/**
 * The one window control bar: identity on the left, then
 * Accounts · Settings | Refresh · Expand/Collapse · Close, always in that order.
 * Accounts and Settings toggle their view; a lit icon returns to usage.
 */
export function ControlBar({
  identity,
  view,
  onView,
  onRefresh,
  refreshLabel,
  expanded,
  onToggleExpand,
  onClose,
  dragRegion = false,
}: ControlBarProps) {
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleRefresh() {
    if (refreshing) return;
    setRefreshing(true);
    setError(null);
    try {
      await onRefresh();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setRefreshing(false);
    }
  }

  const toggle = (target: Exclude<AppView, 'usage'>) => onView(view === target ? 'usage' : target);

  return (
    <div>
      <div
        onPointerDown={dragRegion ? handleDragStart : undefined}
        className="flex items-center gap-[var(--space-sm)] px-[var(--space-md)]"
        style={{ height: 'var(--shell-header-height)' }}
      >
        <div className="flex-1 min-w-0">{identity}</div>
        <div className="flex items-center gap-[var(--space-2xs)]">
          <IconButton
            label="Accounts"
            aria-pressed={view === 'accounts'}
            className={view === 'accounts' ? LIT : ''}
            onClick={() => toggle('accounts')}
          >
            <IconAccounts size={13} />
          </IconButton>
          <IconButton
            label="Settings"
            aria-pressed={view === 'settings'}
            className={view === 'settings' ? LIT : ''}
            onClick={() => toggle('settings')}
          >
            <IconSettings size={13} />
          </IconButton>
          <span
            aria-hidden="true"
            className="mx-[var(--space-xs)] h-[16px] w-px bg-[var(--color-rule)]"
          />
          <IconButton
            label="Refresh"
            title={refreshLabel}
            aria-busy={refreshing}
            disabled={refreshing}
            onClick={handleRefresh}
          >
            <motion.span
              animate={refreshing ? { rotate: 360 } : { rotate: 0 }}
              transition={
                refreshing
                  ? { duration: 0.7, ease: 'linear', repeat: Infinity }
                  : { duration: 0.2 }
              }
              style={{ display: 'inline-flex' }}
            >
              <IconRefresh size={13} />
            </motion.span>
          </IconButton>
          <IconButton label={expanded ? 'Collapse' : 'Expand'} onClick={onToggleExpand}>
            {expanded ? <IconCollapse size={13} /> : <IconExpand size={13} />}
          </IconButton>
          <IconButton label="Close" onClick={onClose}>
            <X size={13} />
          </IconButton>
        </div>
      </div>
      {error && (
        <p
          role="status"
          className="px-[var(--space-md)] pb-[var(--space-xs)] text-[length:var(--text-micro)] leading-[var(--leading-micro)] text-[color:var(--color-warn-text)]"
        >
          {error}
        </p>
      )}
    </div>
  );
}
