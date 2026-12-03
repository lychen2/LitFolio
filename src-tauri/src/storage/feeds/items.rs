use anyhow::{Context, Result};
use chrono::Utc;
use sqlx::Row;
use std::sync::LazyLock;
use ulid::Ulid;

use crate::ingest::{classify_stored_feed_item, FeedArticleType, PaperDraft};
use crate::storage::feed_defaults::DEFAULT_FEEDS;

use super::rows::row_to_feed_item;
use super::{FeedItem, FeedItemSort, FeedRepo, NewFeedItem};

const FEED_ITEMS_KEEP_PER_FEED: i64 = 1000;

static IMPACT_FACTORS: LazyLock<String> = LazyLock::new(|| {
    let factors: serde_json::Map<_, _> = DEFAULT_FEEDS
        .iter()
        .filter_map(|feed| feed.impact_factor.map(|factor| (feed, factor)))
        .flat_map(|(feed, factor)| {
            std::iter::once(feed.url)
                .chain(feed.legacy_urls.iter().copied())
                .map(move |url| (url.to_owned(), serde_json::Value::from(factor)))
        })
        .collect();
    serde_json::Value::Object(factors).to_string()
});

impl FeedRepo<'_> {
    /// Upsert a batch of entries for a feed, returning the count of NEW
    /// scholarly (`research` / `review`) rows. Existing `(feed_id, entry_id)`
    /// rows preserve the user's `seen` flag and any imported paper link, while
    /// refreshing their `article_type` / `article_section` when richer metadata
    /// is available.
    pub async fn upsert_items(&self, feed_id: i64, items: &[NewFeedItem]) -> Result<usize> {
        if items.is_empty() {
            return Ok(0);
        }
        let now = Utc::now().timestamp();
        let mut inserted_scholarly = 0usize;
        for item in items {
            let inserted = self.insert_item_if_missing(feed_id, item, now).await?;
            if inserted && FeedArticleType::from_str_lossy(&item.article_type).is_scholarly() {
                inserted_scholarly += 1;
            }
        }
        self.prune_old_seen_items(feed_id).await?;
        Ok(inserted_scholarly)
    }

    async fn prune_old_seen_items(&self, feed_id: i64) -> Result<()> {
        sqlx::query(
            "DELETE FROM feed_items
             WHERE feed_id = ?1
               AND seen = 1
               AND imported_paper_id IS NULL
               AND id NOT IN (
                 SELECT id FROM feed_items
                 WHERE feed_id = ?1
                 ORDER BY COALESCE(published_at, fetched_at) DESC, fetched_at DESC, id DESC
                 LIMIT ?2
               )",
        )
        .bind(feed_id)
        .bind(FEED_ITEMS_KEEP_PER_FEED)
        .execute(self.pool)
        .await
        .context("prune old seen feed_items")?;
        Ok(())
    }

    async fn insert_item_if_missing(
        &self,
        feed_id: i64,
        item: &NewFeedItem,
        fetched_at: i64,
    ) -> Result<bool> {
        let authors_json = serde_json::to_string(&item.authors)?;
        let id = Ulid::new().to_string();
        let article_type = FeedArticleType::from_str_lossy(&item.article_type).as_str();
        let res = sqlx::query(
            "INSERT OR IGNORE INTO feed_items
                (id, feed_id, entry_id, title, link, summary, authors_json,
                 published_at, fetched_at, seen, article_type, article_section)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11)",
        )
        .bind(&id)
        .bind(feed_id)
        .bind(&item.entry_id)
        .bind(&item.title)
        .bind(&item.link)
        .bind(&item.summary)
        .bind(&authors_json)
        .bind(item.published_at)
        .bind(fetched_at)
        .bind(article_type)
        .bind(&item.article_section)
        .execute(self.pool)
        .await
        .with_context(|| {
            format!(
                "insert feed_item feed_id={} entry_id={}",
                feed_id, item.entry_id
            )
        })?;
        if res.rows_affected() > 0 {
            return Ok(true);
        }
        if article_type != "research" || item.article_section.is_some() {
            sqlx::query(
                "UPDATE feed_items
                 SET article_type = ?3,
                     article_section = COALESCE(?4, article_section)
                 WHERE feed_id = ?1 AND entry_id = ?2",
            )
            .bind(feed_id)
            .bind(&item.entry_id)
            .bind(article_type)
            .bind(&item.article_section)
            .execute(self.pool)
            .await
            .context("refresh existing feed_item article_type")?;
        }
        Ok(false)
    }

    /// Retroactively classify previously stored feed items that have no section
    /// classification yet so legacy news/comments/corrections are filtered out
    /// immediately without waiting for upstream feeds to change.
    pub async fn classify_existing_items(&self) -> Result<usize> {
        let rows = sqlx::query(
            "SELECT id, title, link, summary
             FROM feed_items
             WHERE article_section IS NULL AND article_type = 'research'",
        )
        .fetch_all(self.pool)
        .await
        .context("list unclassified feed_items")?;

        let mut updated = 0usize;
        for row in rows {
            let id: String = row.try_get("id")?;
            let title: String = row.try_get("title")?;
            let link: Option<String> = row.try_get("link").ok();
            let summary: Option<String> = row.try_get("summary").ok();
            let classified = classify_stored_feed_item(&title, link.as_deref(), summary.as_deref());
            if classified.article_type != FeedArticleType::Research
                || classified.article_section.is_some()
            {
                sqlx::query(
                    "UPDATE feed_items
                     SET article_type = ?2, article_section = ?3
                     WHERE id = ?1",
                )
                .bind(&id)
                .bind(classified.article_type.as_str())
                .bind(&classified.article_section)
                .execute(self.pool)
                .await
                .context("update classified feed_item")?;
                updated += 1;
            }
        }
        Ok(updated)
    }

    pub async fn get_item(&self, item_id: &str) -> Result<Option<FeedItem>> {
        let row = sqlx::query(
            "SELECT id, feed_id, entry_id, title, link, summary, authors_json,
                    published_at, fetched_at, seen, imported_paper_id,
                    metadata_json, metadata_source, metadata_checked_at,
                    article_type, article_section
             FROM feed_items WHERE id = ?1",
        )
        .bind(item_id)
        .fetch_optional(self.pool)
        .await
        .context("get feed_item")?;
        row.map(row_to_feed_item).transpose()
    }

    pub async fn list_items(
        &self,
        feed_id: Option<i64>,
        only_unread: bool,
        include_non_research: bool,
        keyword: Option<&str>,
        sort: FeedItemSort,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<FeedItem>> {
        let keyword = keyword.map(str::trim).filter(|value| !value.is_empty());
        let sql = item_list_sql(
            feed_id.is_some(),
            only_unread,
            include_non_research,
            keyword.is_some(),
            sort,
        );
        let mut q = sqlx::query(&sql);
        if sort == FeedItemSort::ImpactFactor {
            q = q.bind(IMPACT_FACTORS.as_str());
        }
        if let Some(fid) = feed_id {
            q = q.bind(fid);
        }
        if let Some(keyword) = keyword {
            q = q.bind(keyword);
        }
        q = q.bind(limit).bind(offset);
        let rows = q.fetch_all(self.pool).await.context("list feed_items")?;
        rows.into_iter().map(row_to_feed_item).collect()
    }

    pub async fn list_unchecked_items(&self, limit: i64) -> Result<Vec<FeedItem>> {
        let rows = sqlx::query(
            "SELECT id, feed_id, entry_id, title, link, summary, authors_json,
                    published_at, fetched_at, seen, imported_paper_id,
                    metadata_json, metadata_source, metadata_checked_at,
                    article_type, article_section
             FROM feed_items
             WHERE metadata_checked_at IS NULL
               AND article_type != 'non_research'
             ORDER BY COALESCE(published_at, fetched_at) DESC, fetched_at DESC, id DESC
             LIMIT ?1",
        )
        .bind(limit.clamp(1, 500))
        .fetch_all(self.pool)
        .await
        .context("list unchecked feed metadata")?;
        rows.into_iter().map(row_to_feed_item).collect()
    }

    pub async fn save_item_metadata(
        &self,
        item_id: &str,
        metadata: Option<&PaperDraft>,
        source: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().timestamp();
        let metadata_json = metadata.map(serde_json::to_string).transpose()?;
        sqlx::query(
            "UPDATE feed_items
             SET metadata_json = ?2, metadata_source = ?3, metadata_checked_at = ?4
             WHERE id = ?1",
        )
        .bind(item_id)
        .bind(metadata_json)
        .bind(source)
        .bind(now)
        .execute(self.pool)
        .await
        .context("save feed item metadata")?;
        Ok(())
    }

    pub async fn set_item_seen(&self, item_id: &str, seen: bool) -> Result<()> {
        sqlx::query("UPDATE feed_items SET seen = ?2 WHERE id = ?1")
            .bind(item_id)
            .bind(if seen { 1 } else { 0 })
            .execute(self.pool)
            .await?;
        Ok(())
    }

    pub async fn mark_feed_seen(&self, feed_id: i64) -> Result<()> {
        sqlx::query("UPDATE feed_items SET seen = 1 WHERE feed_id = ?1")
            .bind(feed_id)
            .execute(self.pool)
            .await?;
        Ok(())
    }

    pub async fn link_imported_paper(&self, item_id: &str, paper_id: &str) -> Result<()> {
        sqlx::query("UPDATE feed_items SET imported_paper_id = ?2, seen = 1 WHERE id = ?1")
            .bind(item_id)
            .bind(paper_id)
            .execute(self.pool)
            .await?;
        Ok(())
    }
}

fn item_list_sql(
    has_feed: bool,
    only_unread: bool,
    include_non_research: bool,
    has_keyword: bool,
    sort: FeedItemSort,
) -> String {
    let mut sql = String::new();
    if sort == FeedItemSort::ImpactFactor {
        sql.push_str(
            "WITH ranked_feeds AS MATERIALIZED (
                 SELECT f.id AS ranked_id, factors.value AS impact_factor
                 FROM json_each(?) factors JOIN feeds f ON f.url = factors.key
             ) ",
        );
    }
    sql.push_str(
        "SELECT id, feed_id, entry_id, title, link, summary, authors_json,
                published_at, fetched_at, seen, imported_paper_id,
                metadata_json, metadata_source, metadata_checked_at,
                article_type, article_section
         FROM feed_items",
    );
    if sort == FeedItemSort::ImpactFactor {
        sql.push_str(" LEFT JOIN ranked_feeds ON ranked_id = feed_items.feed_id");
    }
    let mut clauses: Vec<&'static str> = Vec::new();
    if has_feed {
        clauses.push("feed_id = ?");
    }
    if only_unread {
        clauses.push("seen = 0");
    }
    if !include_non_research {
        clauses.push("article_type != 'non_research'");
    }
    if has_keyword {
        clauses.push("instr(lower(title), lower(?)) > 0");
    }
    append_where(&mut sql, &clauses);
    sql.push_str(" ORDER BY ");
    sql.push_str(match sort {
        FeedItemSort::Newest => "fetched_at DESC, id DESC",
        FeedItemSort::Oldest => "fetched_at ASC, id ASC",
        FeedItemSort::Title => "title COLLATE NOCASE ASC, fetched_at DESC, id DESC",
        FeedItemSort::Unread => "seen ASC, fetched_at DESC, id DESC",
        FeedItemSort::ImpactFactor => "impact_factor DESC NULLS LAST, fetched_at DESC, id DESC",
    });
    sql.push_str(" LIMIT ? OFFSET ?");
    sql
}

fn append_where(sql: &mut String, clauses: &[&str]) {
    if clauses.is_empty() {
        return;
    }
    sql.push_str(" WHERE ");
    sql.push_str(&clauses.join(" AND "));
}
