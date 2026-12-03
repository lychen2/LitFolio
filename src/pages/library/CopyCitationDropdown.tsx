import { useRef, useState } from "react";
import { api, type Paper } from "@/lib/api";
import { Check } from "@/components/icons";
import { useSlidingIndicator } from "@/hooks/useSlidingIndicator";

const CITE_STYLES = [
  { value: "apa", label: "APA" },
  { value: "ieee", label: "IEEE" },
  { value: "gb/t7714", label: "GB/T 7714" },
  { value: "chicago", label: "Chicago" },
] as const;

export function CopyCitationDropdown({
  paper,
  onClose,
}: {
  paper: Paper;
  onClose: () => void;
}) {
  const [copied, setCopied] = useState(false);
  const [hovered, setHovered] = useState<string | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const highlightRef = useSlidingIndicator(menuRef, {
    activeSelector: hovered ? `[data-cite-style="${hovered}"]` : "[data-cite-style='__none__']",
    activeKey: hovered,
    axis: "y",
    durationMs: 150,
    squash: 0.08,
  });

  async function handleCopy(style: string) {
    const text = await api.exportCitations([paper.id], style);
    await navigator.clipboard.writeText(text);
    setCopied(true);
    setTimeout(() => {
      setCopied(false);
      onClose();
    }, 1200);
  }

  return (
    <div
      ref={menuRef}
      data-align="end"
      onMouseLeave={() => setHovered(null)}
      className="litera-popover-panel litera-menu-has-highlight absolute right-0 top-full mt-1 z-10 bg-litera-paper border border-litera-line rounded-lg shadow-lg p-1 min-w-[140px]"
    >
      <span ref={highlightRef} aria-hidden="true" className="litera-menu-highlight" />
      {CITE_STYLES.map((style) => (
        <button
          key={style.value}
          data-cite-style={style.value}
          onMouseEnter={() => setHovered(style.value)}
          onFocus={() => setHovered(style.value)}
          onClick={() => handleCopy(style.value)}
          className="litera-menu-item w-full px-2.5 py-1.5 text-xs text-left text-litera-text"
        >
          {copied ? <Check className="h-4 w-4" aria-label={style.label} /> : style.label}
        </button>
      ))}
    </div>
  );
}
