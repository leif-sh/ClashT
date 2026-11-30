import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { normalizeCommandError } from "../../shared/api/errors";
import {
  getNetworkStatus,
  onNetworkSettingsChanged,
  onRoutingPolicyChanged,
  type RoutingPolicy,
} from "../../shared/api/network";
import { listProfiles } from "../../shared/api/profiles";
import {
  applyRoutingOverrides,
  getOutboundCatalog,
  getRoutingOverrides,
  onRoutingOverridesChanged,
  previewRoutingRule,
  validateRoutingOverrides,
  type CustomGroupKind,
  type CustomRoutingGroup,
  type GroupSelector,
  type OutboundCatalogEntry,
  type RoutingOverrideSet,
  type RoutingRule,
  type RoutingValidationSummary,
  type RuleMatcherKind,
} from "../../shared/api/routingOverrides";
import { SwitchControl } from "../../shared/ui/SwitchControl";
import { DnsSettingsPanel } from "../../features/network/DnsSettingsPanel";
import { TunExclusionsPanel } from "../../features/tun/TunExclusionsPanel";

type BusyState = "loading" | "idle" | "validating" | "saving";

const VALIDATION_ERROR_CODES = new Set([
  "routing_overrides_invalid",
  "routing_outbound_missing",
  "routing_group_cycle",
  "routing_group_empty",
  "routing_group_name_conflict",
]);

const matcherKinds: RuleMatcherKind[] = [
  "domain",
  "domain_suffix",
  "ip_cidr",
  "geo_site",
  "geo_ip",
  "process_name",
  "process_path",
];
const groupKinds: CustomGroupKind[] = [
  "select",
  "url_test",
  "fallback",
  "load_balance",
];
const selectorKinds: GroupSelector["kind"][] = [
  "node",
  "proxy_type",
  "source",
  "name_regex",
  "group",
];

function newId(): string {
  return crypto.randomUUID();
}

function newRule(name: string): RoutingRule {
  return {
    id: newId(),
    name,
    enabled: true,
    matcher: { kind: "domain", value: "" },
    outbound: "builtin:direct",
  };
}

function nextUniqueGroupName(
  base: string,
  groups: CustomRoutingGroup[],
): string {
  const existing = new Set(
    groups.map((group) => group.name.trim().toLocaleLowerCase()),
  );
  if (!existing.has(base.trim().toLocaleLowerCase())) {
    return base;
  }
  let suffix = 2;
  while (existing.has(`${base} ${suffix}`.toLocaleLowerCase())) {
    suffix += 1;
  }
  return `${base} ${suffix}`;
}

function defaultSelector(
  kind: GroupSelector["kind"],
  otherGroups: CustomRoutingGroup[],
): GroupSelector {
  switch (kind) {
    case "source":
      return { kind, value: "active" };
    case "group":
      return { kind, value: otherGroups[0]?.id ?? "" };
    default:
      return { kind, value: "" };
  }
}

function move<T>(items: T[], index: number, offset: number): T[] {
  const target = index + offset;
  if (target < 0 || target >= items.length) return items;
  const next = [...items];
  [next[index], next[target]] = [next[target], next[index]];
  return next;
}

export function RoutingPage() {
  const { t } = useTranslation();
  const [draft, setDraft] = useState<RoutingOverrideSet>();
  const [catalog, setCatalog] = useState<OutboundCatalogEntry[]>([]);
  const [validation, setValidation] = useState<RoutingValidationSummary>();
  const [policy, setPolicy] = useState<RoutingPolicy>();
  const [profileName, setProfileName] = useState<string>();
  const [busy, setBusy] = useState<BusyState>("loading");
  const [error, setError] = useState<string>();
  const [notice, setNotice] = useState<string>();
  const [previewTargets, setPreviewTargets] = useState<Record<string, string>>(
    {},
  );
  const [previews, setPreviews] = useState<Record<string, string>>({});

  const updateDraft = useCallback(
    (updater: (current: RoutingOverrideSet) => RoutingOverrideSet) => {
      setNotice(undefined);
      setError(undefined);
      setDraft((current) => (current ? updater(current) : current));
    },
    [],
  );

  const load = useCallback(async () => {
    setBusy("loading");
    setError(undefined);
    setNotice(undefined);
    try {
      const [overridesRes, outboundsRes, networkRes, profilesRes] =
        await Promise.allSettled([
          getRoutingOverrides(),
          getOutboundCatalog(),
          getNetworkStatus(),
          listProfiles(),
        ]);

      let firstError: unknown;
      if (overridesRes.status === "fulfilled") {
        setDraft(overridesRes.value.set);
        setValidation(overridesRes.value.validation);
      } else {
        firstError ??= overridesRes.reason;
      }
      if (outboundsRes.status === "fulfilled") {
        setCatalog(outboundsRes.value);
      } else {
        firstError ??= outboundsRes.reason;
      }
      if (networkRes.status === "fulfilled") {
        setPolicy(networkRes.value.routing_policy);
      } else {
        firstError ??= networkRes.reason;
      }
      if (profilesRes.status === "fulfilled") {
        setProfileName(
          profilesRes.value.find((profile) => profile.is_active)?.name,
        );
      } else {
        firstError ??= profilesRes.reason;
      }

      if (firstError !== undefined) {
        setError(normalizeCommandError(firstError).code);
      }
    } finally {
      setBusy("idle");
    }
  }, []);

  useEffect(() => {
    void Promise.resolve().then(load);
  }, [load]);

  useEffect(() => {
    let disposed = false;
    const listeners = [
      onRoutingOverridesChanged((response) => {
        if (disposed) return;
        setDraft(response.set);
        setValidation(response.validation);
        void getOutboundCatalog()
          .then((entries) => {
            if (!disposed) setCatalog(entries);
          })
          .catch(() => undefined);
      }),
      onRoutingPolicyChanged((status) => {
        if (!disposed) setPolicy(status.routing_policy);
      }),
      onNetworkSettingsChanged((status) => {
        if (!disposed) setPolicy(status.routing_policy);
      }),
    ];
    return () => {
      disposed = true;
      void Promise.all(listeners).then((items) =>
        items.forEach((unlisten) => unlisten()),
      );
    };
  }, []);

  const customOutboundEntries = useMemo(
    () =>
      (draft?.groups ?? [])
        .filter((group) => group.enabled)
        .map((group) => ({
          id: `custom_group:${group.id}`,
          display_name: group.name || t("routing.unnamedGroup"),
          kind: "custom_group" as const,
          available: true,
        })),
    [draft?.groups, t],
  );
  const outbounds = useMemo(
    () => [
      ...catalog.filter((entry) => entry.kind !== "custom_group"),
      ...customOutboundEntries,
    ],
    [catalog, customOutboundEntries],
  );

  async function validate() {
    if (!draft) return;
    setBusy("validating");
    setError(undefined);
    setNotice(undefined);
    try {
      const next = await validateRoutingOverrides(draft);
      setValidation(next);
      if (next.valid) {
        setNotice(t("routing.validated"));
      }
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy("idle");
    }
  }

  async function save() {
    if (!draft) return;
    setBusy("saving");
    setError(undefined);
    setNotice(undefined);
    try {
      const response = await applyRoutingOverrides(draft);
      setDraft(response.set);
      setValidation(response.validation);
      setCatalog(await getOutboundCatalog());
      setNotice(t("routing.saved"));
    } catch (cause) {
      const appError = normalizeCommandError(cause);
      setError(appError.code);
      if (VALIDATION_ERROR_CODES.has(appError.code)) {
        try {
          setValidation(await validateRoutingOverrides(draft));
        } catch {
          // Preserve the primary apply error when secondary validation fails.
        }
      }
    } finally {
      setBusy("idle");
    }
  }

  async function preview(rule: RoutingRule) {
    const target = previewTargets[rule.id]?.trim();
    if (!target || !draft) return;
    setError(undefined);
    try {
      const result = await previewRoutingRule(rule, target, draft);
      setPreviews((current) => ({
        ...current,
        [rule.id]: `${result.materialized_rule} · ${
          result.matches === null
            ? t("routing.previewUnknown")
            : result.matches
              ? t("routing.previewMatch")
              : t("routing.previewNoMatch")
        }`,
      }));
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    }
  }

  if (!draft && busy === "loading") {
    return (
      <section className="panel" role="status">
        {t("common.working")}
      </section>
    );
  }

  return (
    <section className="page routing-page" aria-busy={busy !== "idle"}>
      <div className="routing-summary" aria-label={t("routing.summary")}>
        <div className="panel routing-summary-card">
          <small>{t("routing.policy")}</small>
          <strong>
            {policy
              ? t(`network.policies.${policy}.name`)
              : t("common.unknown")}
          </strong>
        </div>
        <div className="panel routing-summary-card">
          <small>{t("routing.activeProfile")}</small>
          <strong>{profileName ?? t("routing.noProfile")}</strong>
        </div>
        <div className="panel routing-summary-card">
          <small>{t("routing.revision")}</small>
          <strong>{draft?.revision ?? 0}</strong>
        </div>
        <div className="panel routing-summary-card">
          <small>{t("routing.validation")}</small>
          <strong
            className={validation?.valid ? "status-good" : "status-warning"}
          >
            {validation?.valid
              ? t("routing.valid")
              : t("routing.needsAttention")}
          </strong>
        </div>
      </div>

      {policy === "global_proxy" || policy === "direct" ? (
        <p className="callout" role="status">
          {t("routing.policyInactiveNotice")}
        </p>
      ) : null}

      <DnsSettingsPanel />

      <TunExclusionsPanel />

      <section className="panel routing-section">
        <div className="panel-heading">
          <div>
            <p className="eyebrow">{t("routing.rulesEyebrow")}</p>
            <h2>{t("routing.rules")}</h2>
            <p>{t("routing.rulesDescription")}</p>
          </div>
          <button
            type="button"
            disabled={!draft}
            onClick={() =>
              updateDraft((current) => ({
                ...current,
                rules: [...current.rules, newRule(t("routing.newRule"))],
              }))
            }
          >
            {t("routing.addRule")}
          </button>
        </div>
        {draft?.rules.length ? (
          <div className="routing-list">
            {draft.rules.map((rule, index) => (
              <article className="routing-editor" key={rule.id}>
                <div className="routing-editor-toolbar">
                  <SwitchControl
                    checked={rule.enabled}
                    label={rule.name || t("routing.newRule")}
                    onCheckedChange={(enabled) =>
                      updateDraft((current) => ({
                        ...current,
                        rules: current.rules.map((item) =>
                          item.id === rule.id ? { ...item, enabled } : item,
                        ),
                      }))
                    }
                  />
                  <span>{index + 1}</span>
                  <button
                    type="button"
                    aria-label={t("routing.moveUp")}
                    disabled={index === 0}
                    onClick={() =>
                      updateDraft((current) => ({
                        ...current,
                        rules: move(current.rules, index, -1),
                      }))
                    }
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    aria-label={t("routing.moveDown")}
                    disabled={index === draft.rules.length - 1}
                    onClick={() =>
                      updateDraft((current) => ({
                        ...current,
                        rules: move(current.rules, index, 1),
                      }))
                    }
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      updateDraft((current) => ({
                        ...current,
                        rules: [
                          ...current.rules.slice(0, index + 1),
                          {
                            ...rule,
                            id: newId(),
                            name: `${rule.name} ${t("routing.copySuffix")}`,
                          },
                          ...current.rules.slice(index + 1),
                        ],
                      }))
                    }
                  >
                    {t("routing.duplicate")}
                  </button>
                  <button
                    type="button"
                    className="danger-button"
                    onClick={() =>
                      updateDraft((current) => ({
                        ...current,
                        rules: current.rules.filter(
                          (item) => item.id !== rule.id,
                        ),
                      }))
                    }
                  >
                    {t("routing.delete")}
                  </button>
                </div>
                <div className="routing-form-grid">
                  <label>
                    {t("routing.name")}
                    <input
                      value={rule.name}
                      onChange={(event) =>
                        updateDraft((current) => ({
                          ...current,
                          rules: current.rules.map((item) =>
                            item.id === rule.id
                              ? { ...item, name: event.target.value }
                              : item,
                          ),
                        }))
                      }
                    />
                  </label>
                  <label>
                    {t("routing.matcher")}
                    <select
                      value={rule.matcher.kind}
                      onChange={(event) =>
                        updateDraft((current) => ({
                          ...current,
                          rules: current.rules.map((item) =>
                            item.id === rule.id
                              ? {
                                  ...item,
                                  matcher: {
                                    kind: event.target.value as RuleMatcherKind,
                                    value: item.matcher.value,
                                  },
                                }
                              : item,
                          ),
                        }))
                      }
                    >
                      {matcherKinds.map((kind) => (
                        <option key={kind} value={kind}>
                          {t(`routing.matcherKinds.${kind}`)}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label>
                    {t("routing.value")}
                    <input
                      value={rule.matcher.value}
                      onChange={(event) =>
                        updateDraft((current) => ({
                          ...current,
                          rules: current.rules.map((item) =>
                            item.id === rule.id
                              ? {
                                  ...item,
                                  matcher: {
                                    ...item.matcher,
                                    value: event.target.value,
                                  },
                                }
                              : item,
                          ),
                        }))
                      }
                    />
                  </label>
                  <label>
                    {t("routing.outbound")}
                    <select
                      value={rule.outbound}
                      onChange={(event) =>
                        updateDraft((current) => ({
                          ...current,
                          rules: current.rules.map((item) =>
                            item.id === rule.id
                              ? { ...item, outbound: event.target.value }
                              : item,
                          ),
                        }))
                      }
                    >
                      {!outbounds.some(
                        (outbound) => outbound.id === rule.outbound,
                      ) ? (
                        <option value={rule.outbound}>{rule.outbound}</option>
                      ) : null}
                      {outbounds.map((outbound) => (
                        <option key={outbound.id} value={outbound.id}>
                          {outbound.display_name}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>
                <div className="routing-preview">
                  <input
                    aria-label={t("routing.previewTarget")}
                    placeholder={t("routing.previewPlaceholder")}
                    value={previewTargets[rule.id] ?? ""}
                    onChange={(event) =>
                      setPreviewTargets((current) => ({
                        ...current,
                        [rule.id]: event.target.value,
                      }))
                    }
                  />
                  <button
                    type="button"
                    disabled={!previewTargets[rule.id]?.trim()}
                    onClick={() => void preview(rule)}
                  >
                    {t("routing.preview")}
                  </button>
                  {previews[rule.id] ? <code>{previews[rule.id]}</code> : null}
                </div>
              </article>
            ))}
          </div>
        ) : (
          <p className="routing-empty">{t("routing.rulesEmpty")}</p>
        )}
      </section>

      <section className="panel routing-section">
        <div className="panel-heading">
          <div>
            <p className="eyebrow">{t("routing.groupsEyebrow")}</p>
            <h2>{t("routing.groups")}</h2>
            <p>{t("routing.groupsDescription")}</p>
          </div>
          <button
            type="button"
            disabled={!draft}
            onClick={() =>
              updateDraft((current) => ({
                ...current,
                groups: [
                  ...current.groups,
                  {
                    id: newId(),
                    name: nextUniqueGroupName(
                      t("routing.newGroup"),
                      current.groups,
                    ),
                    enabled: true,
                    kind: "select",
                    selectors: [{ kind: "source", value: "active" }],
                  },
                ],
              }))
            }
          >
            {t("routing.addGroup")}
          </button>
        </div>
        {draft?.groups.length ? (
          <div className="routing-list">
            {draft.groups.map((group, groupIndex) => (
              <article className="routing-editor" key={group.id}>
                <div className="routing-editor-toolbar">
                  <SwitchControl
                    checked={group.enabled}
                    label={group.name}
                    onCheckedChange={(enabled) =>
                      updateDraft((current) => ({
                        ...current,
                        groups: current.groups.map((item) =>
                          item.id === group.id ? { ...item, enabled } : item,
                        ),
                      }))
                    }
                  />
                  <span>{groupIndex + 1}</span>
                  <button
                    type="button"
                    aria-label={t("routing.moveUp")}
                    disabled={groupIndex === 0}
                    onClick={() =>
                      updateDraft((current) => ({
                        ...current,
                        groups: move(current.groups, groupIndex, -1),
                      }))
                    }
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    aria-label={t("routing.moveDown")}
                    disabled={groupIndex === draft.groups.length - 1}
                    onClick={() =>
                      updateDraft((current) => ({
                        ...current,
                        groups: move(current.groups, groupIndex, 1),
                      }))
                    }
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    className="danger-button"
                    onClick={() =>
                      updateDraft((current) => ({
                        ...current,
                        groups: current.groups.filter(
                          (item) => item.id !== group.id,
                        ),
                      }))
                    }
                  >
                    {t("routing.delete")}
                  </button>
                </div>
                <div className="routing-form-grid">
                  <label>
                    {t("routing.name")}
                    <input
                      value={group.name}
                      onChange={(event) =>
                        updateDraft((current) => ({
                          ...current,
                          groups: current.groups.map((item) =>
                            item.id === group.id
                              ? { ...item, name: event.target.value }
                              : item,
                          ),
                        }))
                      }
                    />
                  </label>
                  <label>
                    {t("routing.groupType")}
                    <select
                      value={group.kind}
                      onChange={(event) =>
                        updateDraft((current) => ({
                          ...current,
                          groups: current.groups.map((item) =>
                            item.id === group.id
                              ? {
                                  ...item,
                                  kind: event.target.value as CustomGroupKind,
                                }
                              : item,
                          ),
                        }))
                      }
                    >
                      {groupKinds.map((kind) => (
                        <option key={kind} value={kind}>
                          {t(`routing.groupKinds.${kind}`)}
                        </option>
                      ))}
                    </select>
                  </label>
                </div>
                <div className="routing-selectors">
                  {group.selectors.map((selector, selectorIndex) => (
                    <div
                      className="routing-selector"
                      key={`${group.id}-${selectorIndex}`}
                    >
                      <select
                        aria-label={t("routing.selectorType")}
                        value={selector.kind}
                        onChange={(event) => {
                          const replacement = defaultSelector(
                            event.target.value as GroupSelector["kind"],
                            draft.groups.filter((item) => item.id !== group.id),
                          );
                          updateDraft((current) => ({
                            ...current,
                            groups: current.groups.map((item) =>
                              item.id === group.id
                                ? {
                                    ...item,
                                    selectors: item.selectors.map(
                                      (entry, index) =>
                                        index === selectorIndex
                                          ? replacement
                                          : entry,
                                    ),
                                  }
                                : item,
                            ),
                          }));
                        }}
                      >
                        {selectorKinds.map((kind) => (
                          <option key={kind} value={kind}>
                            {t(`routing.selectorKinds.${kind}`)}
                          </option>
                        ))}
                      </select>
                      {selector.kind === "source" ? (
                        <span>{t("routing.activeSource")}</span>
                      ) : selector.kind === "group" ? (
                        <select
                          aria-label={t("routing.selectorValue")}
                          value={selector.value}
                          onChange={(event) =>
                            updateDraft((current) => ({
                              ...current,
                              groups: current.groups.map((item) =>
                                item.id === group.id
                                  ? {
                                      ...item,
                                      selectors: item.selectors.map(
                                        (entry, index) =>
                                          index === selectorIndex
                                            ? {
                                                kind: "group",
                                                value: event.target.value,
                                              }
                                            : entry,
                                      ),
                                    }
                                  : item,
                              ),
                            }))
                          }
                        >
                          <option value="">{t("routing.chooseGroup")}</option>
                          {draft.groups
                            .filter((item) => item.id !== group.id)
                            .map((item) => (
                              <option key={item.id} value={item.id}>
                                {item.name}
                              </option>
                            ))}
                        </select>
                      ) : selector.kind === "node" ? (
                        <select
                          aria-label={t("routing.selectorValue")}
                          value={selector.value}
                          onChange={(event) =>
                            updateDraft((current) => ({
                              ...current,
                              groups: current.groups.map((item) =>
                                item.id === group.id
                                  ? {
                                      ...item,
                                      selectors: item.selectors.map(
                                        (entry, index) =>
                                          index === selectorIndex
                                            ? {
                                                kind: "node",
                                                value: event.target.value,
                                              }
                                            : entry,
                                      ),
                                    }
                                  : item,
                              ),
                            }))
                          }
                        >
                          <option value="">
                            {t("routing.chooseOutbound")}
                          </option>
                          {catalog
                            .filter(
                              (entry) =>
                                entry.kind === "node" ||
                                entry.kind === "source_group",
                            )
                            .map((entry) => (
                              <option key={entry.id} value={entry.id}>
                                {entry.display_name}
                              </option>
                            ))}
                        </select>
                      ) : (
                        <input
                          aria-label={t("routing.selectorValue")}
                          value={selector.value}
                          onChange={(event) => {
                            const value = event.target.value;
                            updateDraft((current) => ({
                              ...current,
                              groups: current.groups.map((item) =>
                                item.id === group.id
                                  ? {
                                      ...item,
                                      selectors: item.selectors.map(
                                        (entry, index) =>
                                          index === selectorIndex
                                            ? ({
                                                ...entry,
                                                value,
                                              } as GroupSelector)
                                            : entry,
                                      ),
                                    }
                                  : item,
                              ),
                            }));
                          }}
                        />
                      )}
                      <button
                        type="button"
                        aria-label={t("routing.delete")}
                        onClick={() =>
                          updateDraft((current) => ({
                            ...current,
                            groups: current.groups.map((item) =>
                              item.id === group.id
                                ? {
                                    ...item,
                                    selectors: item.selectors.filter(
                                      (_, index) => index !== selectorIndex,
                                    ),
                                  }
                                : item,
                            ),
                          }))
                        }
                      >
                        ×
                      </button>
                    </div>
                  ))}
                  <button
                    type="button"
                    onClick={() =>
                      updateDraft((current) => ({
                        ...current,
                        groups: current.groups.map((item) =>
                          item.id === group.id
                            ? {
                                ...item,
                                selectors: [
                                  ...item.selectors,
                                  { kind: "source", value: "active" },
                                ],
                              }
                            : item,
                        ),
                      }))
                    }
                  >
                    {t("routing.addSelector")}
                  </button>
                </div>
              </article>
            ))}
          </div>
        ) : (
          <p className="routing-empty">{t("routing.groupsEmpty")}</p>
        )}
      </section>

      {validation?.issues.length ? (
        <section className="panel routing-validation" role="status">
          <h2>{t("routing.validationIssues")}</h2>
          <ul>
            {validation.issues.map((issue, index) => (
              <li key={`${issue.path}-${index}`}>
                {t(`errors.${issue.code}`, { defaultValue: issue.code })}{" "}
                <code>{issue.path}</code>
              </li>
            ))}
          </ul>
        </section>
      ) : null}

      {error ? (
        <p className="callout error" role="alert">
          {t(`errors.${error}`, { defaultValue: t("errors.unknown") })}
        </p>
      ) : null}
      {notice ? (
        <p className="callout" role="status">
          {notice}
        </p>
      ) : null}

      <div className="routing-actions">
        <button
          type="button"
          disabled={busy !== "idle"}
          onClick={() => void load()}
        >
          {t("common.refresh")}
        </button>
        <button
          type="button"
          disabled={busy !== "idle" || !draft}
          onClick={() => void validate()}
        >
          {busy === "validating"
            ? t("routing.validating")
            : t("routing.validate")}
        </button>
        <button
          type="button"
          className="primary-action"
          disabled={busy !== "idle" || !draft}
          onClick={() => void save()}
        >
          {busy === "saving" ? t("routing.saving") : t("routing.save")}
        </button>
      </div>
    </section>
  );
}
