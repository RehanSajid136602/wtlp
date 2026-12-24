import { useState } from "react";
import type { HelpEntry } from "../helpText";

interface HelpTipProps {
  entry: HelpEntry;
  dark: boolean;
  align?: "left" | "right";
}

export function HelpTip({ entry, dark, align = "left" }: HelpTipProps) {
  const [open, setOpen] = useState(false);

  const badgeCls = dark
    ? "border-zinc-700 bg-zinc-900 text-zinc-400 hover:border-emerald-500/70 hover:text-emerald-300"
    : "border-zinc-300 bg-zinc-100 text-zinc-500 hover:border-emerald-600/70 hover:text-emerald-700";

  const popCls = dark
    ? "border-zinc-700 bg-zinc-900 text-zinc-100 shadow-xl shadow-black/50"
    : "border-zinc-200 bg-white text-zinc-900 shadow-lg shadow-zinc-300/60";

  const mutedCls = dark ? "text-zinc-300" : "text-zinc-600";
  const posCls = align === "right" ? "right-0" : "left-0";

  return (
    <span
      className="relative inline-flex items-center align-middle"
      onMouseEnter={() => setOpen(true)}
      onMouseLeave={() => setOpen(false)}
    >
      <button
        type="button"
        aria-label={`Help: ${entry.title}`}
        onFocus={() => setOpen(true)}
        onBlur={() => setOpen(false)}
        className={`inline-flex h-4 w-4 items-center justify-center rounded-full border text-[10px] font-semibold leading-none transition ${badgeCls}`}
      >
        ?
      </button>
      {open && (
        <span
          role="tooltip"
          className={`pointer-events-none absolute top-5 ${posCls} z-50 w-60 rounded-lg border p-2.5 text-left text-[11px] font-normal leading-snug ${popCls}`}
        >
          <span className="block font-semibold text-emerald-400 mb-1">{entry.title}</span>
          <span className={`block mb-1.5 ${mutedCls}`}>{entry.what}</span>
          <span className="block rounded bg-emerald-500/10 border border-emerald-500/20 px-1.5 py-1 text-[10px] text-emerald-300">
            <strong className="font-semibold">Recommended:</strong> {entry.recommended}
          </span>
        </span>
      )}
    </span>
  );
}
