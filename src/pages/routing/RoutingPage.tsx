import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { normalizeCommandError } from "../../shared/api/errors";
import { getNetworkStatus, type RoutingPolicy } from "../../shared/api/network";
import { listProfiles } from "../../shared/api/profiles";
import {
  applyRoutingOverrides,
  getOutboundCatalog,
  getRoutingOverrides,
  previewRoutingRule,
  validateRoutingOverrides,
  type CustomGroupKind,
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

type BusyState = "loading" | "idle" | "validating" | "saving" | "rollback";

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

function defaultSelector(kind: GroupSelector["kind"]): GroupSelector {
  switch (kind) {
    case "source":
      return { kind, value: "active" };
    case "group":
      return { kind, value: "" };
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
  const [previewTargets, setPreviewTargets] = useState<Record<string, string>>(
    {},
  );
  const [previews, setPreviews] = useState<Record<string, string>>({});

  const load = useCallback(async () => {
    setBusy("loading");
    setError(undefined);
    try {
      const [response, outbounds, network, profiles] = await Promise.all([
        getRoutingOverrides(),
        getOutboundCatalog(),
        getNetworkStatus(),
        listProfiles(),
      ]);
      setDraft(response.set);
      setValidation(response.validation);
      setCatalog(outbounds);
      setPolicy(network.routing_policy);
      setProfileName(profiles.find((profile) => profile.is_active)?.name);
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy("idle");
    }
  }, []);

  useEffect(() => {
    void Promise.resolve().then(load);
  }, [load]);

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
    try {
      setValidation(await validateRoutingOverrides(draft));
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
    try {
      const response = await applyRoutingOverrides(draft);
      setDraft(response.set);
      setValidation(response.validation);
      setCatalog(await getOutboundCatalog());
    } catch (cause) {
      const appError = normalizeCommandError(cause);
      setError(appError.code);
      setBusy(
        appError.code === "routing_apply_rollback_failed" ? "rollback" : "idle",
      );
      return;
    }
    setBusy("idle");
  }

  async function preview(rule: RoutingRule) {
    const target = previewTargets[rule.id]?.trim();
    if (!target || !draft) return;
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
      {error ? (
        <p className="callout error" role="alert">
          {t(`errors.${error}`, { defaultValue: t("errors.unknown") })}
        </p>
      ) : null}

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
            onClick={() =>
              setDraft(
                (current) =>
                  current && {
                    ...current,
                    rules: [...current.rules, newRule(t("routing.newRule"))],
                  },
              )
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
                      setDraft(
                        (current) =>
                          current && {
                            ...current,
                            rules: current.rules.map((item) =>
                              item.id === rule.id ? { ...item, enabled } : item,
                            ),
                          },
                      )
                    }
                  />
                  <span>{index + 1}</span>
                  <button
                    type="button"
                    aria-label={t("routing.moveUp")}
                    disabled={index === 0}
                    onClick={() =>
                      setDraft(
                        (current) =>
                          current && {
                            ...current,
                            rules: move(current.rules, index, -1),
                          },
                      )
                    }
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    aria-label={t("routing.moveDown")}
                    disabled={index === draft.rules.length - 1}
                    onClick={() =>
                      setDraft(
                        (current) =>
                          current && {
                            ...current,
                            rules: move(current.rules, index, 1),
                          },
                      )
                    }
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      setDraft(
                        (current) =>
                          current && {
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
                          },
                      )
                    }
                  >
                    {t("routing.duplicate")}
                  </button>
                  <button
                    type="button"
                    className="danger-button"
                    onClick={() =>
                      setDraft(
                        (current) =>
                          current && {
                            ...current,
                            rules: current.rules.filter(
                              (item) => item.id !== rule.id,
                            ),
                          },
                      )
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
                        setDraft(
                          (current) =>
                            current && {
                              ...current,
                              rules: current.rules.map((item) =>
                                item.id === rule.id
                                  ? { ...item, name: event.target.value }
                                  : item,
                              ),
                            },
                        )
                      }
                    />
                  </label>
                  <label>
                    {t("routing.matcher")}
                    <select
                      value={rule.matcher.kind}
                      onChange={(event) =>
                        setDraft(
                          (current) =>
                            current && {
                              ...current,
                              rules: current.rules.map((item) =>
                                item.id === rule.id
                                  ? {
                                      ...item,
                                      matcher: {
                                        kind: event.target
                                          .value as RuleMatcherKind,
                                        value: item.matcher.value,
                                      },
                                    }
                                  : item,
                              ),
                            },
                        )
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
                        setDraft(
                          (current) =>
                            current && {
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
                            },
                        )
                      }
                    />
                  </label>
                  <label>
                    {t("routing.outbound")}
                    <select
                      value={rule.outbound}
                      onChange={(event) =>
                        setDraft(
                          (current) =>
                            current && {
                              ...current,
                              rules: current.rules.map((item) =>
                                item.id === rule.id
                                  ? { ...item, outbound: event.target.value }
                                  : item,
                              ),
                            },
                        )
                      }
                    >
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
                  <button type="button" onClick={() => void preview(rule)}>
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
            onClick={() =>
              setDraft(
                (current) =>
                  current && {
                    ...current,
                    groups: [
                      ...current.groups,
                      {
                        id: newId(),
                        name: t("routing.newGroup"),
                        enabled: true,
                        kind: "select",
                        selectors: [{ kind: "source", value: "active" }],
                      },
                    ],
                  },
              )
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
                      setDraft(
                        (current) =>
                          current && {
                            ...current,
                            groups: current.groups.map((item) =>
                              item.id === group.id
                                ? { ...item, enabled }
                                : item,
                            ),
                          },
                      )
                    }
                  />
                  <span>{groupIndex + 1}</span>
                  <button
                    type="button"
                    aria-label={t("routing.moveUp")}
                    disabled={groupIndex === 0}
                    onClick={() =>
                      setDraft(
                        (current) =>
                          current && {
                            ...current,
                            groups: move(current.groups, groupIndex, -1),
                          },
                      )
                    }
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    aria-label={t("routing.moveDown")}
                    disabled={groupIndex === draft.groups.length - 1}
                    onClick={() =>
                      setDraft(
                        (current) =>
                          current && {
                            ...current,
                            groups: move(current.groups, groupIndex, 1),
                          },
                      )
                    }
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    className="danger-button"
                    onClick={() =>
                      setDraft(
                        (current) =>
                          current && {
                            ...current,
                            groups: current.groups.filter(
                              (item) => item.id !== group.id,
                            ),
                          },
                      )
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
                        setDraft(
                          (current) =>
                            current && {
                              ...current,
                              groups: current.groups.map((item) =>
                                item.id === group.id
                                  ? { ...item, name: event.target.value }
                                  : item,
                              ),
                            },
                        )
                      }
                    />
                  </label>
                  <label>
                    {t("routing.groupType")}
                    <select
                      value={group.kind}
                      onChange={(event) =>
                        setDraft(
                          (current) =>
                            current && {
                              ...current,
                              groups: current.groups.map((item) =>
                                item.id === group.id
                                  ? {
                                      ...item,
                                      kind: event.target
                                        .value as CustomGroupKind,
                                    }
                                  : item,
                              ),
                            },
                        )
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
                          );
                          setDraft(
                            (current) =>
                              current && {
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
                              },
                          );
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
                            setDraft(
                              (current) =>
                                current && {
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
                                },
                            )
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
                            setDraft(
                              (current) =>
                                current && {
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
                                },
                            )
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
                            setDraft(
                              (current) =>
                                current && {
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
                                },
                            );
                          }}
                        />
                      )}
                      <button
                        type="button"
                        aria-label={t("routing.delete")}
                        onClick={() =>
                          setDraft(
                            (current) =>
                              current && {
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
                              },
                          )
                        }
                      >
                        ×
                      </button>
                    </div>
                  ))}
                  <button
                    type="button"
                    onClick={() =>
                      setDraft(
                        (current) =>
                          current && {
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
                          },
                      )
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
          disabled={busy !== "idle"}
          onClick={() => void validate()}
        >
          {busy === "validating"
            ? t("routing.validating")
            : t("routing.validate")}
        </button>
        <button
          type="button"
          className="primary-action"
          disabled={busy !== "idle"}
          onClick={() => void save()}
        >
          {busy === "saving"
            ? t("routing.saving")
            : busy === "rollback"
              ? t("routing.rollingBack")
              : t("routing.save")}
        </button>
      </div>
    </section>
  );
}
