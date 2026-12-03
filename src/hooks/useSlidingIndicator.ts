import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";

let lastInputModality: "pointer" | "keyboard" = "pointer";
let modalityListenerInstalled = false;

function ensureModalityListener() {
  if (modalityListenerInstalled || typeof window === "undefined") return;
  modalityListenerInstalled = true;
  window.addEventListener(
    "keydown",
    (event) => {
      if (event.metaKey || event.ctrlKey || event.altKey) return;
      lastInputModality = "keyboard";
    },
    { capture: true, passive: true },
  );
  window.addEventListener(
    "pointerdown",
    () => {
      lastInputModality = "pointer";
    },
    { capture: true, passive: true },
  );
}

export function getInputModality(): "pointer" | "keyboard" {
  ensureModalityListener();
  return lastInputModality;
}

export function prefersReducedMotion(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

export function isCompactViewport(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return window.matchMedia("(max-width: 900px)").matches;
}

interface RectBox {
  x: number;
  y: number;
  w: number;
  h: number;
  radius: string;
}

function measureRelative(container: HTMLElement, target: HTMLElement): RectBox | null {
  const cRect = container.getBoundingClientRect();
  const tRect = target.getBoundingClientRect();
  if (tRect.width === 0 && tRect.height === 0) return null;
  const style = getComputedStyle(target);
  return {
    x: tRect.left - cRect.left + container.scrollLeft,
    y: tRect.top - cRect.top + container.scrollTop,
    w: tRect.width,
    h: tRect.height,
    radius: style.borderRadius || "var(--litera-radius)",
  };
}

export interface SlidingIndicatorOptions {
  /** CSS selector matched inside `containerRef` to locate the active item. */
  activeSelector: string;
  /** Change trigger (e.g. active route, tab key, selected ID). */
  activeKey: string | number | null | undefined;
  /** Axis hint for subtle stretch/squash while traveling. Auto-detected if omitted. */
  axis?: "x" | "y" | "auto";
  /** Desktop pointer duration in ms (keyboard automatically shortens by ~30%, compact lengthens). */
  durationMs?: number;
  /** Squash factor along perpendicular axis at mid-travel (0.12 = 12% squash). */
  squash?: number;
}

/**
 * Drives one persistent visual indicator element that glides continuously
 * between active items using transforms only (no width/height/top/left reflow
 * animation), with mid-flight interruption support, subtle travel stretch,
 * silent ResizeObserver sync, and reduced-motion crossfade fallback.
 */
export function useSlidingIndicator(
  containerRef: RefObject<HTMLElement | null>,
  options: SlidingIndicatorOptions,
) {
  const { activeSelector, activeKey, axis = "auto", durationMs = 240, squash = 0.13 } = options;
  const indicatorRef = useRef<HTMLSpanElement | null>(null);
  const lastBoxRef = useRef<RectBox | null>(null);
  const lastKeyRef = useRef<string | number | null | undefined>(activeKey);
  const animRef = useRef<Animation | null>(null);

  const useIsoLayoutEffect = typeof document === "undefined" ? useEffect : useLayoutEffect;

  useEffect(() => {
    ensureModalityListener();
  }, []);

  const placeInstant = (indicator: HTMLSpanElement, box: RectBox) => {
    animRef.current?.cancel();
    animRef.current = null;
    indicator.style.opacity = "1";
    indicator.style.width = `${box.w}px`;
    indicator.style.height = `${box.h}px`;
    indicator.style.borderRadius = box.radius;
    indicator.style.transform = `translate3d(${box.x}px, ${box.y}px, 0)`;
    lastBoxRef.current = box;
  };

  useIsoLayoutEffect(() => {
    const container = containerRef.current;
    const indicator = indicatorRef.current;
    if (!container || !indicator) return;

    const target = container.querySelector<HTMLElement>(activeSelector);
    if (!target) {
      animRef.current?.cancel();
      animRef.current = null;
      indicator.style.opacity = "0";
      lastBoxRef.current = null;
      lastKeyRef.current = activeKey;
      return;
    }

    const nextBox = measureRelative(container, target);
    if (!nextBox) {
      indicator.style.opacity = "0";
      return;
    }

    // Read visual mid-flight position if currently animating so interruptions are seamless.
    let fromBox = lastBoxRef.current;
    if (animRef.current && animRef.current.playState === "running") {
      const liveRect = measureRelative(container, indicator);
      if (liveRect) fromBox = liveRect;
    }

    const keyChanged = lastKeyRef.current !== activeKey;
    lastKeyRef.current = activeKey;

    if (!fromBox || !keyChanged) {
      placeInstant(indicator, nextBox);
      return;
    }

    const dx = fromBox.x - nextBox.x;
    const dy = fromBox.y - nextBox.y;
    const sameSpot = Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5 &&
      Math.abs(fromBox.w - nextBox.w) < 0.5 && Math.abs(fromBox.h - nextBox.h) < 0.5;

    if (sameSpot || typeof indicator.animate !== "function") {
      placeInstant(indicator, nextBox);
      return;
    }

    placeInstant(indicator, nextBox);

    if (prefersReducedMotion()) {
      animRef.current = indicator.animate(
        [{ opacity: 0.4 }, { opacity: 1 }],
        { duration: 150, easing: "ease-out" },
      );
      return;
    }

    const modality = getInputModality();
    const compact = isCompactViewport();
    const baseMs = compact ? Math.round(durationMs * 1.35) : durationMs;
    const duration = modality === "keyboard" ? Math.round(baseMs * 0.72) : baseMs;

    const sx = nextBox.w > 0 ? fromBox.w / nextBox.w : 1;
    const sy = nextBox.h > 0 ? fromBox.h / nextBox.h : 1;

    const travelAxis = axis === "auto" ? (Math.abs(dx) >= Math.abs(dy) ? "x" : "y") : axis;
    const dist = travelAxis === "x" ? Math.abs(dx) : Math.abs(dy);
    const applyStretch = dist > 8 && squash > 0;

    // Leading edge leaves first & trailing edge follows -> subtle stretch along
    // travel axis and gentle perpendicular squash (~12-15%) at peak velocity.
    const midX = nextBox.x + dx * 0.32;
    const midY = nextBox.y + dy * 0.32;
    const midSx = applyStretch
      ? travelAxis === "x"
        ? Math.min(1.18, ((sx + 1) / 2) * (1 + squash * 0.85))
        : Math.max(0.84, ((sx + 1) / 2) * (1 - squash))
      : (sx + 1) / 2;
    const midSy = applyStretch
      ? travelAxis === "y"
        ? Math.min(1.18, ((sy + 1) / 2) * (1 + squash * 0.85))
        : Math.max(0.84, ((sy + 1) / 2) * (1 - squash))
      : (sy + 1) / 2;

    const animation = indicator.animate(
      [
        {
          transform: `translate3d(${fromBox.x}px, ${fromBox.y}px, 0) scale(${sx}, ${sy})`,
          borderRadius: fromBox.radius,
        },
        {
          offset: 0.38,
          transform: `translate3d(${midX}px, ${midY}px, 0) scale(${midSx}, ${midSy})`,
          borderRadius: nextBox.radius,
        },
        {
          transform: `translate3d(${nextBox.x}px, ${nextBox.y}px, 0) scale(1, 1)`,
          borderRadius: nextBox.radius,
        },
      ],
      {
        duration,
        easing: "cubic-bezier(0.32, 0.72, 0, 1)",
        fill: "none",
      },
    );
    animRef.current = animation;
    animation.onfinish = () => {
      if (animRef.current === animation) animRef.current = null;
    };
    animation.oncancel = () => {
      if (animRef.current === animation) animRef.current = null;
    };
  }, [containerRef, activeSelector, activeKey, axis, durationMs, squash]);

  // Silently re-snap on resize without triggering a transition.
  useEffect(() => {
    const container = containerRef.current;
    if (!container || typeof ResizeObserver === "undefined") return;
    const sync = () => {
      const indicator = indicatorRef.current;
      if (!indicator) return;
      const target = container.querySelector<HTMLElement>(activeSelector);
      if (!target) return;
      const box = measureRelative(container, target);
      if (box) placeInstant(indicator, box);
    };
    const observer = new ResizeObserver(sync);
    observer.observe(container);
    return () => observer.disconnect();
  }, [containerRef, activeSelector]);

  return indicatorRef;
}
