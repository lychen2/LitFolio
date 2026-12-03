import { useEffect, useLayoutEffect, useRef } from "react";
import { FileUp, Spinner, CheckCircle2, XCircle } from "@/components/icons";
import { useT } from "@/i18n/I18nProvider";
import type { PdfImportSummary } from "@/lib/api";
import { prefersReducedMotion } from "@/hooks/useSlidingIndicator";

interface DropZoneOverlayProps {
  isDragging: boolean;
  importing: boolean;
  result: PdfImportSummary | null;
  onDismiss: () => void;
}

type OverlayPhase = "hidden" | "dragging" | "importing" | "result";

const useIsoLayoutEffect = typeof document === "undefined" ? useEffect : useLayoutEffect;

export function DropZoneOverlay({
  isDragging,
  importing,
  result,
  onDismiss,
}: DropZoneOverlayProps) {
  const t = useT();
  const cardRef = useRef<HTMLDivElement>(null);
  const prevBoxRef = useRef<{ w: number; h: number } | null>(null);
  const prevPhaseRef = useRef<OverlayPhase>("hidden");

  const phase: OverlayPhase = importing
    ? "importing"
    : result
      ? "result"
      : isDragging
        ? "dragging"
        : "hidden";

  useEffect(() => {
    if (!result) return;
    const timer = setTimeout(onDismiss, 4000);
    return () => clearTimeout(timer);
  }, [result, onDismiss]);

  // Keep one persistent opaque container and FLIP-morph its scale across
  // dragging -> importing -> result without unmounting or swapping cards.
  useIsoLayoutEffect(() => {
    const card = cardRef.current;
    const prevPhase = prevPhaseRef.current;
    prevPhaseRef.current = phase;

    if (phase === "hidden" || !card) {
      prevBoxRef.current = null;
      return;
    }

    const rect = card.getBoundingClientRect();
    const nextBox = { w: rect.width, h: rect.height };
    const prevBox = prevBoxRef.current;
    prevBoxRef.current = nextBox;

    if (
      prevPhase === "hidden" ||
      prevPhase === phase ||
      !prevBox ||
      nextBox.w <= 0 ||
      nextBox.h <= 0 ||
      typeof card.animate !== "function"
    ) {
      return;
    }

    if (prefersReducedMotion()) {
      card.animate([{ opacity: 0.7 }, { opacity: 1 }], { duration: 150, easing: "ease-out" });
      return;
    }

    const sx = prevBox.w / nextBox.w;
    const sy = prevBox.h / nextBox.h;
    if (Math.abs(sx - 1) < 0.02 && Math.abs(sy - 1) < 0.02) return;

    card.getAnimations().forEach((a) => a.cancel());
    card.animate(
      [
        { transform: `scale(${sx}, ${sy})` },
        { transform: "scale(1, 1)" },
      ],
      {
        duration: 240,
        easing: "cubic-bezier(0.32, 0.72, 0, 1)",
      },
    );
  }, [phase]);

  if (phase === "hidden") return null;

  const isDashed = phase === "dragging";
  const paddingClass = phase === "dragging" ? "p-10 gap-3" : phase === "importing" ? "p-8 gap-3" : "p-6 gap-2 cursor-pointer";

  return (
    <div
      className="fixed inset-0 z-[100] flex items-center justify-center pointer-events-none"
      style={{ pointerEvents: importing ? "auto" : "none" }}
    >
      <div
        ref={cardRef}
        onClick={phase === "result" ? onDismiss : undefined}
        className={`litera-modal-enter pointer-events-auto flex flex-col items-center rounded-2xl bg-litera-paper shadow-xl transition-colors duration-200 ${paddingClass} ${
          isDashed
            ? "border-2 border-dashed border-litera-accent"
            : "border border-litera-line"
        }`}
      >
        {phase === "dragging" && (
          <>
            <FileUp className="h-10 w-10 text-litera-accent" />
            <div className="text-base font-medium text-litera-text">
              {t("drop.title")}
            </div>
            <div className="text-xs text-litera-mute">{t("drop.hint")}</div>
          </>
        )}

        {phase === "importing" && (
          <>
            <Spinner className="h-8 w-8 text-litera-accent animate-spin" />
            <div className="text-sm text-litera-text">{t("drop.importing")}</div>
          </>
        )}

        {phase === "result" && result && (
          <>
            {result.failed.length === 0 ? (
              <>
                <CheckCircle2 className="h-7 w-7 text-litera-success" />
                <div className="text-sm text-litera-text">
                  {t("drop.done", { ok: String(result.imported.length) })}
                </div>
              </>
            ) : result.imported.length === 0 ? (
              <>
                <XCircle className="h-7 w-7 text-litera-error" />
                <div className="text-sm text-litera-error">
                  {result.failed.map((f) => f.error).join("; ")}
                </div>
              </>
            ) : (
              <>
                <CheckCircle2 className="h-7 w-7 text-litera-warn" />
                <div className="text-sm text-litera-text">
                  {t("drop.doneWithFail", {
                    ok: String(result.imported.length),
                    fail: String(result.failed.length),
                  })}
                </div>
              </>
            )}
            <div className="text-[11px] text-litera-mute mt-1">
              {t("common.open")} / {t("nav.library")}
            </div>
          </>
        )}
      </div>
    </div>
  );
}
