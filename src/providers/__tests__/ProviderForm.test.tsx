import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { describe, it, expect, vi, beforeEach } from 'vitest';

const ipcMock = vi.hoisted(() => ({
  listProviderPresets: vi.fn().mockResolvedValue([
    {
      id: 'glm',
      name: 'GLM (z.ai)',
      base_url: 'https://api.z.ai/api/anthropic',
      website: 'https://z.ai',
      env: {
        ANTHROPIC_MODEL: 'glm-5.2',
        ANTHROPIC_SMALL_FAST_MODEL: 'glm-5-turbo',
        CLAUDE_CODE_MAX_CONTEXT_TOKENS: '1000000',
      },
      bridge: null,
    },
    {
      id: 'gitlab_duo',
      name: 'GitLab Duo',
      base_url: '',
      website: 'https://gitlab.com/-/user_settings/personal_access_tokens',
      env: { CLAUDE_CODE_MAX_CONTEXT_TOKENS: '200000' },
      bridge: 'gitlab_duo',
    },
  ]),
  listGitlabModels: vi.fn().mockResolvedValue([
    { id: 'claude-opus-5', name: 'Claude Opus 5', family: 'opus', default_visible: true },
    { id: 'claude-opus-4-8', name: 'Claude Opus 4.8', family: 'opus', default_visible: false },
    { id: 'claude-sonnet-5-5', name: 'Claude Sonnet 5.5', family: 'sonnet', default_visible: true },
    {
      id: 'claude-haiku-4-5-20251001',
      name: 'Claude Haiku 4.5',
      family: 'haiku',
      default_visible: true,
    },
    { id: 'claude-fable-5-2', name: 'Claude Fable 5.2', family: 'fable', default_visible: true },
  ]),
  listProviders: vi.fn().mockResolvedValue([]),
  upsertProvider: vi.fn().mockResolvedValue(undefined),
}));
vi.mock('../../lib/ipc', () => ({ ipc: ipcMock }));

import { ProviderForm } from '../ProviderForm';

describe('ProviderForm', () => {
  beforeEach(() => vi.clearAllMocks());

  it('prefills base URL and model when a preset is chosen', async () => {
    render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    // The <select> renders before its options load, so waiting on the select
    // alone lets fireEvent.change fire against an option that does not exist
    // yet — it silently no-ops and the preset is never applied.
    await waitFor(() => expect(screen.getByRole('option', { name: /GLM/ })).toBeTruthy());
    fireEvent.change(screen.getByLabelText(/preset/i), { target: { value: 'glm' } });
    await waitFor(() =>
      expect((screen.getByLabelText(/base url/i) as HTMLInputElement).value).toBe(
        'https://api.z.ai/api/anthropic',
      ),
    );
    expect((screen.getByLabelText(/^model/i) as HTMLInputElement).value).toBe('glm-5.2');
  });

  it('carries the preset context-window knobs into the saved provider', async () => {
    render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    // The <select> renders before its options load, so waiting on the select
    // alone lets fireEvent.change fire against an option that does not exist
    // yet — it silently no-ops and the preset is never applied.
    await waitFor(() => expect(screen.getByRole('option', { name: /GLM/ })).toBeTruthy());
    fireEvent.change(screen.getByLabelText(/preset/i), { target: { value: 'glm' } });
    fireEvent.change(screen.getByLabelText(/api key/i), { target: { value: 'sk-test' } });
    await waitFor(() =>
      expect((screen.getByLabelText(/base url/i) as HTMLInputElement).value).toBeTruthy(),
    );
    fireEvent.click(screen.getByRole('button', { name: /save/i }));
    await waitFor(() => expect(ipcMock.upsertProvider).toHaveBeenCalled());
    const saved = ipcMock.upsertProvider.mock.calls[0][0];
    expect(saved.env.CLAUDE_CODE_MAX_CONTEXT_TOKENS).toBe('1000000');
    expect(saved.auth_token).toBe('sk-test');
    expect(saved.kind).toBe('third_party');
  });

  it('splits extra CLI arguments into separate argv entries', async () => {
    render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    // The <select> renders before its options load, so waiting on the select
    // alone lets fireEvent.change fire against an option that does not exist
    // yet — it silently no-ops and the preset is never applied.
    await waitFor(() => expect(screen.getByRole('option', { name: /GLM/ })).toBeTruthy());
    fireEvent.change(screen.getByLabelText(/preset/i), { target: { value: 'glm' } });
    fireEvent.change(screen.getByLabelText(/api key/i), { target: { value: 'sk-test' } });
    fireEvent.change(screen.getByLabelText(/extra cli arguments/i), {
      target: { value: '--dangerously-skip-permissions  --verbose' },
    });
    await waitFor(() =>
      expect((screen.getByLabelText(/base url/i) as HTMLInputElement).value).toBeTruthy(),
    );
    fireEvent.click(screen.getByRole('button', { name: /save/i }));
    await waitFor(() => expect(ipcMock.upsertProvider).toHaveBeenCalled());
    expect(ipcMock.upsertProvider.mock.calls[0][0].extra_args).toEqual([
      '--dangerously-skip-permissions',
      '--verbose',
    ]);
  });

  // The flag used to exist only as an input placeholder — it looked prefilled
  // but nothing had typed it, nothing would save it, and there was no way to
  // accept it. The chip has to put real text into the field.
  it('adds a common flag to the field when its chip is clicked', async () => {
    render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    await waitFor(() => expect(screen.getByLabelText(/preset/i)).toBeTruthy());

    const field = screen.getByLabelText(/extra cli arguments/i) as HTMLInputElement;
    expect(field.value).toBe('');

    fireEvent.click(screen.getByRole('button', { name: /--dangerously-skip-permissions/ }));
    await waitFor(() => expect(field.value).toBe('--dangerously-skip-permissions'));

    fireEvent.click(screen.getByRole('button', { name: /--continue/ }));
    await waitFor(() =>
      expect(field.value).toBe('--dangerously-skip-permissions --continue'),
    );
  });

  it('removes a flag when its chip is clicked again, leaving the rest intact', async () => {
    render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    await waitFor(() => expect(screen.getByLabelText(/preset/i)).toBeTruthy());

    const field = screen.getByLabelText(/extra cli arguments/i) as HTMLInputElement;
    fireEvent.change(field, {
      target: { value: '--dangerously-skip-permissions --verbose' },
    });

    const chip = screen.getByRole('button', { name: /--dangerously-skip-permissions/ });
    expect(chip.getAttribute('aria-pressed')).toBe('true');

    fireEvent.click(chip);
    await waitFor(() => expect(field.value).toBe('--verbose'));
  });

  it('saves a flag added by chip', async () => {
    render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    // The <select> renders before its options load, so waiting on the select
    // alone lets fireEvent.change fire against an option that does not exist
    // yet — it silently no-ops and the preset is never applied.
    await waitFor(() => expect(screen.getByRole('option', { name: /GLM/ })).toBeTruthy());
    fireEvent.change(screen.getByLabelText(/preset/i), { target: { value: 'glm' } });
    fireEvent.click(screen.getByRole('button', { name: /--dangerously-skip-permissions/ }));
    await waitFor(() =>
      expect((screen.getByLabelText(/base url/i) as HTMLInputElement).value).toBeTruthy(),
    );
    fireEvent.click(screen.getByRole('button', { name: /^save$/i }));
    await waitFor(() => expect(ipcMock.upsertProvider).toHaveBeenCalled());
    expect(ipcMock.upsertProvider.mock.calls[0][0].extra_args).toEqual([
      '--dangerously-skip-permissions',
    ]);
  });

  it('prefills the quick model from the preset', async () => {
    render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    // The <select> renders before its options load, so waiting on the select
    // alone lets fireEvent.change fire against an option that does not exist
    // yet — it silently no-ops and the preset is never applied.
    await waitFor(() => expect(screen.getByRole('option', { name: /GLM/ })).toBeTruthy());
    fireEvent.change(screen.getByLabelText(/preset/i), { target: { value: 'glm' } });
    await waitFor(() =>
      expect((screen.getByLabelText(/quick model/i) as HTMLInputElement).value).toBe(
        'glm-5-turbo',
      ),
    );
  });

  // Before this, the form wrote ANTHROPIC_MODEL alone. A custom provider got no
  // aliases at all, so `/model opus` resolved to a first-party Anthropic id and
  // the third-party endpoint rejected it.
  it('expands both model fields into the aliases Claude Code reads', async () => {
    render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    await waitFor(() => expect(screen.getByLabelText(/name/i)).toBeTruthy());
    fireEvent.change(screen.getByLabelText(/name/i), { target: { value: 'Custom' } });
    fireEvent.change(screen.getByLabelText(/base url/i), {
      target: { value: 'https://api.example.com/anthropic' },
    });
    fireEvent.change(screen.getByLabelText(/^model/i), { target: { value: 'big-1' } });
    fireEvent.change(screen.getByLabelText(/quick model/i), { target: { value: 'fast-1' } });
    fireEvent.click(screen.getByRole('button', { name: /^save$/i }));

    await waitFor(() => expect(ipcMock.upsertProvider).toHaveBeenCalled());
    expect(ipcMock.upsertProvider.mock.calls[0][0].env).toEqual({
      ANTHROPIC_MODEL: 'big-1',
      ANTHROPIC_DEFAULT_OPUS_MODEL: 'big-1',
      ANTHROPIC_DEFAULT_SONNET_MODEL: 'big-1',
      ANTHROPIC_DEFAULT_FABLE_MODEL: 'big-1',
      ANTHROPIC_SMALL_FAST_MODEL: 'fast-1',
      ANTHROPIC_DEFAULT_HAIKU_MODEL: 'fast-1',
    });
  });

  it('rewrites a preset’s aliases when the model is edited', async () => {
    render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    // The <select> renders before its options load, so waiting on the select
    // alone lets fireEvent.change fire against an option that does not exist
    // yet — it silently no-ops and the preset is never applied.
    await waitFor(() => expect(screen.getByRole('option', { name: /GLM/ })).toBeTruthy());
    fireEvent.change(screen.getByLabelText(/preset/i), { target: { value: 'glm' } });
    await waitFor(() =>
      expect((screen.getByLabelText(/^model/i) as HTMLInputElement).value).toBe('glm-5.2'),
    );
    fireEvent.change(screen.getByLabelText(/^model/i), { target: { value: 'glm-6' } });
    fireEvent.click(screen.getByRole('button', { name: /^save$/i }));

    await waitFor(() => expect(ipcMock.upsertProvider).toHaveBeenCalled());
    const { env } = ipcMock.upsertProvider.mock.calls[0][0];
    expect(env.ANTHROPIC_DEFAULT_OPUS_MODEL).toBe('glm-6');
    expect(env.ANTHROPIC_DEFAULT_SONNET_MODEL).toBe('glm-6');
    // Unrelated preset knobs survive the rewrite.
    expect(env.CLAUDE_CODE_MAX_CONTEXT_TOKENS).toBe('1000000');
  });

  it('refuses to save without a name and a base URL', async () => {
    render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    await waitFor(() => expect(screen.getByLabelText(/preset/i)).toBeTruthy());
    fireEvent.click(screen.getByRole('button', { name: /save/i }));
    await waitFor(() => expect(screen.getByRole('alert')).toBeTruthy());
    expect(ipcMock.upsertProvider).not.toHaveBeenCalled();
  });

  it('rejects a base URL that is not http(s)', async () => {
    render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
    await waitFor(() => expect(screen.getByLabelText(/name/i)).toBeTruthy());
    fireEvent.change(screen.getByLabelText(/name/i), { target: { value: 'X' } });
    fireEvent.change(screen.getByLabelText(/base url/i), { target: { value: 'ftp://nope' } });
    fireEvent.click(screen.getByRole('button', { name: /save/i }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toMatch(/https/i));
    expect(ipcMock.upsertProvider).not.toHaveBeenCalled();
  });

  describe('the official provider', () => {
    const official = {
      id: 'official',
      name: 'Anthropic (official)',
      kind: 'official' as const,
      base_url: null,
      auth_token: null,
      env: {},
      extra_args: [],
      preset_id: null,
      sort_index: 0,
      bridge_json: { kind: null, gitlab_url: null, gateway_url: null, models: null, default_model: null },
      has_pat: false,
    };

    // Its endpoint, credentials and model all come from the active account —
    // resolved_env is empty for it — so those controls would silently do
    // nothing. Only the launch flags are real.
    it('shows only the flags, not the inert credential fields', async () => {
      ipcMock.listProviders.mockResolvedValue([official]);
      render(
        <ProviderForm
          providerId="official"
          providerKind="official"
          onClose={vi.fn()}
          onSaved={vi.fn()}
        />,
      );
      await waitFor(() => expect(screen.getByLabelText(/extra cli arguments/i)).toBeTruthy());
      expect(screen.queryByLabelText(/base url/i)).toBeNull();
      expect(screen.queryByLabelText(/api key/i)).toBeNull();
      expect(screen.queryByLabelText(/^preset$/i)).toBeNull();
      expect(screen.queryByLabelText(/^model$/i)).toBeNull();
    });

    it('saves flags without demanding a name or base URL', async () => {
      ipcMock.listProviders.mockResolvedValue([official]);
      render(
        <ProviderForm
          providerId="official"
          providerKind="official"
          onClose={vi.fn()}
          onSaved={vi.fn()}
        />,
      );
      await waitFor(() => expect(screen.getByLabelText(/extra cli arguments/i)).toBeTruthy());
      fireEvent.change(screen.getByLabelText(/extra cli arguments/i), {
        target: { value: '--dangerously-skip-permissions' },
      });
      fireEvent.click(screen.getByRole('button', { name: /save/i }));
      await waitFor(() => expect(ipcMock.upsertProvider).toHaveBeenCalled());

      const saved = ipcMock.upsertProvider.mock.calls[0][0];
      expect(saved.extra_args).toEqual(['--dangerously-skip-permissions']);
      // Saving must not rewrite the official row into a custom endpoint.
      expect(saved.kind).toBe('official');
      expect(saved.base_url).toBeNull();
      expect(saved.auth_token).toBeNull();
      expect(saved.id).toBe('official');
    });
  });

  it('does not carry a bridge client key into a third-party preset', async () => {
    const bridge = {
      id: 'gl',
      name: 'GitLab Duo',
      kind: 'third_party' as const,
      base_url: null,
      auth_token: 'sb-gl-routing-key',
      env: { ANTHROPIC_MODEL: 'gitlab-sonnet-5-5' },
      extra_args: [],
      preset_id: 'gitlab_duo',
      sort_index: 2,
      bridge_json: {
        kind: 'gitlab_duo' as const,
        gitlab_url: 'https://gitlab.com',
        gateway_url: null,
        models: ['claude-opus-5', 'claude-sonnet-5-5'],
        default_model: 'claude-sonnet-5-5',
      },
      has_pat: true,
    };
    ipcMock.listProviders.mockResolvedValue([bridge]);
    render(
      <ProviderForm providerId="gl" providerKind="third_party" onClose={vi.fn()} onSaved={vi.fn()} />,
    );
    await waitFor(() => expect(screen.getByLabelText(/gitlab url/i)).toBeTruthy());
    fireEvent.change(screen.getByLabelText(/preset/i), { target: { value: 'glm' } });
    await waitFor(() => expect(screen.getByLabelText(/api key/i)).toBeTruthy());
    expect((screen.getByLabelText(/api key/i) as HTMLInputElement).value).toBe('');
  });

  describe('the GitLab Duo preset', () => {
    async function openGitlabPreset() {
      render(<ProviderForm providerId={null} onClose={vi.fn()} onSaved={vi.fn()} />);
      await waitFor(() => expect(screen.getByRole('option', { name: /GitLab Duo/ })).toBeTruthy());
      fireEvent.change(screen.getByLabelText(/preset/i), { target: { value: 'gitlab_duo' } });
      await waitFor(() => expect(screen.getByLabelText(/gitlab url/i)).toBeTruthy());
    }

    it('replaces the credential fields with GitLab URL, token and a model picker', async () => {
      await openGitlabPreset();
      expect(screen.getByLabelText(/gitlab personal access token/i)).toBeTruthy();
      expect(screen.getByLabelText('Claude Opus 5')).toBeTruthy();
      expect(screen.queryByLabelText(/base url/i)).toBeNull();
      expect(screen.queryByLabelText(/api key/i)).toBeNull();
      expect(screen.queryByLabelText(/^model$/i)).toBeNull();
    });

    it('offers only the enabled models in the default-model list', async () => {
      await openGitlabPreset();
      const select = screen.getByLabelText(/default model/i) as HTMLSelectElement;
      await waitFor(() => expect(select.value).toBe('claude-sonnet-5-5'));
      const values = Array.from(select.options).map((o) => o.value);
      expect(values).toEqual([
        'claude-opus-5',
        'claude-sonnet-5-5',
        'claude-haiku-4-5-20251001',
        'claude-fable-5-2',
      ]);

      fireEvent.click(screen.getByLabelText('Claude Sonnet 5.5'));
      await waitFor(() => expect((screen.getByLabelText(/default model/i) as HTMLSelectElement).value).toBe('claude-opus-5'));
    });

    it('saves the enabled set, the default and the PAT', async () => {
      await openGitlabPreset();
      fireEvent.change(screen.getByLabelText(/gitlab personal access token/i), {
        target: { value: 'glpat-test' },
      });
      fireEvent.click(screen.getByRole('button', { name: /save/i }));
      await waitFor(() => expect(ipcMock.upsertProvider).toHaveBeenCalled());

      const [saved, pat] = ipcMock.upsertProvider.mock.calls[0];
      expect(pat).toBe('glpat-test');
      expect(saved.base_url).toBeNull();
      expect(saved.auth_token).toBeNull();
      expect(saved.bridge_json.kind).toBe('gitlab_duo');
      expect(saved.bridge_json.gitlab_url).toBe('https://gitlab.com');
      expect(saved.bridge_json.default_model).toBe('claude-sonnet-5-5');
      expect(saved.bridge_json.models).toContain('claude-opus-5');
    });

    it('refuses to create a row without a token', async () => {
      await openGitlabPreset();
      fireEvent.click(screen.getByRole('button', { name: /save/i }));
      await waitFor(() =>
        expect(screen.getByRole('alert').textContent).toMatch(/personal access token/i),
      );
      expect(ipcMock.upsertProvider).not.toHaveBeenCalled();
    });

    it('switching to Custom leaves bridge mode instead of trapping the form', async () => {
      await openGitlabPreset();
      fireEvent.change(screen.getByLabelText(/preset/i), { target: { value: '' } });
      await waitFor(() => expect(screen.getByLabelText(/base url/i)).toBeTruthy());
      expect(screen.queryByLabelText(/gitlab personal access token/i)).toBeNull();
    });
  });
});
