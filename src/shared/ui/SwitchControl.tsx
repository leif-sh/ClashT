interface SwitchControlProps {
  checked: boolean;
  disabled?: boolean;
  label: string;
  onCheckedChange: (checked: boolean) => void;
}

export function SwitchControl({
  checked,
  disabled = false,
  label,
  onCheckedChange,
}: SwitchControlProps) {
  return (
    <button
      aria-checked={checked}
      aria-label={label}
      className="switch-control"
      disabled={disabled}
      onClick={() => onCheckedChange(!checked)}
      role="switch"
      title={label}
      type="button"
    >
      <span className="switch-control-thumb" aria-hidden="true">
        <svg viewBox="0 0 12 12">
          {checked ? <path d="m3 6.1 1.8 1.8L9 3.8" /> : <path d="M3.5 6h5" />}
        </svg>
      </span>
    </button>
  );
}
