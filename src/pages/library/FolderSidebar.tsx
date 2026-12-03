import { useRef } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Spinner, X } from "@/components/icons";
import { api } from "@/lib/api";
import { useT } from "@/i18n/I18nProvider";
import { EmptyState, FolderButton, FolderTree, CreateButton } from "./FolderSidebarTree";
import { useNarrowLayout } from "@/hooks/useNarrowLayout";
import { useSlidingIndicator } from "@/hooks/useSlidingIndicator";

export function FolderSidebar({
  selectedId, onSelect, compactOpen, onClose, embedded = false,
}: {
  selectedId: number | null;
  onSelect: (id: number | null) => void;
  compactOpen: boolean;
  onClose: () => void;
  /** Renders inside a host drawer that already carries the title and close button. */
  embedded?: boolean;
}) {
  const t = useT();
  const qc = useQueryClient();
  const isCompact = useNarrowLayout(901);
  const {
    data: folders = [],
    isLoading,
    error: listError,
    refetch,
  } = useQuery({
    queryKey: ["folders"],
    queryFn: api.foldersList,
    retry: 1,
  });
  const create = useMutation({
    mutationFn: ({ name, parentId }: { name: string; parentId: number | null }) =>
      api.folderCreate(name, parentId),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["folders"] }),
  });
  const del = useMutation({
    mutationFn: (id: number) => api.folderDelete(id),
    onSuccess: () => {
      onSelect(null);
      qc.invalidateQueries({ queryKey: ["folders"] });
      qc.invalidateQueries({ queryKey: ["papers"] });
    },
  });

  const totalCount = folders.reduce((sum, f) => sum + f.paper_count, 0);
  const navRef = useRef<HTMLElement>(null);
  const indicatorRef = useSlidingIndicator(navRef, {
    activeSelector: 'button[aria-current="true"]',
    activeKey: selectedId ?? "all",
    axis: "y",
    durationMs: 210,
    squash: 0.12,
  });

  return (
    <aside
      data-open={!embedded && isCompact ? (compactOpen ? "true" : "false") : undefined}
      aria-hidden={!embedded && isCompact && !compactOpen ? true : undefined}
      className={
        embedded
          ? "h-full overflow-auto"
          : isCompact
            ? "litera-compact-drawer absolute inset-y-0 left-0 z-30 w-[260px] max-w-full overflow-auto border-r border-litera-border bg-litera-paper shadow-2xl"
            : "w-[240px] shrink-0 overflow-auto border-r border-litera-border bg-litera-paper/35 max-[1024px]:w-[205px]"
      }
    >
      {!embedded && (
        <div className="flex items-center justify-between gap-2 border-b border-litera-border px-3 py-3">
          <div className="litera-section-label">{t("folders.title")}</div>
          <div className="flex items-center gap-1">
            <CreateButton parentId={null} create={create} variant="header" />
            <button type="button" onClick={onClose} className="litera-icon-btn hidden h-7 w-7 max-[900px]:inline-flex" aria-label={t("common.close")} title={t("common.close")}>
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      )}
      {embedded && (
        <div className="flex items-center justify-end border-b border-litera-border px-3 py-2">
          <CreateButton parentId={null} create={create} variant="header" />
        </div>
      )}
      <nav ref={navRef} className="relative p-2 flex-1">
        <span ref={indicatorRef} aria-hidden="true" className="litera-tab-indicator rounded" />
        <FolderButton
          active={selectedId == null}
          label={t("folders.all")}
          count={null}
          depth={0}
          onClick={() => onSelect(null)}
        />
        {listError ? (
          <div className="mt-3 px-2 py-3 rounded border border-litera-error/50 bg-litera-error/10 text-[11px] text-litera-error leading-relaxed">
            <div className="font-medium mb-1">{t("folders.loadFailed")}</div>
            <div className="break-words text-litera-error">{String((listError as Error).message ?? listError)}</div>
            <button
              onClick={() => refetch()}
              className="mt-2 text-[11px] underline hover:text-litera-error"
            >
              {t("common.retry")}
            </button>
          </div>
        ) : isLoading ? (
          <div className="px-2 py-3 text-[11px] text-litera-mute flex items-center gap-1.5">
            <Spinner className="h-3 w-3 animate-spin" /> {t("common.loading")}
          </div>
        ) : folders.length === 0 ? (
          <EmptyState onCreate={(name) => create.mutate({ name, parentId: null })} pending={create.isPending} />
        ) : (
          <FolderTree
            folders={folders}
            parentId={null}
            depth={0}
            selectedId={selectedId}
            onSelect={onSelect}
            onDelete={(id) => del.mutate(id)}
            create={create}
          />
        )}
      </nav>
      {folders.length > 0 && (
        <div className="px-3 py-2 border-t border-litera-line text-[10px] text-litera-mute">
          {t("folders.summaryText", { count: folders.length, papers: totalCount })}
        </div>
      )}

      {create.error && <div className="px-3 py-2 text-xs text-litera-error">{String(create.error)}</div>}
      {del.error && <div className="px-3 py-2 text-xs text-litera-error">{String(del.error)}</div>}
    </aside>
  );
}
