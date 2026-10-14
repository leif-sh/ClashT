import { memo } from "react";
import type { DelayProgress, ProxyNode } from "../../shared/api/proxy";

export const ProxyNodeRow = memo(function ProxyNodeRow({
  node,
  labels,
  result,
  selected,
  selectable,
  testable,
  testing,
  onSelect,
  onTest,
}: {
  node: ProxyNode;
  labels: {
    current: string;
    test: string;
    working: string;
    availability: Record<ProxyNode["availability"], string>;
  };
  result?: DelayProgress;
  selected: boolean;
  selectable: boolean;
  testable: boolean;
  testing: boolean;
  onSelect: (name: string) => void;
  onTest: (name: string) => void;
}) {
  const availability = result?.status ?? node.availability;
  const delay = result?.delay_ms ?? node.delay_ms;
  const source = /^\[([^\]]+)]\s/.exec(node.name)?.[1];
  return (
    <article className={selected ? "node-row selected" : "node-row"}>
      <button
        aria-pressed={selected}
        className="node-select"
        disabled={!selectable}
        onClick={() => onSelect(node.name)}
      >
        <span
          className={`node-indicator availability-${availability}`}
          aria-hidden="true"
        />
        <span className="node-identity">
          <strong>{node.name}</strong>
          <small>
            {source && <span className="source-tag">{source}</span>}
            {node.proxy_type}
          </small>
        </span>
        {selected && <span className="current-mark">{labels.current}</span>}
      </button>
      <span className={`node-delay availability-${availability}`}>
        {delay === null ? labels.availability[availability] : `${delay} ms`}
      </span>
      <button
        className="delay-button"
        disabled={!testable}
        onClick={() => onTest(node.name)}
      >
        {testing ? labels.working : labels.test}
      </button>
    </article>
  );
});
