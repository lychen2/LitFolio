import { Link, NavLink, useLocation } from "react-router-dom";
import { HardDrive, PanelLeftClose, PanelLeftOpen, Plus, Search } from "@/components/icons";
import { clsx } from "clsx";
import { useEffect, useRef, useState, type ComponentProps } from "react";
import { useT } from "@/i18n/I18nProvider";
import { visibleNavigation } from "@/lib/navigationRegistry";
import { useEnabledPluginIds } from "@/host/PluginSlot";
import { useSlidingIndicator } from "@/hooks/useSlidingIndicator";
import { LanguageSwitcher } from "@/components/LanguageSwitcher";

const IS_MAC = typeof navigator !== "undefined" && /Mac|iPhone|iPad/i.test(navigator.platform || navigator.userAgent);

export function AppNav({
  unseenCount,
  appVersion,
  storageBytes,
  showPinToggle,
  pinned,
  onTogglePin,
  onOpenPalette,
}: {
  unseenCount: number;
  appVersion: string | undefined;
  storageBytes: number | null;
  showPinToggle: boolean;
  pinned: boolean;
  onTogglePin: () => void;
  onOpenPalette?: () => void;
}) {
  const t = useT();
  const location = useLocation();
  const navRef = useRef<HTMLElement>(null);
  const { data: enabled } = useEnabledPluginIds();
  const { items: navItems, groups } = visibleNavigation(enabled);
  const items = new Map(navItems.map((item) => [item.to, item]));

  function isItemActive(path: string): boolean {
    if (path === "/library" && location.pathname.startsWith("/reader/")) return true;
    return location.pathname === path || location.pathname.startsWith(`${path}/`);
  }

  const activeNavPath = navItems.find((item) => isItemActive(item.to))?.to ?? location.pathname;
  const indicatorRef = useSlidingIndicator(navRef, {
    activeSelector: '.litera-nav-item[aria-current="page"]',
    activeKey: activeNavPath,
    axis: "y",
    durationMs: 240,
    squash: 0.12,
  });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="mb-3 flex items-center gap-2 px-1.5">
        <Link
          to="/library"
          className="group flex min-w-0 items-center gap-2.5 rounded-[var(--litera-radius)] py-0.5 pr-1 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-litera-focus"
          aria-label="Lucid"
        >
          <img
            src="/lucid.svg"
            alt=""
            width={28}
            height={28}
            draggable={false}
            className="litera-brand-mark h-7 w-7 shrink-0 rounded-[7px]"
          />
          <span className="nav-label litera-wordmark">Lucid</span>
        </Link>
        {showPinToggle && (
          <button
            onClick={onTogglePin}
            className="litera-icon-btn ml-auto"
            title={pinned ? t("shell.unpinNav") : t("shell.pinNav")}
            aria-label={pinned ? t("shell.unpinNav") : t("shell.pinNav")}
            aria-pressed={pinned}
          >
            {pinned ? <PanelLeftClose className="size-5" /> : <PanelLeftOpen className="size-5" />}
          </button>
        )}
      </div>

      {onOpenPalette && (
        <button
          type="button"
          onClick={onOpenPalette}
          className="litera-quick-search mb-4 max-[900px]:mx-auto max-[900px]:h-9 max-[900px]:w-9 max-[900px]:justify-center max-[900px]:px-0"
          title={`${t("palette.title")} (${IS_MAC ? "⌘K" : "Ctrl+K"})`}
          aria-label={t("palette.title")}
        >
          <Search className="size-4 shrink-0 text-litera-mute" aria-hidden="true" />
          <span className="nav-label min-w-0 flex-1 truncate text-left">{t("palette.title")}</span>
          <kbd className="nav-label litera-kbd shrink-0">{IS_MAC ? "⌘K" : "Ctrl K"}</kbd>
        </button>
      )}

      <NavLink
        to="/import"
        className="litera-btn-primary mb-5 hidden max-[900px]:mx-auto max-[900px]:inline-flex max-[900px]:h-9 max-[900px]:w-9 max-[900px]:p-0"
        title={t("nav.import")}
      >
        <Plus className="size-5" aria-hidden="true" />
        <span className="nav-label">{t("nav.import")}</span>
      </NavLink>

      <nav ref={navRef} aria-label={t("shell.navigation")} className="litera-nav-animated relative min-h-0 flex-1 overflow-y-auto">
        <span ref={indicatorRef} aria-hidden="true" className="litera-nav-indicator" />
        {groups.map((group) => (
          <div key={group.id} className="mb-5 last:mb-0">
            <div className="nav-label litera-section-label mb-1 px-2">{t(group.labelKey)}</div>
            <div className="space-y-0.5">
              {group.paths.map((path) => {
                const item = items.get(path);
                if (!item) return null;
                const Icon = item.icon;
                const active = isItemActive(path);
                return (
                  <Link
                    key={path}
                    to={path}
                    className={clsx(
                      "litera-nav-item min-h-9 max-[900px]:mx-auto max-[900px]:h-9 max-[900px]:w-9 max-[900px]:justify-center max-[900px]:p-0",
                      path === "/import" && "max-[900px]:hidden",
                    )}
                    title={t(item.labelKey)}
                    aria-current={active ? "page" : undefined}
                  >
                    <Icon className="size-5" aria-hidden="true" />
                    <span className="nav-label min-w-0 truncate">{t(item.labelKey)}</span>
                    {path === "/topic" && unseenCount > 0 && (
                      <span className="litera-badge ml-auto tabular-nums max-[900px]:hidden">
                        {unseenCount}
                      </span>
                    )}
                  </Link>
                );
              })}
            </div>
          </div>
        ))}
      </nav>

      <div className="nav-footer mt-5 flex flex-col gap-2 border-t border-litera-border px-2 pt-3 max-[900px]:items-center max-[900px]:px-0">
        <LanguageSwitcher />
        <div className="flex items-center gap-2 text-[11px] text-litera-mute max-[900px]:hidden">
          {appVersion ? <span>v{appVersion}</span> : null}
          {storageBytes != null && (
            <span className="flex items-center gap-1 tabular-nums">
              <HardDrive className="size-4" aria-hidden="true" />
              {fmtBytes(storageBytes)}
            </span>
          )}
        </div>
      </div>
    </div>
  );
}

export function AutoHideNav(props: ComponentProps<typeof AppNav>) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const triggerRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setOpen(false);
      requestAnimationFrame(() => triggerRef.current?.focus());
    };
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [open]);

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        onPointerEnter={(event) => { if (event.pointerType === "mouse") setOpen(true); }}
        onClick={() => setOpen(true)}
        className={clsx("litera-reader-nav-trigger group absolute inset-y-0 left-0 z-40 w-4 cursor-pointer focus-visible:outline focus-visible:outline-2 focus-visible:outline-inset focus-visible:outline-litera-focus", open && "pointer-events-none opacity-0")}
        title={t("shell.showNav")}
        aria-label={t("shell.showNav")}
        aria-expanded={open}
      >
        <PanelLeftOpen aria-hidden="true" className="hidden size-5" />
        <span className="absolute inset-y-0 left-0 w-1 bg-litera-border/70 transition-colors group-hover:bg-litera-accent/70" />
      </button>
      <aside
        aria-hidden={!open || undefined}
        data-open={open ? "true" : "false"}
        onMouseEnter={() => setOpen(true)}
        onMouseLeave={() => setOpen(false)}
        className="litera-sidebar litera-autohide-nav absolute inset-y-0 left-0 z-40 flex w-[232px] flex-col px-3 py-4 shadow-xl"
      >
        <AppNav {...props} />
        <button
          type="button"
          tabIndex={open ? 0 : -1}
          className="litera-btn mt-2"
          onClick={() => { setOpen(false); triggerRef.current?.focus(); }}
        >
          {t("common.close")}
        </button>
      </aside>
    </>
  );
}

function fmtBytes(bytes: number): string {
  if (bytes === 0) return "0B";
  const units = ["B", "KB", "MB", "GB"];
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  return `${(bytes / 1024 ** i).toFixed(i === 0 ? 0 : 1)}${units[i]}`;
}
