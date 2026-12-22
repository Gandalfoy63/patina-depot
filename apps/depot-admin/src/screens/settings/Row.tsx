import type { ReactNode } from "react";

/** Label and help on the left, the control and what there is to say about it on the right. */
export function Row({
  name,
  id,
  label,
  help,
  helpId,
  children,
}: {
  /** The setting's name, to find its control after a refused save. */
  name: string;
  /** The control's id, or `undefined` when there is no single one. */
  id?: string;
  label: string;
  help: string;
  helpId?: string;
  children: ReactNode;
}) {
  return (
    <div
      data-setting={name}
      className="grid gap-x-8 gap-y-3 py-4 first:pt-0 last:pb-0 lg:grid-cols-[minmax(0,5fr)_minmax(0,6fr)]"
    >
      <div className="flex flex-col gap-1">
        {id ? (
          <label htmlFor={id} className="font-semibold">
            {label}
          </label>
        ) : (
          <span className="font-semibold">{label}</span>
        )}
        <p id={helpId} className="text-fg-muted">
          {help}
        </p>
      </div>
      <div className="flex min-w-0 flex-col items-start gap-2">{children}</div>
    </div>
  );
}

export function Rows({ children }: { children: ReactNode }) {
  return <div className="flex flex-col divide-y divide-border">{children}</div>;
}
