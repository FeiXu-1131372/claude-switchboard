import { useEffect, useMemo, useState } from 'react';
import type { BridgeKind, ModelInfo, PresetInfo, Provider } from '../lib/generated/bindings';
import { ipc } from '../lib/ipc';
import { ModalShell } from '../components/modals/ModalShell';
import { Banner } from '../components/ui/Banner';
import { Button } from '../components/ui/Button';
import { SelectChevron } from '../components/ui/SelectChevron';
import { hintClass, inputClass, labelClass, selectClass } from '../components/ui/field';
import { Check, Eye, EyeOff, Plus } from '../lib/icons';
import { applyModelEnv } from './modelEnv';

interface Props {
  providerId: string | null;
  /** Supplied by the caller, which already has the row. Deriving it from the
   *  async load instead would flash the credential fields before hiding them
   *  on the one provider that has none. */
  providerKind?: Provider['kind'] | null;
  onClose: () => void;
  onSaved: () => void | Promise<void>;
}

function newId(): string {
  return globalThis.crypto?.randomUUID?.() ?? `p-${Date.now()}`;
}

const DEFAULT_GITLAB_URL = 'https://gitlab.com';

function recommendedDefault(catalogue: ModelInfo[], visible: string[]): string {
  const sonnet = catalogue.find((m) => m.family === 'sonnet' && visible.includes(m.id));
  const newest = catalogue.find((m) => visible.includes(m.id));
  return sonnet?.id ?? newest?.id ?? visible[0] ?? '';
}

/** Flags common enough to be worth one click. Kept short on purpose — this is
 *  a shortcut for the usual case, not a catalogue of the CLI. */
const COMMON_ARGS = ['--dangerously-skip-permissions', '--continue'] as const;

export function ProviderForm({ providerId, providerKind = null, onClose, onSaved }: Props) {
  const [presets, setPresets] = useState<PresetInfo[]>([]);
  const [catalogue, setCatalogue] = useState<ModelInfo[]>([]);
  const [presetId, setPresetId] = useState('');
  const [name, setName] = useState('');
  const [baseUrl, setBaseUrl] = useState('');
  const [token, setToken] = useState('');
  const [model, setModel] = useState('');
  const [quickModel, setQuickModel] = useState('');
  const [extraArgs, setExtraArgs] = useState('');
  const [env, setEnv] = useState<Record<string, string>>({});
  const [existing, setExisting] = useState<Provider | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [revealToken, setRevealToken] = useState(false);

  // Bridge state. Kept separate from the ordinary credential fields: a bridge
  // row has no endpoint or API key, only a GitLab instance and a PAT.
  const [bridgeKind, setBridgeKind] = useState<BridgeKind | null>(null);
  const [gitlabUrl, setGitlabUrl] = useState(DEFAULT_GITLAB_URL);
  const [visibleModels, setVisibleModels] = useState<string[]>([]);
  const [defaultModel, setDefaultModel] = useState('');
  const [pat, setPat] = useState('');
  const [clearPat, setClearPat] = useState(false);
  /// True once the user edits the model checklist. Without it, unticking the
  /// last model would immediately re-seed the default set and defeat the
  /// "at least one" validation.
  const [modelsTouched, setModelsTouched] = useState(false);

  useEffect(() => {
    void Promise.all([ipc.listProviderPresets(), ipc.listGitlabModels()]).then(
      ([loadedPresets, loadedModels]) => {
        setPresets(loadedPresets);
        setCatalogue(loadedModels);
      },
    );
  }, []);

  useEffect(() => {
    if (!providerId) return;
    void ipc.listProviders().then((all) => {
      const p = all.find((x) => x.id === providerId);
      if (!p) return;
      setExisting(p);
      setName(p.name);
      setBaseUrl(p.base_url ?? '');
      // A bridge row's auth_token is the local routing key, not a credential;
      // loading it here would leak it into a third-party preset on a switch.
      setToken(p.bridge_json.kind ? '' : (p.auth_token ?? ''));
      setModel(p.env['ANTHROPIC_MODEL'] ?? '');
      setQuickModel(p.env['ANTHROPIC_SMALL_FAST_MODEL'] ?? '');
      setExtraArgs(p.extra_args.join(' '));
      setEnv(p.env as Record<string, string>);
      setPresetId(p.preset_id ?? '');
      setBridgeKind(p.bridge_json.kind);
      setGitlabUrl(p.bridge_json.gitlab_url ?? DEFAULT_GITLAB_URL);
      setVisibleModels(p.bridge_json.models ?? []);
      setDefaultModel(p.bridge_json.default_model ?? '');
    });
  }, [providerId]);

  function applyPreset(id: string) {
    setPresetId(id);
    const p = presets.find((x) => x.id === id);
    if (!p) {
      // Custom is how a bridge row is converted back to a plain provider.
      setBridgeKind(null);
      return;
    }
    setName(p.name);
    setBaseUrl(p.base_url);
    setEnv(p.env as Record<string, string>);
    setModel(p.env['ANTHROPIC_MODEL'] ?? '');
    setQuickModel(p.env['ANTHROPIC_SMALL_FAST_MODEL'] ?? '');
    setBridgeKind(p.bridge);
    if (p.bridge) {
      const defaults = catalogue.filter((m) => m.default_visible).map((m) => m.id);
      setGitlabUrl(DEFAULT_GITLAB_URL);
      setVisibleModels(defaults);
      setDefaultModel(recommendedDefault(catalogue, defaults));
      setModelsTouched(false);
      setPat('');
      setClearPat(false);
    }
  }

  // A stored row from before the model picker existed, or a preset chosen
  // before the catalogue finished loading, starts on the default set.
  useEffect(() => {
    if (!bridgeKind || catalogue.length === 0 || visibleModels.length > 0 || modelsTouched) {
      return;
    }
    setVisibleModels(catalogue.filter((m) => m.default_visible).map((m) => m.id));
  }, [bridgeKind, catalogue, visibleModels.length, modelsTouched]);

  // Unticking the selected default must move it to a model that is still
  // enabled; the backend repeats this rule, so the form cannot save past it.
  useEffect(() => {
    if (!bridgeKind || visibleModels.length === 0) return;
    if (visibleModels.includes(defaultModel)) return;
    setDefaultModel(recommendedDefault(catalogue, visibleModels));
  }, [bridgeKind, catalogue, visibleModels, defaultModel]);

  // The official provider's credentials, endpoint and model all come from the
  // active account — `resolved_env` returns an empty map for it, so those
  // fields would be inert controls that silently do nothing. Its launch flags
  // are the one thing it does own, so that is all it shows.
  const isOfficial = (existing?.kind ?? providerKind) === 'official';
  const isBridge = !isOfficial && bridgeKind !== null;

  const title = useMemo(
    () => (isOfficial ? 'Edit Anthropic (official)' : providerId ? 'Edit provider' : 'Add provider'),
    [isOfficial, providerId],
  );

  function toggleArg(flag: string) {
    setExtraArgs((cur) => {
      const parts = cur.split(/\s+/).filter(Boolean);
      const next = parts.includes(flag)
        ? parts.filter((p) => p !== flag)
        : [...parts, flag];
      return next.join(' ');
    });
  }

  function toggleModel(id: string) {
    setModelsTouched(true);
    setVisibleModels((cur) =>
      cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id],
    );
  }

  async function save() {
    // The official row has no name or URL to validate — it is seeded, not
    // authored, and only its flags are editable.
    if (!isOfficial && !name.trim()) {
      setError('Name is required.');
      return;
    }
    if (!isOfficial && !isBridge && !baseUrl.trim()) {
      setError('Name and base URL are both required.');
      return;
    }
    if (!isOfficial && !isBridge && !/^https?:\/\//i.test(baseUrl.trim())) {
      setError('Base URL must start with https:// (or http:// for a local endpoint).');
      return;
    }
    if (isBridge) {
      if (!/^https:\/\//i.test(gitlabUrl.trim())) {
        setError('GitLab URL must start with https://.');
        return;
      }
      if (visibleModels.length === 0) {
        setError('Select at least one model.');
        return;
      }
      // A fresh bridge row (or a conversion into one) needs a token. An
      // existing row may be saved with the stored one or with the token
      // cleared, so it stays visible and fixable.
      const wasBridge = existing?.bridge_json.kind != null;
      if (!wasBridge && !pat.trim()) {
        setError('Add a GitLab personal access token to use this provider.');
        return;
      }
    }
    setSaving(true);
    try {
      const id = existing?.id ?? providerId ?? newId();
      let patArg: string | null = null;
      if (isBridge) {
        patArg = clearPat ? '' : pat.trim() ? pat.trim() : null;
      }

      // Non-bridge rows keep the generic model fields, which flatten into the
      // six alias variables. Bridge rows send the raw env and let the backend
      // derive those variables from the enabled catalogue.
      const savedEnv = isOfficial
        ? (existing?.env ?? {})
        : isBridge
          ? env
          : applyModelEnv(env, model, quickModel);

      const provider: Provider = {
        id,
        name: isOfficial ? (existing?.name ?? name) : name.trim(),
        // Never hardcode third_party: doing so on the official row would
        // rewrite it into a custom endpoint. The store pins this too, so the
        // invariant does not rest on the form alone.
        kind: isOfficial ? 'official' : 'third_party',
        base_url: isOfficial || isBridge ? null : baseUrl.trim(),
        auth_token: isOfficial || isBridge ? null : token,
        env: savedEnv,
        // Whitespace-split is deliberate: each token becomes its own argv
        // entry, quoted separately by the script renderer.
        extra_args: extraArgs.trim() ? extraArgs.trim().split(/\s+/) : [],
        preset_id: presetId || null,
        sort_index: existing?.sort_index ?? Date.now() % 100000,
        bridge_json: isBridge
          ? {
              kind: bridgeKind,
              gitlab_url: gitlabUrl.trim(),
              gateway_url: null,
              models: visibleModels,
              default_model: defaultModel,
            }
          : {
              kind: null,
              gitlab_url: null,
              gateway_url: null,
              models: null,
              default_model: null,
            },
        has_pat: existing?.has_pat ?? false,
      };

      await ipc.upsertProvider(provider, patArg);
      await onSaved();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  }

  return (
    // ModalShell's dismiss prop is `onDismiss`, and `id` is required — it keys
    // the modal in the app store's modal stack.
    <ModalShell id="provider-form" title={title} onDismiss={onClose}>
      {/* ModalShell renders children raw — the padding has to come from here,
          or every field runs flush into the modal border. */}
      <div className="flex flex-col gap-[var(--space-md)] px-[var(--space-md)] py-[var(--space-md)]">
        {error && <Banner variant="error">{error}</Banner>}

        {isOfficial && (
          <p className={hintClass}>
            Credentials, endpoint and model come from your active account and are not set
            here. These flags are added to every launch of this provider.
          </p>
        )}

        {!isOfficial && (
          <>
        <label className="flex flex-col gap-[var(--space-2xs)]">
          <span className={labelClass}>Preset</span>
          <span className="relative block">
            <select
              aria-label="Preset"
              className={selectClass}
              value={presetId}
              onChange={(e) => applyPreset(e.target.value)}
            >
              <option value="">Custom</option>
              {presets.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
            <SelectChevron />
          </span>
        </label>

        <label className="flex flex-col gap-[var(--space-2xs)]">
          <span className={labelClass}>Name</span>
          <input
            aria-label="Name"
            className={inputClass}
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
        </label>

        {isBridge ? (
          <>
            <label className="flex flex-col gap-[var(--space-2xs)]">
              <span className={labelClass}>GitLab URL</span>
              <input
                aria-label="GitLab URL"
                className={`${inputClass} mono`}
                value={gitlabUrl}
                onChange={(e) => setGitlabUrl(e.target.value)}
                placeholder={DEFAULT_GITLAB_URL}
              />
            </label>

            <label className="flex flex-col gap-[var(--space-2xs)]">
              <span className={labelClass}>GitLab personal access token</span>
              <div className="relative">
                <input
                  aria-label="GitLab personal access token"
                  type={revealToken ? 'text' : 'password'}
                  className={`${inputClass} mono pr-[34px]`}
                  value={pat}
                  onChange={(e) => {
                    setClearPat(false);
                    setPat(e.target.value);
                  }}
                  placeholder={
                    existing?.has_pat && !clearPat ? 'Token set — leave blank to keep' : ''
                  }
                />
                <button
                  type="button"
                  onClick={() => setRevealToken((v) => !v)}
                  aria-label={revealToken ? 'Hide token' : 'Show token'}
                  className="
                    absolute right-[var(--space-2xs)] top-1/2 -translate-y-1/2
                    inline-flex h-[24px] w-[24px] items-center justify-center
                    rounded-[var(--radius-sm)] text-[color:var(--color-text-muted)]
                    transition-colors duration-[var(--duration-fast)]
                    hover:text-[color:var(--color-text-secondary)]
                  "
                >
                  {revealToken ? <EyeOff size={13} aria-hidden /> : <Eye size={13} aria-hidden />}
                </button>
              </div>
              <span className="flex items-center gap-[var(--space-xs)]">
                <span className={hintClass}>
                  Needs the <code className="mono">ai_features</code> scope and a GitLab Duo
                  Enterprise seat. The token is used only by the local bridge and is never
                  written into a launch script.
                </span>
                {existing?.has_pat && !clearPat && (
                  <button
                    type="button"
                    className="shrink-0 text-[length:var(--text-micro)] text-[color:var(--color-accent-text)] hover:underline"
                    onClick={() => {
                      setPat('');
                      setClearPat(true);
                    }}
                  >
                    Clear token
                  </button>
                )}
              </span>
              {clearPat && (
                <span className="text-[length:var(--text-micro)] text-[color:var(--color-warn)]">
                  The stored token will be removed on save.
                </span>
              )}
            </label>

            <div className="flex flex-col gap-[var(--space-2xs)]">
              <span className={labelClass}>Models</span>
              <div className="flex flex-col gap-[2px]">
                {catalogue.map((m) => (
                  <label
                    key={m.id}
                    className="flex items-center gap-[var(--space-xs)] text-[length:var(--text-label)] text-[color:var(--color-text-secondary)]"
                  >
                    <input
                      type="checkbox"
                      aria-label={m.name}
                      checked={visibleModels.includes(m.id)}
                      onChange={() => toggleModel(m.id)}
                    />
                    <span>{m.name}</span>
                    <span className="mono text-[length:var(--text-micro)] text-[color:var(--color-text-muted)]">
                      {m.id}
                    </span>
                  </label>
                ))}
              </div>
              <span className={hintClass}>
                Only these are offered in the default-model list. <code className="mono">/model</code>{' '}
                still switches between the Opus, Sonnet, Haiku and Fable families at runtime.
              </span>
            </div>

            <label className="flex flex-col gap-[var(--space-2xs)]">
              <span className={labelClass}>Default model</span>
              <span className="relative block">
                <select
                  aria-label="Default model"
                  className={selectClass}
                  value={defaultModel}
                  onChange={(e) => setDefaultModel(e.target.value)}
                >
                  {visibleModels.map((id) => (
                    <option key={id} value={id}>
                      {catalogue.find((m) => m.id === id)?.name ?? id}
                    </option>
                  ))}
                </select>
                <SelectChevron />
              </span>
            </label>
          </>
        ) : (
          <>
        <label className="flex flex-col gap-[var(--space-2xs)]">
          <span className={labelClass}>Base URL</span>
          <input
            aria-label="Base URL"
            className={`${inputClass} mono`}
            value={baseUrl}
            onChange={(e) => setBaseUrl(e.target.value)}
            placeholder="https://api.example.com/anthropic"
          />
        </label>

        <label className="flex flex-col gap-[var(--space-2xs)]">
          <span className={labelClass}>API key</span>
          <div className="relative">
            <input
              aria-label="API key"
              type={revealToken ? 'text' : 'password'}
              className={`${inputClass} mono pr-[34px]`}
              value={token}
              onChange={(e) => setToken(e.target.value)}
            />
            <button
              type="button"
              onClick={() => setRevealToken((v) => !v)}
              /* Deliberately not "…API key": that string would also match the
                 field's own label and make getByLabelText ambiguous. */
              aria-label={revealToken ? 'Hide key' : 'Show key'}
              className="
                absolute right-[var(--space-2xs)] top-1/2 -translate-y-1/2
                inline-flex h-[24px] w-[24px] items-center justify-center
                rounded-[var(--radius-sm)] text-[color:var(--color-text-muted)]
                transition-colors duration-[var(--duration-fast)]
                hover:text-[color:var(--color-text-secondary)]
              "
            >
              {revealToken ? <EyeOff size={13} aria-hidden /> : <Eye size={13} aria-hidden />}
            </button>
          </div>
        </label>

        <div className="flex flex-col gap-[var(--space-2xs)]">
          <div className="flex gap-[var(--space-sm)]">
            <label className="flex min-w-0 flex-1 flex-col gap-[var(--space-2xs)]">
              <span className={labelClass}>Model</span>
              <input
                aria-label="Model"
                className={`${inputClass} mono`}
                value={model}
                onChange={(e) => setModel(e.target.value)}
              />
            </label>
            <label className="flex min-w-0 flex-1 flex-col gap-[var(--space-2xs)]">
              <span className={labelClass}>Quick model</span>
              <input
                aria-label="Quick model"
                className={`${inputClass} mono`}
                value={quickModel}
                onChange={(e) => setQuickModel(e.target.value)}
                placeholder="same as Model"
              />
            </label>
          </div>
          <span className={hintClass}>
            The quick model runs background work — titles, summaries, file
            classification. Leave it blank to let the provider decide. Both fields also
            set the <code className="mono">/model</code> aliases, so{' '}
            <code className="mono">opus</code> and <code className="mono">sonnet</code> point
            at Model and <code className="mono">haiku</code> at Quick model.
          </span>
        </div>
          </>
        )}
          </>
        )}

        <label className="flex flex-col gap-[var(--space-2xs)]">
          <span className={labelClass}>Extra CLI arguments</span>
          <input
            aria-label="Extra CLI arguments"
            className={`${inputClass} mono`}
            value={extraArgs}
            onChange={(e) => setExtraArgs(e.target.value)}
            placeholder="e.g. --verbose"
          />
          <span className={hintClass}>
            Passed to <code className="mono">claude</code> on launch. The script runs the binary
            directly, so shell aliases and functions do not apply.
          </span>
          {/* The common flag was previously *only* a placeholder, which looks
              like a prefilled value but is not one — nothing typed it, nothing
              saved it, and there was no affordance to accept it. A one-click
              chip that appends the real text removes the ambiguity. */}
          <div className="flex flex-wrap items-center gap-[var(--space-2xs)] pt-[var(--space-2xs)]">
            {COMMON_ARGS.map((flag) => {
              const present = extraArgs.split(/\s+/).includes(flag);
              return (
                <button
                  key={flag}
                  type="button"
                  onClick={() => toggleArg(flag)}
                  aria-pressed={present}
                  className={[
                    'mono inline-flex items-center gap-[var(--space-2xs)]',
                    'rounded-[var(--radius-pill)] px-[var(--space-xs)] py-[1px]',
                    'text-[length:var(--text-micro)]',
                    'transition-[background,color] duration-[var(--duration-fast)]',
                    present
                      ? 'bg-[var(--color-accent-dim)] text-[color:var(--color-accent-text)]'
                      : 'bg-[var(--color-track)] text-[color:var(--color-text-muted)] hover:text-[color:var(--color-text-secondary)]',
                  ].join(' ')}
                >
                  {present ? <Check size={10} aria-hidden /> : <Plus size={10} aria-hidden />}
                  {flag}
                </button>
              );
            })}
          </div>
        </label>

        <div className="flex items-center justify-between gap-[var(--space-md)] border-t border-[var(--color-rule)] pt-[var(--space-md)]">
          {/* The official provider deliberately sets no env of its own — the
              session inherits the active account — so a "0 environment
              variables" line would read as something being wrong. */}
          <span className={hintClass}>
            {isOfficial
              ? 'Runs on your active account.'
              : isBridge
                ? 'The bridge adds the endpoint and client key at launch.'
                : `${Object.keys(env).length} environment variable${
                    Object.keys(env).length === 1 ? '' : 's'
                  } set on launch.`}
          </span>
          <div className="flex shrink-0 gap-[var(--space-xs)]">
            <Button variant="ghost" size="sm" onClick={onClose}>
              Cancel
            </Button>
            <Button variant="primary" size="sm" onClick={save} disabled={saving}>
              Save
            </Button>
          </div>
        </div>
      </div>
    </ModalShell>
  );
}
