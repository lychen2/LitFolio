import { useMemo, useRef, useState } from "react";
import { Inbox, Spinner } from "@/components/icons";
import { type FeedItem, type FeedWithCounts, type TranslationResult } from "@/lib/api";
import type { DrawerTransitionOrigin } from "@/components/DetailDrawer";
import { useFlipList } from "@/hooks/useFlipList";
import { useT } from "@/i18n/I18nProvider";
import { FeedItemDetailDrawer } from "./FeedItemDetailDrawer";
import { FeedItemRow } from "./FeedItemRow";

export function ItemsList({
  items, isLoading, error, feeds, filtered,
}: {
  items: FeedItem[];
  isLoading: boolean;
  error: Error | null;
  feeds: FeedWithCounts[];
  filtered: boolean;
}) {
  const t = useT();
  const feedMap = useMemo(() => new Map(feeds.map((f) => [f.id, f])), [feeds]);
  const [translations, setTranslations] = useState<Map<string, TranslationResult>>(new Map());
  const [openState, setOpenState] = useState<{ item: FeedItem; origin: DrawerTransitionOrigin | null } | null>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const orderKey = useMemo(() => items.map((it) => it.id).join("|"), [items]);
  useFlipList(listRef, orderKey, { durationMs: 260 });

  function applyTranslation(itemId: string, result: TranslationResult) {
    setTranslations((m) => {
      const next = new Map(m);
      next.set(itemId, result);
      return next;
    });
  }

  if (error) {
    return <div className="p-6 text-sm text-litera-error">{t("feeds.itemsLoadFailed", { message: error.message })}</div>;
  }
  if (isLoading) return <LoadingItems />;
  if (items.length === 0) return <EmptyItems filtered={filtered} />;
  return (
    <>
      <ul ref={listRef} className="divide-y divide-litera-line">
        {items.map((it) => (
          <FeedItemRow
            key={it.id}
            item={it}
            feedTitle={feedMap.get(it.feed_id)?.title ?? ""}
            impactFactor={feedMap.get(it.feed_id)?.impact_factor ?? null}
            translation={translations.get(it.id) ?? null}
            onOpen={(origin) => setOpenState({ item: it, origin })}
            onTranslated={(result) => applyTranslation(it.id, result)}
          />
        ))}
      </ul>
      {openState && (
        <FeedItemDetailDrawer
          item={openState.item}
          origin={openState.origin}
          feedTitle={feedMap.get(openState.item.feed_id)?.title ?? ""}
          translation={translations.get(openState.item.id) ?? null}
          onTranslated={(result) => applyTranslation(openState.item.id, result)}
          onClose={() => setOpenState(null)}
        />
      )}
    </>
  );
}

function LoadingItems() {
  const t = useT();
  return (
    <div className="p-6 text-sm text-litera-mute flex items-center gap-2">
      <Spinner className="h-4 w-4 animate-spin" /> {t("common.loading")}
    </div>
  );
}

function EmptyItems({ filtered }: { filtered: boolean }) {
  const t = useT();
  return (
    <div className="p-12 text-center text-sm text-litera-mute">
      <Inbox className="h-9 w-9 mx-auto mb-3 opacity-40" />
      {t(filtered ? "feeds.noMatches" : "feeds.empty")}
    </div>
  );
}
