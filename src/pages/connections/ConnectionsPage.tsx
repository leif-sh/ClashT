import { useDeferredValue, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  closeAllConnections,
  closeConnection,
  prepareCloseAllConnections,
} from "../../shared/api/monitoring";
import { normalizeCommandError } from "../../shared/api/errors";
import { useMonitoring } from "../../features/monitoring/useMonitoring";
import { formatBytes, formatDuration } from "../../features/monitoring/format";
import {
  getChainDefinitions,
  onChainChanged,
  type ChainDefinition,
} from "../../shared/api/proxy";

const PAGE_SIZE = 100;
type SortKey = "traffic" | "started" | "destination";

export function ConnectionsPage() {
  const { t } = useTranslation();
  const monitor = useMonitoring(["connections"]);
  const [query, setQuery] = useState("");
  const deferredQuery = useDeferredValue(query);
  const [network, setNetwork] = useState("all");
  const [inbound, setInbound] = useState("all");
  const [rule, setRule] = useState("");
  const [route, setRoute] = useState("all");
  const [sort, setSort] = useState<SortKey>("traffic");
  const [page, setPage] = useState(0);
  const [closing, setClosing] = useState<string | null>(null);
  const [errorCode, setErrorCode] = useState<string | null>(null);
  const [activeChain, setActiveChain] = useState<ChainDefinition>();
  useEffect(() => {
    const refreshChain = () =>
      getChainDefinitions()
        .then((result) =>
          setActiveChain(
            result.definitions.find((definition) => definition.enabled),
          ),
        )
        .catch(() => setActiveChain(undefined));
    void refreshChain();
    const listener = onChainChanged(() => void refreshChain());
    return () => {
      void listener.then((unlisten) => unlisten());
    };
  }, []);
  const snapshot = monitor.connections;
  const filtered = useMemo(() => {
    const needle = deferredQuery.trim().toLocaleLowerCase();
    return (snapshot?.connections ?? [])
      .filter((item) => {
        const haystack = [
          item.destination,
          item.host,
          item.process_name,
          item.rule,
          item.rule_payload,
          item.outbound,
          ...item.chains,
        ]
          .filter(Boolean)
          .join(" ")
          .toLocaleLowerCase();
        return (
          (!needle || haystack.includes(needle)) &&
          (route === "all" || item.route_decision === route) &&
          (network === "all" || item.network === network) &&
          (inbound === "all" || item.inbound_type === inbound) &&
          (!rule || item.rule === rule)
        );
      })
      .sort((left, right) =>
        sort === "traffic"
          ? right.upload_bytes +
            right.download_bytes -
            (left.upload_bytes + left.download_bytes)
          : sort === "started"
            ? Date.parse(right.started_at ?? "") -
              Date.parse(left.started_at ?? "")
            : left.destination.localeCompare(right.destination),
      );
  }, [snapshot, deferredQuery, network, inbound, rule, route, sort]);
  const pageCount = Math.max(1, Math.ceil(filtered.length / PAGE_SIZE));
  const rows = filtered.slice(
    Math.min(page, pageCount - 1) * PAGE_SIZE,
    (Math.min(page, pageCount - 1) + 1) * PAGE_SIZE,
  );
  const { inboundOptions, ruleOptions } = useMemo(
    () => ({
      inboundOptions: [
        ...new Set(
          (snapshot?.connections ?? [])
            .map((item) => item.inbound_type)
            .filter(Boolean),
        ),
      ],
      ruleOptions: [
        ...new Set(
          (snapshot?.connections ?? [])
            .map((item) => item.rule)
            .filter((value): value is string => Boolean(value)),
        ),
      ],
    }),
    [snapshot],
  );

  const closeOne = async (id: string) => {
    if (!snapshot) return;
    setClosing(id);
    setErrorCode(null);
    try {
      await closeConnection(snapshot.session_id, id);
    } catch (error) {
      setErrorCode(normalizeCommandError(error).code);
    } finally {
      setClosing(null);
    }
  };
  const closeAll = async () => {
    if (!snapshot) return;
    try {
      const confirmation = await prepareCloseAllConnections(
        snapshot.session_id,
      );
      if (
        !window.confirm(
          t("connections.confirmCloseAll", {
            count: confirmation.connection_count,
          }),
        )
      )
        return;
      setClosing("all");
      await closeAllConnections(
        snapshot.session_id,
        confirmation.confirmation_token,
      );
    } catch (error) {
      setErrorCode(normalizeCommandError(error).code);
    } finally {
      setClosing(null);
    }
  };

  return (
    <div className="page connections-page">
      <section className="panel connection-workspace">
        <div className="connection-toolbar">
          <label>
            <span>{t("connections.search")}</span>
            <input
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
                setPage(0);
              }}
              placeholder={t("connections.searchPlaceholder")}
            />
          </label>
          <label>
            <span>{t("connections.network")}</span>
            <select
              value={network}
              onChange={(event) => {
                setNetwork(event.target.value);
                setPage(0);
              }}
            >
              <option value="all">{t("common.all")}</option>
              <option value="tcp">TCP</option>
              <option value="udp">UDP</option>
              <option value="unknown">{t("common.unknown")}</option>
            </select>
          </label>
          <label>
            <span>{t("connections.inbound")}</span>
            <select
              value={inbound}
              onChange={(event) => setInbound(event.target.value)}
            >
              <option value="all">{t("common.all")}</option>
              {inboundOptions.map((value) => (
                <option key={value}>{value}</option>
              ))}
            </select>
          </label>
          <label>
            <span>{t("connections.rule")}</span>
            <select
              value={rule}
              onChange={(event) => setRule(event.target.value)}
            >
              <option value="">{t("common.all")}</option>
              {ruleOptions.map((value) => (
                <option key={value}>{value}</option>
              ))}
            </select>
          </label>
          <label>
            <span>{t("connections.routeDecision")}</span>
            <select
              value={route}
              onChange={(event) => {
                setRoute(event.target.value);
                setPage(0);
              }}
            >
              <option value="all">{t("common.all")}</option>
              {(["direct", "proxy", "reject", "unknown"] as const).map(
                (value) => (
                  <option key={value} value={value}>
                    {t(`connections.route.${value}`)}
                  </option>
                ),
              )}
            </select>
          </label>
          <label>
            <span>{t("connections.sort")}</span>
            <select
              value={sort}
              onChange={(event) => setSort(event.target.value as SortKey)}
            >
              <option value="traffic">{t("connections.sortTraffic")}</option>
              <option value="started">{t("connections.sortStarted")}</option>
              <option value="destination">
                {t("connections.sortDestination")}
              </option>
            </select>
          </label>
          <button
            className="danger-button"
            disabled={!snapshot?.total_count || closing !== null}
            onClick={() => void closeAll()}
          >
            {closing === "all"
              ? t("common.working")
              : t("connections.closeAll")}
          </button>
        </div>
        <div className="connection-status" aria-live="polite">
          <span className={`monitor-badge phase-${monitor.status.connections}`}>
            {t(`monitoring.phase.${monitor.status.connections}`)}
          </span>
          <span>
            {snapshot?.truncated
              ? t("connections.truncated", {
                  visible: snapshot.visible_count,
                  total: snapshot.total_count,
                })
              : t("connections.count", { count: snapshot?.total_count ?? 0 })}
          </span>
        </div>
        {(errorCode ?? monitor.errorCode) ? (
          <p className="callout error" role="alert">
            {t(`errors.${errorCode ?? monitor.errorCode}`)}
          </p>
        ) : null}
        {!snapshot || snapshot.connections.length === 0 ? (
          <div className="monitor-empty">
            <strong>{t("connections.empty")}</strong>
            <p>{t("connections.emptyDescription")}</p>
          </div>
        ) : filtered.length === 0 ? (
          <div className="monitor-empty">{t("connections.noResults")}</div>
        ) : (
          <div className="connection-table-wrap">
            <table className="connection-table">
              <thead>
                <tr>
                  <th>{t("connections.destination")}</th>
                  <th>{t("connections.process")}</th>
                  <th>{t("connections.ruleChain")}</th>
                  <th>{t("monitoring.upload")}</th>
                  <th>{t("monitoring.download")}</th>
                  <th>{t("connections.duration")}</th>
                  <th>
                    <span className="sr-only">{t("connections.actions")}</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {rows.map((item) => (
                  <tr key={item.id}>
                    <td data-label={t("connections.destination")}>
                      <strong>{item.host || item.destination}</strong>
                      <small>
                        {item.network.toUpperCase()} ·{" "}
                        {item.inbound_type || "—"}
                      </small>
                    </td>
                    <td data-label={t("connections.process")}>
                      {item.process_name || "—"}
                    </td>
                    <td data-label={t("connections.ruleChain")}>
                      <span
                        className={`route-decision route-${item.route_decision}`}
                      >
                        {t(`connections.route.${item.route_decision}`)}
                      </span>
                      <details className="connection-rule-detail">
                        <summary>{item.rule || "—"}</summary>
                        <small>
                          {t("connections.rulePayload")}:{" "}
                          {item.rule_payload || "—"}
                          <br />
                          {t("connections.outbound")}: {item.outbound || "—"}
                          <br />
                          {t("connections.chain")}:{" "}
                          {formatConnectionChain(item.chains, activeChain)}
                        </small>
                      </details>
                    </td>
                    <td data-label={t("monitoring.upload")}>
                      {formatBytes(item.upload_bytes)}
                    </td>
                    <td data-label={t("monitoring.download")}>
                      {formatBytes(item.download_bytes)}
                    </td>
                    <td
                      data-label={t("connections.duration")}
                      title={item.started_at ?? undefined}
                    >
                      {formatDuration(item.started_at)}
                    </td>
                    <td>
                      <button
                        className="danger-button compact-button"
                        disabled={closing !== null}
                        aria-label={t("connections.closeOne", {
                          target: item.host || item.destination,
                        })}
                        onClick={() => void closeOne(item.id)}
                      >
                        {closing === item.id
                          ? t("common.working")
                          : t("connections.close")}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        {filtered.length > PAGE_SIZE ? (
          <div className="pagination">
            <button
              disabled={page <= 0}
              onClick={() => setPage((value) => value - 1)}
            >
              {t("common.previous")}
            </button>
            <span>
              {t("connections.page", {
                current: Math.min(page, pageCount - 1) + 1,
                total: pageCount,
              })}
            </span>
            <button
              disabled={page >= pageCount - 1}
              onClick={() => setPage((value) => value + 1)}
            >
              {t("common.next")}
            </button>
          </div>
        ) : null}
      </section>
    </div>
  );
}

function formatConnectionChain(
  raw: string[],
  active: ChainDefinition | undefined,
): string {
  if (active) {
    const managedExit = `__clasht_chain_${active.id.replaceAll("-", "")}_exit`;
    if (raw.includes(managedExit)) {
      return `${active.dialer.name} → ${active.exit.name}`;
    }
  }
  return raw.join(" → ") || "—";
}
