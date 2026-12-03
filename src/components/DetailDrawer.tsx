import { useCallback, useEffect, useLayoutEffect, useRef } from "react";
import type { PointerEvent as ReactPointerEvent, ReactNode } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { X } from "@/components/icons";
import { useT } from "@/i18n/I18nProvider";
import {
  getInputModality,
  isCompactViewport,
  prefersReducedMotion,
} from "@/hooks/useSlidingIndicator";

export interface DrawerTransitionOrigin {
  rowRect: DOMRect;
  titleRect?: DOMRect | null;
  getReturnRect?: () => DOMRect | null;
  getReturnElement?: () => HTMLElement | null;
}

type DetailDrawerProps = {
  onClose: () => void;
  size?: "standard" | "compact";
  origin?: DrawerTransitionOrigin | null;
  actions: ReactNode;
  notification?: ReactNode;
  children: ReactNode;
} & (
  | { title: string; eyebrow: string; translatedTitle?: string | null }
  | { label: string; heading: ReactNode }
);

const CONTINUOUS = "cubic-bezier(0.32, 0.72, 0, 1)";

function isVisibleRect(rect: DOMRect | null | undefined): rect is DOMRect {
  if (!rect || rect.width < 12 || rect.height < 12) return false;
  if (typeof window === "undefined") return false;
  return rect.bottom > 0 && rect.top < window.innerHeight && rect.right > 0 && rect.left < window.innerWidth;
}

function computeRowFoldInsets(targetRect: DOMRect, sheetRect: DOMRect) {
  const topInset = Math.max(0, Math.min(sheetRect.height - 44, targetRect.top - sheetRect.top));
  const bottomInset = Math.max(0, Math.min(sheetRect.height - topInset - 44, sheetRect.bottom - targetRect.bottom));
  const leftInset = Math.max(0, Math.min(sheetRect.width - 120, targetRect.left - sheetRect.left));
  const rightInset = Math.max(0, Math.min(sheetRect.width - leftInset - 120, sheetRect.right - targetRect.right));
  const rowMidX = targetRect.left + targetRect.width / 2;
  const sheetMidX = sheetRect.left + sheetRect.width / 2;
  const dx = Math.max(-44, Math.min(28, (rowMidX - sheetMidX) * 0.14));
  const rowMidY = targetRect.top + targetRect.height / 2;
  const sheetMidY = sheetRect.top + sheetRect.height / 2;
  const dy = Math.max(-34, Math.min(34, (rowMidY - sheetMidY) * 0.16));
  return {
    clip: `inset(${Math.round(topInset)}px ${Math.round(rightInset)}px ${Math.round(bottomInset)}px ${Math.round(leftInset)}px round 12px)`,
    dx: Math.round(dx),
    dy: Math.round(dy),
  };
}

export function DetailDrawer(props: DetailDrawerProps) {
  const { onClose, size = "standard", origin, actions, notification, children } = props;
  const t = useT();
  const opener = useRef<HTMLElement | null>(null);
  const closeButton = useRef<HTMLButtonElement>(null);
  const overlayRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const innerRef = useRef<HTMLDivElement>(null);
  const headerRef = useRef<HTMLElement>(null);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const closingRef = useRef(false);
  const dragRef = useRef<{ startX: number; startY: number; active: boolean; lastDx: number; lastTime: number; velocity: number } | null>(null);
  const width = size === "compact" ? "w-[640px] max-w-[92vw]" : "w-[760px] max-w-[94vw]";

  const useIsoLayoutEffect = typeof document === "undefined" ? useEffect : useLayoutEffect;

  // Entrance: lift an opaque sheet from the clicked row's exact band using
  // distortion-free clip-path + gentle glide (1:1 typography at every frame).
  useIsoLayoutEffect(() => {
    const content = contentRef.current;
    const overlay = overlayRef.current;
    const header = headerRef.current;
    const body = bodyRef.current;
    if (!content || typeof content.animate !== "function") return;

    const reduced = prefersReducedMotion();
    const compact = isCompactViewport();
    const modality = getInputModality();
    const baseOpenMs = compact ? 360 : 270;
    const duration = reduced ? 150 : modality === "keyboard" ? Math.round(baseOpenMs * 0.78) : baseOpenMs;

    overlay?.getAnimations().forEach((a) => a.cancel());
    overlay?.animate([{ opacity: 0 }, { opacity: 1 }], {
      duration: Math.round(duration * 0.78),
      easing: "ease-out",
    });

    if (reduced) {
      content.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 150, easing: "ease-out" });
      return;
    }

    const finalRect = content.getBoundingClientRect();
    const sourceRect = origin?.rowRect;

    if (isVisibleRect(sourceRect) && finalRect.width > 0 && finalRect.height > 0) {
      const fold = computeRowFoldInsets(sourceRect, finalRect);

      content.getAnimations().forEach((a) => a.cancel());
      content.animate(
        [
          {
            clipPath: fold.clip,
            transform: `translate3d(${fold.dx}px, 0, 0)`,
            opacity: 0.92,
          },
          {
            clipPath: "inset(0px 0px 0px 0px round 0px)",
            transform: "translate3d(0, 0, 0)",
            opacity: 1,
          },
        ],
        { duration, easing: CONTINUOUS },
      );

      if (header && typeof header.animate === "function") {
        header.getAnimations().forEach((a) => a.cancel());
        header.animate(
          [
            { opacity: 0.35, transform: `translate3d(0, ${fold.dy}px, 0)` },
            { opacity: 1, transform: "translate3d(0, 0, 0)" },
          ],
          { duration: Math.round(duration * 0.92), easing: CONTINUOUS },
        );
      }

      const titleEl = titleRef.current;
      const sourceTitle = origin?.titleRect;
      if (titleEl && isVisibleRect(sourceTitle)) {
        const targetTitle = titleEl.getBoundingClientRect();
        if (targetTitle.width > 0 && targetTitle.height > 0) {
          const tdy = Math.max(-24, Math.min(24, (sourceTitle.top - targetTitle.top) * 0.14));
          titleEl.getAnimations().forEach((a) => a.cancel());
          titleEl.animate(
            [
              { transform: `translate3d(0, ${tdy}px, 0)` },
              { transform: "translate3d(0, 0, 0)" },
            ],
            { duration, easing: CONTINUOUS },
          );
        }
      }

      if (body && typeof body.animate === "function") {
        body.getAnimations().forEach((a) => a.cancel());
        body.animate(
          [
            { opacity: 0, transform: "translate3d(0, 8px, 0)" },
            { opacity: 0, transform: "translate3d(0, 8px, 0)", offset: 0.32 },
            { opacity: 1, transform: "translate3d(0, 0, 0)" },
          ],
          { duration: duration + 55, easing: CONTINUOUS },
        );
      }
      return;
    }

    // Fallback when opened without a DOM origin (e.g., from CoreFrame iframe).
    content.getAnimations().forEach((a) => a.cancel());
    content.animate(
      [
        { transform: "translate3d(100%, 0, 0)" },
        { transform: "translate3d(0, 0, 0)" },
      ],
      { duration, easing: CONTINUOUS },
    );
  }, [origin]);

  const requestClose = useCallback((mode: "default" | "swipe" = "default") => {
    if (closingRef.current) return;
    closingRef.current = true;

    const content = contentRef.current;
    const overlay = overlayRef.current;
    const inner = innerRef.current;
    if (!content || typeof content.animate !== "function") {
      onClose();
      return;
    }

    const reduced = prefersReducedMotion();
    const compact = isCompactViewport();
    const duration = reduced ? 130 : compact ? 270 : 235;

    overlay?.getAnimations().forEach((a) => a.cancel());
    overlay?.animate([{ opacity: 1 }, { opacity: 0 }], {
      duration: Math.round(duration * 0.92),
      easing: "ease-out",
      fill: "forwards",
    });

    if (reduced) {
      const anim = content.animate([{ opacity: 1 }, { opacity: 0 }], {
        duration: 130,
        easing: "ease-out",
        fill: "forwards",
      });
      anim.onfinish = () => onClose();
      anim.oncancel = () => onClose();
      return;
    }

    const sheetRect = content.getBoundingClientRect();
    const liveReturnRect = mode === "swipe" ? null : (origin?.getReturnRect?.() ?? origin?.rowRect ?? null);

    // Symmetric fold-back into the clicked row:
    // 1. Inner typography glides gently toward the row and dissolves cleanly in the
    //    first 40% so no text is ever sliced or squashed.
    // 2. The clean opaque paper sheet folds its clip-path right back onto the row's
    //    vertical/horizontal band with rounded corners, then melts into the row.
    // 3. The source row receives a subtle landing highlight kiss as the sheet settles.
    if (isVisibleRect(liveReturnRect) && sheetRect.width > 0 && sheetRect.height > 0) {
      const fold = computeRowFoldInsets(liveReturnRect, sheetRect);

      if (inner && typeof inner.animate === "function") {
        inner.getAnimations().forEach((a) => a.cancel());
        inner.animate(
          [
            { opacity: 1, transform: "translate3d(0, 0, 0)" },
            { opacity: 0, transform: `translate3d(${Math.round(fold.dx * 0.4)}px, ${fold.dy}px, 0)` },
          ],
          { duration: Math.round(duration * 0.42), easing: "ease-out", fill: "forwards" },
        );
      }

      content.getAnimations().forEach((a) => a.cancel());
      const anim = content.animate(
        [
          {
            clipPath: "inset(0px 0px 0px 0px round 0px)",
            transform: "translate3d(0, 0, 0)",
            opacity: 1,
          },
          {
            offset: 0.66,
            clipPath: fold.clip,
            transform: `translate3d(${fold.dx}px, 0, 0)`,
            opacity: 0.96,
          },
          {
            clipPath: fold.clip,
            transform: `translate3d(${fold.dx}px, 0, 0)`,
            opacity: 0,
          },
        ],
        { duration, easing: CONTINUOUS, fill: "forwards" },
      );

      const returnEl = origin?.getReturnElement?.();
      if (returnEl && returnEl.isConnected && typeof returnEl.animate === "function") {
        returnEl.animate(
          [
            { backgroundColor: "color-mix(in srgb, var(--litera-accent) 16%, transparent)" },
            { backgroundColor: "transparent" },
          ],
          {
            delay: Math.round(duration * 0.52),
            duration: 360,
            easing: "ease-out",
          },
        );
      }

      anim.onfinish = () => onClose();
      anim.oncancel = () => onClose();
      return;
    }

    // Swipe-dismiss or offscreen-row fallback: slide cleanly out to the right.
    if (inner && typeof inner.animate === "function") {
      inner.getAnimations().forEach((a) => a.cancel());
      inner.animate(
        [{ opacity: 1 }, { opacity: 0 }],
        { duration: Math.min(95, Math.round(duration * 0.45)), easing: "ease-out", fill: "forwards" },
      );
    }
    content.getAnimations().forEach((a) => a.cancel());
    const currentTransform = content.style.transform || "translate3d(0, 0, 0)";
    const anim = content.animate(
      [
        { transform: currentTransform, opacity: 1 },
        { transform: "translate3d(100%, 0, 0)", opacity: 0.96 },
      ],
      { duration: Math.round(duration * 0.85), easing: CONTINUOUS, fill: "forwards" },
    );
    anim.onfinish = () => onClose();
    anim.oncancel = () => onClose();
  }, [onClose, origin]);

  // Touch swipe-right-to-dismiss on narrow/touch screens.
  function onPointerDown(event: ReactPointerEvent<HTMLDivElement>) {
    if (event.pointerType !== "touch" || closingRef.current) return;
    dragRef.current = {
      startX: event.clientX,
      startY: event.clientY,
      active: false,
      lastDx: 0,
      lastTime: performance.now(),
      velocity: 0,
    };
  }

  function onPointerMove(event: ReactPointerEvent<HTMLDivElement>) {
    const drag = dragRef.current;
    const content = contentRef.current;
    if (!drag || !content || closingRef.current) return;
    const dx = event.clientX - drag.startX;
    const dy = event.clientY - drag.startY;
    if (!drag.active) {
      if (Math.abs(dy) > Math.abs(dx) && Math.abs(dy) > 8) {
        dragRef.current = null;
        return;
      }
      if (dx > 12 && dx > Math.abs(dy) * 1.4) {
        drag.active = true;
      } else {
        return;
      }
    }
    const clamped = Math.max(0, dx);
    const now = performance.now();
    const dt = Math.max(1, now - drag.lastTime);
    drag.velocity = (clamped - drag.lastDx) / dt;
    drag.lastDx = clamped;
    drag.lastTime = now;
    const progress = Math.min(1, clamped / Math.max(240, content.offsetWidth));
    const scale = 1 - progress * 0.08;
    content.style.transform = `translate3d(${clamped}px, 0, 0) scale(${scale})`;
    if (overlayRef.current) overlayRef.current.style.opacity = String(1 - progress * 0.65);
  }

  function onPointerUp() {
    const drag = dragRef.current;
    const content = contentRef.current;
    dragRef.current = null;
    if (!drag?.active || !content || closingRef.current) return;
    const threshold = Math.max(90, content.offsetWidth * 0.28);
    if (drag.lastDx > threshold || drag.velocity > 0.55) {
      requestClose("swipe");
    } else {
      const currentTransform = content.style.transform;
      content.style.transform = "";
      if (overlayRef.current) overlayRef.current.style.opacity = "";
      if (typeof content.animate === "function") {
        content.animate(
          [{ transform: currentTransform }, { transform: "translate3d(0, 0, 0) scale(1)" }],
          { duration: 240, easing: CONTINUOUS },
        );
      }
    }
  }

  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open) requestClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay
          ref={overlayRef}
          className="fixed inset-0 z-[var(--z-modal-backdrop)] bg-[var(--litera-scrim)]"
        />
        <Dialog.Content
          ref={contentRef}
          aria-modal="true"
          aria-describedby={undefined}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
          onPointerCancel={onPointerUp}
          className={`${width} fixed inset-y-0 right-0 z-[var(--z-modal)] flex flex-col border-l border-litera-line bg-litera-paper shadow-2xl`}
          onOpenAutoFocus={(event) => {
            const active = document.activeElement;
            opener.current = active instanceof HTMLElement ? active : null;
            if (event.currentTarget instanceof HTMLElement) {
              event.preventDefault();
              event.currentTarget.focus({ preventScroll: true });
            }
          }}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
            if (opener.current?.isConnected) opener.current.focus({ preventScroll: true });
          }}
          onKeyDown={(event) => {
            if (event.target === event.currentTarget && event.key === "Tab" && event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey) {
              // Radix wraps from the first control, not from the dialog itself.
              closeButton.current?.focus({ preventScroll: true });
            }
          }}
          onEscapeKeyDown={(event) => {
            if (event.isComposing || event.keyCode === 229) {
              event.preventDefault();
              return;
            }
            const active = document.activeElement;
            const disclosure = active?.closest("details[open]");
            if (disclosure instanceof HTMLDetailsElement) {
              event.preventDefault();
              disclosure.open = false;
              disclosure.querySelector("summary")?.focus();
              return;
            }
            event.preventDefault();
            requestClose();
          }}
          onPointerDownOutside={(event) => {
            event.preventDefault();
            requestClose();
          }}
        >
          <div ref={innerRef} className="flex min-h-0 flex-1 flex-col">
            <header ref={headerRef} className="relative shrink-0 space-y-1 border-b border-litera-line py-4 pl-[var(--litera-page-inset)] pr-16">
              {"heading" in props ? (
                <>
                  <Dialog.Title className="sr-only">{props.label}</Dialog.Title>
                  {props.heading}
                </>
              ) : (
                <>
                  <p className="text-[11px] uppercase tracking-wider text-litera-accent2">{props.eyebrow}</p>
                  <Dialog.Title ref={titleRef} className="break-words font-serif text-xl leading-tight">{props.title}</Dialog.Title>
                  {props.translatedTitle && <p className="text-sm text-litera-accent">{props.translatedTitle}</p>}
                </>
              )}
              <button
                type="button"
                ref={closeButton}
                onClick={() => requestClose()}
                className="litera-icon-btn absolute right-4 top-4"
                aria-label={t("common.close")}
              >
                <X className="h-4 w-4" aria-hidden="true" />
              </button>
            </header>
            {actions}
            <div ref={bodyRef} className="min-h-0 flex-1 space-y-4 overflow-auto px-[var(--litera-page-inset)] py-4">{children}</div>
            {notification}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
