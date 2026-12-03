import { render, screen, fireEvent } from '@testing-library/react';
import { describe, it, expect, vi } from 'vitest';
import type { Provider } from '../../lib/generated/bindings';
import { ProviderRow } from '../ProviderRow';

function glm(): Provider {
  return {
    id: 'p1',
    name: 'GLM',
    kind: 'third_party',
    base_url: 'https://api.z.ai/api/anthropic',
    auth_token: 'tok',
    env: { ANTHROPIC_MODEL: 'glm-5.2' },
    extra_args: [],
    preset_id: 'glm',
    sort_index: 1,
    bridge_json: { kind: null, gitlab_url: null, gateway_url: null, models: null, default_model: null },
    has_pat: false,
  };
}

function official(): Provider {
  return {
    id: 'official',
    name: 'Anthropic (official)',
    kind: 'official',
    base_url: null,
    auth_token: null,
    env: {},
    extra_args: [],
    preset_id: null,
    sort_index: 0,
    bridge_json: { kind: null, gitlab_url: null, gateway_url: null, models: null, default_model: null },
    has_pat: false,
  };
}

function bridge(): Provider {
  return {
    id: 'gl',
    name: 'GitLab Duo',
    kind: 'third_party',
    base_url: null,
    auth_token: null,
    env: { ANTHROPIC_MODEL: 'gitlab-sonnet-5-5' },
    extra_args: [],
    preset_id: 'gitlab_duo',
    sort_index: 2,
    bridge_json: {
      kind: 'gitlab_duo',
      gitlab_url: 'https://gitlab.com',
      gateway_url: null,
      models: ['claude-opus-5', 'claude-sonnet-5-5'],
      default_model: 'claude-sonnet-5-5',
    },
    has_pat: true,
  };
}

describe('ProviderRow', () => {
  it('shows the name, host and model', () => {
    render(<ProviderRow provider={glm()} onLaunch={vi.fn()} onEdit={vi.fn()} onDelete={vi.fn()} />);
    expect(screen.getByText('GLM')).toBeTruthy();
    expect(screen.getByText(/api\.z\.ai/)).toBeTruthy();
    expect(screen.getByText('glm-5.2')).toBeTruthy();
  });

  it('never renders the auth token', () => {
    const { container } = render(
      <ProviderRow provider={glm()} onLaunch={vi.fn()} onEdit={vi.fn()} onDelete={vi.fn()} />,
    );
    expect(container.textContent).not.toContain('tok');
  });

  it('calls onLaunch with the provider id', () => {
    const onLaunch = vi.fn();
    render(<ProviderRow provider={glm()} onLaunch={onLaunch} onEdit={vi.fn()} onDelete={vi.fn()} />);
    fireEvent.click(screen.getByRole('button', { name: /launch/i }));
    expect(onLaunch).toHaveBeenCalledWith('p1');
  });

  it('offers no delete control for the official provider', () => {
    render(
      <ProviderRow provider={official()} onLaunch={vi.fn()} onEdit={vi.fn()} onDelete={vi.fn()} />,
    );
    expect(screen.queryByRole('button', { name: /delete/i })).toBeNull();
  });

  it('describes the official provider as using the active account', () => {
    render(
      <ProviderRow provider={official()} onLaunch={vi.fn()} onEdit={vi.fn()} onDelete={vi.fn()} />,
    );
    expect(screen.getByText(/active account/i)).toBeTruthy();
  });

  it('describes a bridge row by its bridge, not by a stored host', () => {
    render(<ProviderRow provider={bridge()} onLaunch={vi.fn()} onEdit={vi.fn()} onDelete={vi.fn()} />);
    expect(screen.getByText(/GitLab Duo · local bridge/)).toBeTruthy();
    // ModelBadge collapses Anthropic families to their tier name.
    expect(screen.getByText('sonnet')).toBeTruthy();
  });

  it('never offers a bridge row as the global default', () => {
    render(
      <ProviderRow
        provider={bridge()}
        onLaunch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onSetDefault={vi.fn()}
      />,
    );
    expect(screen.queryByRole('button', { name: /set .* as default/i })).toBeNull();
  });

  // Its credentials come from the active account, but its launch flags are the
  // user's — and there was previously no way to set them.
  it('offers an edit control for the official provider', () => {
    const onEdit = vi.fn();
    render(
      <ProviderRow provider={official()} onLaunch={vi.fn()} onEdit={onEdit} onDelete={vi.fn()} />,
    );
    fireEvent.click(screen.getByRole('button', { name: /edit/i }));
    expect(onEdit).toHaveBeenCalledWith('official');
  });
});
