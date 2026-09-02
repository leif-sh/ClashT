import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { NetworkQuickControls } from "../../features/network/NetworkQuickControls";
import { useProxyCatalog } from "../../features/proxies/useProxyCatalog";
import { ChainAndSpeedPanel } from "../../features/proxies/ChainAndSpeedPanel";
import {
  loadProxyViewPreferences,
  saveProxyViewPreferences,
  type ProxySortMode,
} from "./proxyViewPreferences";

export function ProxiesPage() {
  const { t } = useTranslation();
  const proxies = useProxyCatalog();
  const [query, setQuery] = useState("");
  const [source, setSource] = useState("all");
  const [tool, setTool] = useState<"chain" | "speed" | null>(null);
  const [viewPreferences, setViewPreferences] = useState(
    loadProxyViewPreferences,
  );
  const { availability, sort } = viewPreferences;
  const profileId = proxies.catalog?.profile_id;
  const preferredGroup = profileId
    ? viewPreferences.groupByProfile[profileId]
    : null;

  const updateViewPreferences = (next: Partial<typeof viewPreferences>) => {
    const preferences = { ...viewPreferences, ...next };
    setViewPreferences(preferences);
    saveProxyViewPreferences(preferences);
  };

  let currentGroup = proxies.catalog?.groups.find(
    (item) => item.name === "GLOBAL",
  );
  const visitedGroups = new Set<string>();
  while (currentGroup?.current && !visitedGroups.has(currentGroup.name)) {
    visitedGroups.add(currentGroup.name);
    const nestedGroup = proxies.catalog?.groups.find(
      (item) => item.name === currentGroup?.current,
    );
    if (!nestedGroup) break;
    currentGroup = nestedGroup;
  }
  const group =
    proxies.catalog?.groups.find((item) => item.name === preferredGroup) ??
    currentGroup ??
    proxies.catalog?.groups[0] ??
    null;
  const currentNode = group?.current ?? null;
  const selectedGroup = group?.name ?? null;
  const sources = useMemo(() => {
    const values = new Set<string>();
    for (const node of group?.nodes ?? []) {
      const match = /^\[([^\]]+)]\s/.exec(node.name);
      if (match) values.add(match[1]);
    }
    return [...values].sort((left, right) => left.localeCompare(right));
  }, [group]);
  const nodes = useMemo(() => {
    if (!group) return [];
    const needle = query.trim().toLocaleLowerCase();
    return group.nodes
      .filter((node) => {
        const result = proxies.delayResults[node.name];
        const currentAvailability = result?.status ?? node.availability;
        return (
          (!needle ||
            node.name.toLocaleLowerCase().includes(needle) ||
            node.proxy_type.toLocaleLowerCase().includes(needle)) &&
          (node.name === currentNode ||
            availability === "all" ||
            currentAvailability === availability) &&
          (source === "all" || node.name.startsWith(`[${source}] `))
        );
      })
      .sort((left, right) => {
        if (left.name === currentNode) return -1;
        if (right.name === currentNode) return 1;
        if (sort === "name") return left.name.localeCompare(right.name);
        const leftDelay =
          proxies.delayResults[left.name]?.delay_ms ??
          left.delay_ms ??
          Number.MAX_SAFE_INTEGER;
        const rightDelay =
          proxies.delayResults[right.name]?.delay_ms ??
          right.delay_ms ??
          Number.MAX_SAFE_INTEGER;
        return leftDelay - rightDelay || left.name.localeCompare(right.name);
      });
  }, [
    availability,
    currentNode,
    group,
    proxies.delayResults,
    query,
    sort,
    source,
  ]);

  if (tool) {
    return (
      <div className="page proxies-page">
        <ChainAndSpeedPanel
          profileId={proxies.catalog?.profile_id ?? null}
          currentExit={
            proxies.catalog?.groups.find((item) => item.name === "GLOBAL")
              ?.current ?? null
          }
          coreRunning={proxies.catalog?.core_running ?? false}
          onBack={() => setTool(null)}
          view={tool}
        />
      </div>
    );
  }

  return (
    <div className="page proxies-page">
      <NetworkQuickControls
        onOpenChain={() => setTool("chain")}
        onOpenSpeed={() => setTool("speed")}
      />

      {proxies.errorCode ? (
        <p className="callout error" role="alert">
          {t(`errors.${proxies.errorCode}`, {
            defaultValue: t("errors.unknown"),
          })}
        </p>
      ) : null}

      <section
        className="panel proxy-workspace"
        aria-labelledby="proxy-catalog-title"
      >
        <div className="proxy-toolbar">
          <div>
            <p className="eyebrow">PROXY CATALOG</p>
            <h2 id="proxy-catalog-title">{t("proxies.catalogTitle")}</h2>
          </div>
          <label className="proxy-search">
            <span>{t("proxies.search")}</span>
            <input
              onChange={(event) => setQuery(event.target.value)}
              placeholder={t("proxies.searchPlaceholder")}
              type="search"
              value={query}
            />
          </label>
          <label>
            <span>{t("proxies.filter")}</span>
            <select
              value={availability}
              onChange={(event) =>
                updateViewPreferences({
                  availability: event.target.value as typeof availability,
                })
              }
            >
              <option value="all">{t("proxies.filters.all")}</option>
              <option value="available">
                {t("proxies.filters.available")}
              </option>
              <option value="unknown">{t("proxies.filters.unknown")}</option>
              <option value="timeout">{t("proxies.filters.timeout")}</option>
              <option value="failed">{t("proxies.filters.failed")}</option>
            </select>
          </label>
          {sources.length > 0 && (
            <label>
              <span>{t("proxies.source")}</span>
              <select
                value={source}
                onChange={(event) => setSource(event.target.value)}
              >
                <option value="all">{t("proxies.sourcesAll")}</option>
                {sources.map((item) => (
                  <option key={item} value={item}>
                    {item}
                  </option>
                ))}
              </select>
            </label>
          )}
          <label>
            <span>{t("proxies.sort")}</span>
            <select
              value={sort}
              onChange={(event) =>
                updateViewPreferences({
                  sort: event.target.value as ProxySortMode,
                })
              }
            >
              <option value="name">{t("proxies.sorts.name")}</option>
              <option value="delay">{t("proxies.sorts.delay")}</option>
            </select>
          </label>
          <div className="actions proxy-toolbar-actions">
            {proxies.activeJob ? (
              <button onClick={() => void proxies.cancelBatch()}>
                {t("proxies.cancelTest", {
                  completed: proxies.activeJob.completed,
                  total: proxies.activeJob.total,
                })}
              </button>
            ) : (
              <button
                disabled={
                  !proxies.catalog?.core_running || !group?.nodes.length
                }
                onClick={() => void proxies.startBatch(group?.name ?? null)}
              >
                {t("proxies.testGroup")}
              </button>
            )}
          </div>
        </div>

        {proxies.loading ? (
          <div className="proxy-empty" role="status">
            {t("common.working")}
          </div>
        ) : !proxies.catalog ? (
          <div className="proxy-empty">
            <strong>{t("proxies.noProfile")}</strong>
            <p>{t("proxies.noProfileDescription")}</p>
          </div>
        ) : proxies.catalog.groups.length === 0 ? (
          <div className="proxy-empty">
            <strong>{t("proxies.empty")}</strong>
            <p>{t("proxies.emptyDescription")}</p>
          </div>
        ) : (
          <div className="proxy-browser">
            <aside className="proxy-groups" aria-label={t("proxies.groups")}>
              {proxies.catalog.groups.map((item) => (
                <button
                  aria-pressed={item.name === selectedGroup}
                  className={item.name === selectedGroup ? "active" : ""}
                  key={item.name}
                  onClick={() =>
                    profileId &&
                    updateViewPreferences({
                      groupByProfile: {
                        ...viewPreferences.groupByProfile,
                        [profileId]: item.name,
                      },
                    })
                  }
                >
                  <span>
                    <strong>{item.name}</strong>
                    <small>{t(`proxies.groupKind.${item.kind}`)}</small>
                  </span>
                  <span className="group-count">{item.nodes.length}</span>
                </button>
              ))}
            </aside>

            <div className="proxy-nodes">
              <div className="proxy-context">
                <div>
                  <strong>{group?.name}</strong>
                  <span>{group?.current ?? t("proxies.noSelection")}</span>
                </div>
                <span
                  className={`status-pill ${proxies.catalog.core_running ? "status-running" : "status-pending"}`}
                >
                  <span aria-hidden="true" />
                  {proxies.catalog.core_running
                    ? t("proxies.online")
                    : t("proxies.offline")}
                </span>
              </div>

              {nodes.length === 0 ? (
                <div className="proxy-empty compact">
                  {t("proxies.noResults")}
                </div>
              ) : (
                <div className="node-list">
                  {nodes.map((node) => {
                    const result = proxies.delayResults[node.name];
                    const nodeAvailability =
                      result?.status ?? node.availability;
                    const delay = result?.delay_ms ?? node.delay_ms;
                    const selected = group?.current === node.name;
                    return (
                      <article
                        className={selected ? "node-row selected" : "node-row"}
                        key={node.name}
                      >
                        <button
                          aria-pressed={selected}
                          className="node-select"
                          disabled={
                            !group?.selectable || proxies.operation !== null
                          }
                          onClick={() =>
                            group && void proxies.select(group.name, node.name)
                          }
                        >
                          <span
                            className={`node-indicator availability-${nodeAvailability}`}
                            aria-hidden="true"
                          />
                          <span className="node-identity">
                            <strong>{node.name}</strong>
                            <small>
                              {/^\[([^\]]+)]\s/.exec(node.name)?.[1] && (
                                <span className="source-tag">
                                  {/^\[([^\]]+)]\s/.exec(node.name)?.[1]}
                                </span>
                              )}
                              {node.proxy_type}
                            </small>
                          </span>
                          {selected ? (
                            <span className="current-mark">
                              {t("proxies.current")}
                            </span>
                          ) : null}
                        </button>
                        <span
                          className={`node-delay availability-${nodeAvailability}`}
                        >
                          {delay === null
                            ? t(`proxies.availability.${nodeAvailability}`)
                            : `${delay} ms`}
                        </span>
                        <button
                          className="delay-button"
                          disabled={
                            !proxies.catalog?.core_running ||
                            proxies.operation !== null ||
                            proxies.activeJob !== null
                          }
                          onClick={() => void proxies.testOne(node.name)}
                        >
                          {proxies.operation === `delay:${node.name}`
                            ? t("common.working")
                            : t("proxies.test")}
                        </button>
                      </article>
                    );
                  })}
                </div>
              )}
            </div>
          </div>
        )}
      </section>
    </div>
  );
}
