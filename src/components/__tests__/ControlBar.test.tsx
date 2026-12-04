import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, act } from '@testing-library/react';
import { ControlBar } from '../ControlBar';
import type { AppView } from '../../lib/nav';

vi.mock('../../lib/window-chrome', () => ({
  handleDragStart: vi.fn(),
  closeWindow: vi.fn(),
}));

function setup(over: Partial<React.ComponentProps<typeof ControlBar>> = {}) {
  const props = {
    identity: <span>Claude Code</span>,
    view: 'usage' as AppView,
    onView: vi.fn(),
    onRefresh: vi.fn().mockResolvedValue(undefined),
    refreshLabel: 'Refresh usage',
    expanded: false,
    onToggleExpand: vi.fn(),
    onClose: vi.fn(),
    ...over,
  };
  render(<ControlBar {...props} />);
  return props;
}

const labels = () => screen.getAllByRole('button').map((b) => b.getAttribute('aria-label'));

describe('ControlBar', () => {
  it('renders the icon cluster in the fixed order Accounts, Settings, Refresh, Expand, Close', () => {
    setup();
    expect(labels()).toEqual(['Accounts', 'Settings', 'Refresh', 'Expand', 'Close']);
  });

  it('shows Collapse in place of Expand when expanded', () => {
    setup({ expanded: true });
    expect(labels()).toEqual(['Accounts', 'Settings', 'Refresh', 'Collapse', 'Close']);
  });

  it('lights the icon of the open view', () => {
    setup({ view: 'accounts' });
    expect(screen.getByRole('button', { name: 'Accounts' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: 'Settings' })).toHaveAttribute('aria-pressed', 'false');
  });

  it('opens a view from an unlit icon', () => {
    const p = setup({ view: 'usage' });
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    expect(p.onView).toHaveBeenCalledWith('settings');
  });

  it('clicking a lit icon returns to usage', () => {
    const p = setup({ view: 'settings' });
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    expect(p.onView).toHaveBeenCalledWith('usage');
  });

  it('calls the expand and close handlers', () => {
    const p = setup();
    fireEvent.click(screen.getByRole('button', { name: 'Expand' }));
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(p.onToggleExpand).toHaveBeenCalledTimes(1);
    expect(p.onClose).toHaveBeenCalledTimes(1);
  });

  it('refresh shows busy then clears; a rejected refresh shows the error', async () => {
    let reject!: (e: unknown) => void;
    const pending = new Promise<void>((_, rej) => {
      reject = rej;
    });
    setup({ onRefresh: vi.fn().mockReturnValue(pending) });
    const btn = screen.getByRole('button', { name: 'Refresh' });
    fireEvent.click(btn);
    expect(btn).toHaveAttribute('aria-busy', 'true');
    expect(btn).toBeDisabled();

    await act(async () => {
      reject(new Error('boom'));
      await pending.catch(() => {});
    });
    expect(btn).toHaveAttribute('aria-busy', 'false');
    expect(btn).not.toBeDisabled();
    expect(screen.getByRole('status')).toHaveTextContent('boom');
  });

  it('shows a string rejection as the error text', async () => {
    setup({ onRefresh: vi.fn().mockRejectedValue('network down') });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    });
    expect(screen.getByRole('status')).toHaveTextContent('network down');
  });

  it('clears the error on the next successful refresh', async () => {
    const onRefresh = vi.fn().mockRejectedValueOnce(new Error('boom')).mockResolvedValue(undefined);
    setup({ onRefresh });
    const btn = screen.getByRole('button', { name: 'Refresh' });
    await act(async () => {
      fireEvent.click(btn);
    });
    expect(screen.getByRole('status')).toHaveTextContent('boom');
    await act(async () => {
      fireEvent.click(btn);
    });
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('starts a window drag from the bar only when dragRegion is set', async () => {
    const { handleDragStart } = await import('../../lib/window-chrome');
    setup({ dragRegion: true });
    fireEvent.pointerDown(screen.getByText('Claude Code'));
    expect(handleDragStart).toHaveBeenCalledTimes(1);
  });
});
