import type { ReactNode } from "react";
import { cn } from "@/lib/cn";

/**
 * Smooth, interruptible CSS grid-row collapsible container.
 * Keeps layout expansion fluid (`0fr -> 1fr`) while fading inner content
 * cleanly and keeping closed content non-interactive (`visibility: hidden`).
 */
export function Collapsible({
  open,
  className,
  innerClassName,
  children,
}: {
  open: boolean;
  className?: string;
  innerClassName?: string;
  children: ReactNode;
}) {
  return (
    <div
      className={cn("litera-collapsible", className)}
      data-open={open ? "true" : "false"}
      aria-hidden={!open || undefined}
    >
      <div className={cn("litera-collapsible-inner", innerClassName)}>
        {children}
      </div>
    </div>
  );
}
