-- LitFolio schema · 0046 · RSS article type classification
-- Distinguishes scholarly research articles and reviews from non-research feed
-- items (news, comments, editorials, corrections, podcasts, covers, etc.).

ALTER TABLE feed_items ADD COLUMN article_type TEXT NOT NULL DEFAULT 'research';
ALTER TABLE feed_items ADD COLUMN article_section TEXT;

CREATE INDEX IF NOT EXISTS idx_feed_items_article_type
    ON feed_items(feed_id, article_type, seen);
