import type { PropsWithChildren } from "react";

export function SettingsSection({
  title,
  description,
  children,
}: PropsWithChildren<{ title: string; description: string }>) {
  return (
    <details className="panel settings-section">
      <summary>
        <span className="settings-section-label">
          <strong>{title}</strong>
          <span>{description}</span>
        </span>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="m9 5 7 7-7 7" />
        </svg>
      </summary>
      <div className="settings-section-content">{children}</div>
    </details>
  );
}
