import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";
import { prefersReducedMotion } from "./useSlidingIndicator";

interface FlipBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

export interface FlipListOptions {
  /** Duration in ms for moving surviving items (ease-in-out). */
  durationMs?: number;
  /** Whether newly inserted items fade in when sibling items also survived. */
  animateInsert?: boolean;
  /** Maximum number of children to animate per change to keep long lists 60fps. */
  maxAnimated?: number;
}

/**
 * FLIP reflow for keyed lists, chip bars, and filtered results.
 * Measures children carrying `data-flip-key` inside the visible viewport,
 * animates surviving items from old to new positions using transforms only,
 * skips window-resize reflows, and respects `prefers-reduced-motion`.
 */
export function useFlipList(
  containerRef: RefObject<HTMLElement | null>,
  orderKey: string,
  options: FlipListOptions = {},
) {
  const { durationMs = 260, animateInsert = true, maxAnimated = 40 } = options;
  const prevBoxesRef = useRef<Map<string, FlipBox>>(new Map());
  const prevOrderKeyRef = useRef<string | null>(null);
  const prevViewportRef = useRef<{ w: number; h: number }>({
    w: typeof window === "undefined" ? 0 : window.innerWidth,
    h: typeof window === "undefined" ? 0 : window.innerHeight,
  });

  const useIsoLayoutEffect = typeof document === "undefined" ? useEffect : useLayoutEffect;

  useIsoLayoutEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    if (prevOrderKeyRef.current === orderKey) return;
    prevOrderKeyRef.current = orderKey;

    const vw = typeof window === "undefined" ? 0 : window.innerWidth;
    const vh = typeof window === "undefined" ? 0 : window.innerHeight;
    const resized =
      vw !== prevViewportRef.current.w || vh !== prevViewportRef.current.h;
    prevViewportRef.current = { w: vw, h: vh };

    const items = Array.from(container.querySelectorAll<HTMLElement>("[data-flip-key]"));
    const nextBoxes = new Map<string, FlipBox>();
    const buffer = 220;

    for (const el of items) {
      const key = el.dataset.flipKey;
      if (!key) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width === 0 && rect.height === 0) continue;
      if (vh > 0 && (rect.bottom < -buffer || rect.top > vh + buffer)) continue;
      nextBoxes.set(key, {
        left: rect.left,
        top: rect.top,
        width: rect.width,
        height: rect.height,
      });
    }

    const prevBoxes = prevBoxesRef.current;
    prevBoxesRef.current = nextBoxes;

    if (resized || prevBoxes.size === 0 || prefersReducedMotion()) {
      return;
    }

    // Only animate when at least one item survived (avoids flying when switching to a brand new feed).
    let survivingCount = 0;
    for (const key of nextBoxes.keys()) {
      if (prevBoxes.has(key)) survivingCount++;
    }
    if (survivingCount === 0) return;

    let animated = 0;
    for (const el of items) {
      if (animated >= maxAnimated) break;
      const key = el.dataset.flipKey;
      if (!key || typeof el.animate !== "function") continue;
      const next = nextBoxes.get(key);
      if (!next) continue;

      const prev = prevBoxes.get(key);
      if (prev) {
        const dx = prev.left - next.left;
        const dy = prev.top - next.top;
        if (Math.abs(dx) < 1 && Math.abs(dy) < 1) continue;
        animated++;
        el.getAnimations().forEach((anim) => anim.cancel());
        el.animate(
          [
            { transform: `translate3d(${dx}px, ${dy}px, 0)` },
            { transform: "translate3d(0, 0, 0)" },
          ],
          {
            duration: durationMs,
            easing: "cubic-bezier(0.4, 0, 0.2, 1)",
          },
        );
      } else if (animateInsert) {
        animated++;
        el.getAnimations().forEach((anim) => anim.cancel());
        el.animate(
          [
            { opacity: 0, transform: "scale(0.97)" },
            { opacity: 0, transform: "scale(0.97)", offset: 0.35 },
            { opacity: 1, transform: "scale(1)" },
          ],
          {
            duration: durationMs,
            easing: "cubic-bezier(0.32, 0.72, 0, 1)",
          },
        );
      }
    }
  }, [containerRef, orderKey, durationMs, animateInsert, maxAnimated]);
}
