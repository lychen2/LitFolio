use super::defaults::find_feed_id_by_url;
use super::*;
use crate::storage::db::{open_pool, run_migrations};
use std::path::PathBuf;

async fn temp() -> (Pool, PathBuf) {
    let dir = std::env::temp_dir().join(format!("litera-feeds-{}", ulid::Ulid::new()));
    std::fs::create_dir_all(&dir).unwrap();
    let pool = open_pool(&dir.join("db.sqlite")).await.unwrap();
    run_migrations(&pool).await.unwrap();
    (pool, dir)
}

fn item(
    entry_id: &str,
    title: &str,
    link: Option<&str>,
    summary: Option<&str>,
    authors: Vec<&str>,
    published_at: Option<i64>,
) -> NewFeedItem {
    NewFeedItem {
        entry_id: entry_id.into(),
        title: title.into(),
        link: link.map(str::to_string),
        summary: summary.map(str::to_string),
        authors: authors.into_iter().map(str::to_string).collect(),
        published_at,
        article_type: "research".into(),
        article_section: None,
    }
}

#[tokio::test]
async fn create_list_upsert_roundtrip() {
    let (pool, dir) = temp().await;
    let repo = FeedRepo::new(&pool);
    let feed = repo
        .create("https://example.com/feed", "Example", Some("desc"))
        .await
        .unwrap();
    let items = vec![
        item(
            "a",
            "First",
            Some("https://example.com/a"),
            None,
            vec!["Alice"],
            Some(1700000000),
        ),
        item("b", "Second", None, Some("body"), vec![], None),
    ];
    let n = repo.upsert_items(feed.id, &items).await.unwrap();
    assert_eq!(n, 2);
    let n2 = repo.upsert_items(feed.id, &items).await.unwrap();
    assert_eq!(n2, 0);

    let listed = repo.list().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].total_items, 2);
    assert_eq!(listed[0].unread_items, 2);

    let entries = repo
        .list_items(
            Some(feed.id),
            false,
            false,
            None,
            FeedItemSort::Newest,
            10,
            0,
        )
        .await
        .unwrap();
    assert_eq!(entries.len(), 2);

    let first = entries.iter().find(|entry| entry.entry_id == "a").unwrap();
    let fetched = repo.get_item(&first.id).await.unwrap().unwrap();
    assert_eq!(fetched.entry_id, "a");
    assert_eq!(fetched.link.as_deref(), Some("https://example.com/a"));
    assert!(fetched.summary.as_deref().unwrap_or_default().is_empty());
    assert_eq!(fetched.authors, vec!["Alice"]);

    repo.set_item_seen(&first.id, true).await.unwrap();
    let unread = repo
        .list_items(Some(feed.id), true, false, None, FeedItemSort::Newest, 10, 0)
        .await
        .unwrap();
    assert_eq!(unread.len(), 1);
    assert_eq!(unread[0].title, "Second");

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn list_items_sorts_by_first_fetch_and_filters_before_pagination() {
    let (pool, dir) = temp().await;
    let repo = FeedRepo::new(&pool);
    let feed = repo
        .create("https://example.com/rss", "Example", None)
        .await
        .unwrap();
    let items = vec![
        item(
            "older-fetch",
            "Older fetch",
            None,
            None,
            vec![],
            Some(1_800_000_000),
        ),
        item(
            "newer-fetch",
            "Newer fetch",
            None,
            None,
            vec![],
            Some(1_700_000_000),
        ),
    ];
    repo.upsert_items(feed.id, &items).await.unwrap();
    sqlx::query("UPDATE feed_items SET fetched_at = ?1 WHERE entry_id = ?2")
        .bind(10_i64)
        .bind("older-fetch")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE feed_items SET fetched_at = ?1 WHERE entry_id = ?2")
        .bind(20_i64)
        .bind("newer-fetch")
        .execute(&pool)
        .await
        .unwrap();

    let entries = repo
        .list_items(None, false, false, None, FeedItemSort::Newest, 10, 0)
        .await
        .unwrap();
    assert_eq!(entries[0].entry_id, "newer-fetch");
    assert_eq!(entries[1].entry_id, "older-fetch");

    repo.set_item_seen(&entries[0].id, true).await.unwrap();
    let entries = repo
        .list_items(None, false, false, None, FeedItemSort::Newest, 10, 0)
        .await
        .unwrap();
    assert_eq!(entries[0].entry_id, "newer-fetch");
    let filtered = repo
        .list_items(
            Some(feed.id),
            true,
            false,
            Some("  OLDER  "),
            FeedItemSort::Newest,
            1,
            0,
        )
        .await
        .unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].entry_id, "older-fetch");
    let filtered = repo
        .list_items(
            Some(feed.id),
            true,
            false,
            Some("newer"),
            FeedItemSort::Newest,
            1,
            0,
        )
        .await
        .unwrap();
    assert!(filtered.is_empty());
    let filtered = repo
        .list_items(None, false, false, Some("older"), FeedItemSort::Newest, 1, 0)
        .await
        .unwrap();
    assert_eq!(filtered[0].entry_id, "older-fetch");

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn impact_factor_sorts_before_pagination_and_keeps_unranked_items() {
    let (pool, dir) = temp().await;
    let repo = FeedRepo::new(&pool);
    for (url, entry_id, fetched_at) in [
        ("https://www.nature.com/nphoton.rss", "high", 10_i64),
        ("https://opg.optica.org/optica/rss.cfm", "legacy", 20),
        ("https://example.com/rss", "unknown", 30),
    ] {
        let feed = repo.create(url, "Generic channel", None).await.unwrap();
        repo.upsert_items(
            feed.id,
            &[item(entry_id, &format!("Optics {entry_id}"), None, None, vec![], None)],
        )
        .await
        .unwrap();
        sqlx::query("UPDATE feed_items SET fetched_at = ? WHERE feed_id = ?")
            .bind(fetched_at)
            .bind(feed.id)
            .execute(&pool)
            .await
            .unwrap();
    }

    for (offset, expected) in [(0, "high"), (1, "legacy"), (2, "unknown")] {
        let page = repo
            .list_items(
                None,
                true,
                false,
                Some("optics"),
                FeedItemSort::ImpactFactor,
                1,
                offset,
            )
            .await
            .unwrap();
        assert_eq!(page[0].entry_id, expected);
    }
    let feeds = repo.list().await.unwrap();
    assert!(feeds
        .iter()
        .any(|row| row.feed.title == "Optica" && row.impact_factor == Some(8.8)));
    pool.close().await;
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn upsert_prunes_only_old_seen_unimported_items() {
    let (pool, dir) = temp().await;
    let repo = FeedRepo::new(&pool);
    let feed = repo
        .create("https://example.com/prune.xml", "Prune", None)
        .await
        .unwrap();
    let items: Vec<NewFeedItem> = (0..=1001)
        .map(|i| item(&format!("entry-{i}"), &format!("Entry {i}"), None, None, vec![], Some(i)))
        .collect();
    repo.upsert_items(feed.id, &items).await.unwrap();
    sqlx::query("UPDATE feed_items SET seen = 1 WHERE feed_id = ?1")
        .bind(feed.id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE feed_items SET seen = 0 WHERE entry_id = 'entry-0'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO papers (id, title, authors_json, pdf_path, added_at, updated_at)
         VALUES ('paper-imported', 'Imported', '[]', 'papers/imported.pdf', 1, 1)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE feed_items SET imported_paper_id = 'paper-imported' WHERE entry_id = 'entry-1'",
    )
    .execute(&pool)
    .await
    .unwrap();

    repo.upsert_items(
        feed.id,
        &[item("trigger", "Trigger", None, None, vec![], Some(2_000))],
    )
    .await
    .unwrap();

    assert!(item_exists(&pool, "entry-0").await);
    assert!(item_exists(&pool, "entry-1").await);
    assert!(!item_exists(&pool, "entry-2").await);
    assert!(item_exists(&pool, "trigger").await);

    std::fs::remove_dir_all(&dir).ok();
}

async fn item_exists(pool: &Pool, entry_id: &str) -> bool {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM feed_items WHERE entry_id = ?1")
        .bind(entry_id)
        .fetch_one(pool)
        .await
        .unwrap();
    count > 0
}

#[tokio::test]
async fn seed_defaults_imports_dsh_optics_feeds_once() {
    let (pool, dir) = temp().await;
    let repo = FeedRepo::new(&pool);

    assert_eq!(repo.seed_defaults_if_empty().await.unwrap(), 88);
    for url in [
        "https://rss.arxiv.org/rss/physics.optics",
        "https://pubs.acs.org/rss/apchd5/asap.xml",
        "https://feeds.aps.org/rss/recent/prl.xml",
    ] {
        assert!(
            find_feed_id_by_url(&pool, url).await.unwrap().is_some(),
            "{url}"
        );
    }
    assert_eq!(repo.seed_defaults_if_empty().await.unwrap(), 0);

    pool.close().await;
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn subscriptions_keep_known_journal_names_after_refresh() {
    let (pool, dir) = temp().await;
    let repo = FeedRepo::new(&pool);
    let known = repo
        .create(
            "https://www.nature.com/nphoton.rss",
            "Nature Photonics",
            None,
        )
        .await
        .unwrap();
    repo.update_metadata(known.id, Some("Latest Results"), None, None, None)
        .await
        .unwrap();
    repo.create("https://example.org/rss", "Independent Journal", None)
        .await
        .unwrap();

    let feeds = repo.list().await.unwrap();
    assert!(feeds.iter().any(|row| row.feed.title == "Nature Photonics"));
    assert!(feeds
        .iter()
        .any(|row| row.feed.title == "Independent Journal"));

    pool.close().await;
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn repair_default_urls_repoints_legacy_optica_feeds() {
    let (pool, dir) = temp().await;
    let repo = FeedRepo::new(&pool);
    let legacy_url = "https://opg.optica.org/optica/rss.cfm";
    let current_url = "https://opg.optica.org/rss/optica_feed.xml";

    let feed = repo.create(legacy_url, "Optica", None).await.unwrap();
    let items = vec![item(
        "optica-1",
        "Newest article",
        Some("https://example.com/optica-1"),
        None,
        vec![],
        Some(1_700_000_001),
    )];
    repo.upsert_items(feed.id, &items).await.unwrap();

    let repaired = repo.repair_default_feed_urls().await.unwrap();
    assert_eq!(repaired, 1);

    let feeds = repo.list().await.unwrap();
    assert_eq!(feeds.len(), 1);
    assert_eq!(feeds[0].feed.url, current_url);
    assert_eq!(feeds[0].total_items, 1);

    let legacy_id = find_feed_id_by_url(&pool, legacy_url).await.unwrap();
    let current_id = find_feed_id_by_url(&pool, current_url).await.unwrap();
    assert!(legacy_id.is_none());
    assert!(current_id.is_some());

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn filters_non_research_items_from_counts_lists_and_backfill_by_default() {
    let (pool, dir) = temp().await;
    let repo = FeedRepo::new(&pool);
    let feed = repo
        .create("https://www.nature.com/nature.rss", "Nature", None)
        .await
        .unwrap();

    let mut review = item("review-1", "Quantum photonics review", None, None, vec![], None);
    review.article_type = "review".into();
    review.article_section = Some("Review".into());

    let mut news = item(
        "news-1",
        "Daily briefing: lasers",
        Some("https://www.nature.com/articles/d41586-026-00001-1"),
        None,
        vec![],
        None,
    );
    news.article_type = "non_research".into();
    news.article_section = Some("News".into());

    let research = item(
        "research-1",
        "Topological polariton laser",
        Some("https://www.nature.com/articles/s41586-026-00002-2"),
        None,
        vec![],
        None,
    );

    // Only scholarly items count as new_items.
    let new_count = repo
        .upsert_items(feed.id, &[research, review, news])
        .await
        .unwrap();
    assert_eq!(new_count, 2);

    // Sidebar counts exclude non_research items.
    let feeds = repo.list().await.unwrap();
    assert_eq!(feeds[0].total_items, 2);
    assert_eq!(feeds[0].unread_items, 2);

    // Default listing returns only research & review.
    let scholarly = repo
        .list_items(Some(feed.id), false, false, None, FeedItemSort::Newest, 10, 0)
        .await
        .unwrap();
    assert_eq!(scholarly.len(), 2);
    assert!(scholarly.iter().all(|it| it.article_type != "non_research"));

    // Opt-in listing can still inspect non_research items.
    let all = repo
        .list_items(Some(feed.id), false, true, None, FeedItemSort::Newest, 10, 0)
        .await
        .unwrap();
    assert_eq!(all.len(), 3);

    // Metadata backfill skips non_research items.
    let unchecked = repo.list_unchecked_items(10).await.unwrap();
    assert_eq!(unchecked.len(), 2);
    assert!(unchecked.iter().all(|it| it.article_type != "non_research"));

    pool.close().await;
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn classify_existing_items_reclassifies_legacy_non_research_and_review_rows() {
    let (pool, dir) = temp().await;
    let repo = FeedRepo::new(&pool);
    let feed = repo
        .create("https://www.nature.com/nature.rss", "Nature", None)
        .await
        .unwrap();

    // Simulate legacy rows inserted before 0046 (defaulting to article_type='research', section=NULL).
    let legacy = vec![
        item(
            "legacy-news",
            "Budget talk",
            Some("https://www.nature.com/articles/d41586-026-00010-1"),
            None,
            vec![],
            None,
        ),
        item(
            "legacy-correction",
            "Author Correction: Ultrafast waveguide",
            Some("https://www.nature.com/articles/s41566-026-00011-2"),
            None,
            vec![],
            None,
        ),
        item(
            "legacy-review",
            "Integrated photonics: a comprehensive review",
            Some("https://www.nature.com/articles/s41566-026-00012-3"),
            None,
            vec![],
            None,
        ),
        item(
            "legacy-paper",
            "Deterministic single-photon source in diamond",
            Some("https://www.nature.com/articles/s41566-026-00013-4"),
            None,
            vec![],
            None,
        ),
    ];
    repo.upsert_items(feed.id, &legacy).await.unwrap();

    let updated = repo.classify_existing_items().await.unwrap();
    assert_eq!(updated, 3);

    let feeds = repo.list().await.unwrap();
    assert_eq!(feeds[0].total_items, 2);

    let scholarly = repo
        .list_items(Some(feed.id), false, false, None, FeedItemSort::Newest, 10, 0)
        .await
        .unwrap();
    assert_eq!(scholarly.len(), 2);
    assert!(scholarly
        .iter()
        .any(|it| it.entry_id == "legacy-review" && it.article_type == "review"));
    assert!(scholarly
        .iter()
        .any(|it| it.entry_id == "legacy-paper" && it.article_type == "research"));

    pool.close().await;
    std::fs::remove_dir_all(&dir).unwrap();
}
