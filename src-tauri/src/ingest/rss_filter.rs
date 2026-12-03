//! Classify RSS / Atom entries into scholarly (`research` / `review`) vs
//! `non_research` (news, comments, correspondence, editorials, corrections,
//! podcasts, briefings, covers, commits, etc.).
//!
//! Academic publishers expose section/type metadata inconsistently:
//! - Nature / Science / Wiley / Springer RDF/RSS 1.0 feeds often carry
//!   `<prism:section>`, `<dc:type>`, `<prism:contentType>`, `<prism:genre>`,
//!   which `feed-rs` does not surface on `Entry`.
//! - RSS 2.0 / Atom feeds may emit `<category>` or `<dc:subject>`.
//! - Some feeds omit type tags altogether (e.g., arXiv, Optica, APS) or encode
//!   journalism/magazine items in publisher URLs (Nature's `/articles/d...`)
//!   or title prefixes (`Author Correction:`, `Daily briefing:`, `Comment on`).
//!
//! Policy: reject items with clear non-research signals, label explicit reviews
//! as `review`, and conservatively keep unmarked entries as `research` so real
//! papers are never dropped when a feed omits section metadata.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedArticleType {
    Research,
    Review,
    NonResearch,
}

impl FeedArticleType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Research => "research",
            Self::Review => "review",
            Self::NonResearch => "non_research",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "review" => Self::Review,
            "non_research" => Self::NonResearch,
            _ => Self::Research,
        }
    }

    pub fn is_scholarly(self) -> bool {
        !matches!(self, Self::NonResearch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedFeedEntry {
    pub article_type: FeedArticleType,
    pub article_section: Option<String>,
}

/// Raw publisher metadata extracted from `<item>` / `<entry>` XML blocks,
/// keyed by normalized identifiers (rdf:about, guid, id, link, title).
#[derive(Debug, Default)]
pub struct RawFeedTypeIndex {
    by_key: HashMap<String, Vec<String>>,
}

impl RawFeedTypeIndex {
    pub fn parse_xml(xml_bytes: &[u8]) -> Self {
        let xml = String::from_utf8_lossy(xml_bytes);
        let mut by_key: HashMap<String, Vec<String>> = HashMap::new();

        static BLOCK_RE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?is)<(?:item|entry)\b([^>]*)>(.*?)</(?:item|entry)>").unwrap()
        });
        static RDF_ABOUT_RE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"(?is)\brdf:about\s*=\s*["']([^"']+)["']"#).unwrap());
        static KEY_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?is)<(?:guid|id|link|title)\b[^>]*>(.*?)</(?:guid|id|link|title)>")
                .unwrap()
        });
        static ATOM_LINK_RE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"(?is)<link\b[^>]*\bhref\s*=\s*["']([^"']+)["']"#).unwrap());
        static SECTION_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?is)<(?:prism:section|dc:type|prism:contentType|prism:genre|prism:aggregationType)\b[^>]*>(.*?)</(?:prism:section|dc:type|prism:contentType|prism:genre|prism:aggregationType)>",
            )
            .unwrap()
        });
        static CATEGORY_ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"(?is)<category\b[^>]*\b(?:label|term)\s*=\s*["']([^"']+)["']"#).unwrap()
        });

        for cap in BLOCK_RE.captures_iter(&xml) {
            let attrs = cap.get(1).map(|m| m.as_str()).unwrap_or("");
            let body = cap.get(2).map(|m| m.as_str()).unwrap_or("");

            let mut sections: Vec<String> = Vec::new();
            for sec_cap in SECTION_TAG_RE.captures_iter(body) {
                if let Some(raw) = sec_cap.get(1) {
                    let cleaned = clean_xml_text(raw.as_str());
                    if !cleaned.is_empty() && !sections.contains(&cleaned) {
                        sections.push(cleaned);
                    }
                }
            }
            for cat_cap in CATEGORY_ATTR_RE.captures_iter(body) {
                if let Some(raw) = cat_cap.get(1) {
                    let cleaned = clean_xml_text(raw.as_str());
                    if !cleaned.is_empty() && !sections.contains(&cleaned) {
                        sections.push(cleaned);
                    }
                }
            }
            if sections.is_empty() {
                continue;
            }

            let mut keys: Vec<String> = Vec::new();
            if let Some(about) = RDF_ABOUT_RE.captures(attrs).and_then(|c| c.get(1)) {
                push_key(&mut keys, &clean_xml_text(about.as_str()));
            }
            for key_cap in KEY_TAG_RE.captures_iter(body) {
                if let Some(raw) = key_cap.get(1) {
                    push_key(&mut keys, &clean_xml_text(raw.as_str()));
                }
            }
            for href_cap in ATOM_LINK_RE.captures_iter(body) {
                if let Some(raw) = href_cap.get(1) {
                    push_key(&mut keys, &clean_xml_text(raw.as_str()));
                }
            }

            for key in keys {
                let entry = by_key.entry(key).or_default();
                for section in &sections {
                    if !entry.contains(section) {
                        entry.push(section.clone());
                    }
                }
            }
        }

        Self { by_key }
    }

    pub fn lookup(&self, entry_id: &str, link: Option<&str>, title: &str) -> Vec<String> {
        let mut out = Vec::new();
        for candidate in [Some(entry_id), link, Some(title)].into_iter().flatten() {
            let key = normalize_lookup_key(candidate);
            if let Some(values) = self.by_key.get(&key) {
                for value in values {
                    if !out.contains(value) {
                        out.push(value.clone());
                    }
                }
            }
        }
        out
    }
}

/// Classify a freshly fetched feed entry using publisher XML sections,
/// `feed-rs` categories, URL patterns, title prefixes, and summary hints.
pub fn classify_feed_entry(
    title: &str,
    link: Option<&str>,
    summary: Option<&str>,
    categories: &[String],
    raw_sections: &[String],
) -> ClassifiedFeedEntry {
    let all_labels: Vec<String> = raw_sections
        .iter()
        .chain(categories.iter())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let is_science_org = link
        .map(|u| u.to_ascii_lowercase().contains("science.org/"))
        .unwrap_or(false);

    // 1. Publisher section / dc:type / category labels carry the strongest signal.
    for label in &all_labels {
        if let Some(kind) = classify_section_label(label, is_science_org) {
            if kind == FeedArticleType::NonResearch {
                return ClassifiedFeedEntry {
                    article_type: FeedArticleType::NonResearch,
                    article_section: Some(label.clone()),
                };
            }
        }
    }

    // 2. Publisher URL patterns (e.g., Nature journalism `/articles/d...`, Science news, GitHub commits).
    if let Some(url) = link {
        if let Some(section) = classify_non_research_url(url) {
            return ClassifiedFeedEntry {
                article_type: FeedArticleType::NonResearch,
                article_section: Some(section.to_string()),
            };
        }
    }

    // 3. Explicit title prefix / standalone administrative title rules.
    if let Some(section) = classify_non_research_title(title) {
        return ClassifiedFeedEntry {
            article_type: FeedArticleType::NonResearch,
            article_section: Some(section.to_string()),
        };
    }

    // 4. Summary prefix hints emitted by publishers (e.g., Nature / Wiley).
    if let Some(summary_text) = summary {
        if let Some(section) = classify_non_research_summary(summary_text) {
            return ClassifiedFeedEntry {
                article_type: FeedArticleType::NonResearch,
                article_section: Some(section.to_string()),
            };
        }
    }

    // 5. Explicit review labels or review title patterns.
    for label in &all_labels {
        if classify_section_label(label, is_science_org) == Some(FeedArticleType::Review) {
            return ClassifiedFeedEntry {
                article_type: FeedArticleType::Review,
                article_section: Some(label.clone()),
            };
        }
    }
    if is_review_title(title) {
        return ClassifiedFeedEntry {
            article_type: FeedArticleType::Review,
            article_section: first_informative_section(&all_labels).or_else(|| Some("Review".into())),
        };
    }

    // 6. Explicit research labels, otherwise conservatively keep as Research.
    let research_label = all_labels
        .iter()
        .find(|label| classify_section_label(label, is_science_org) == Some(FeedArticleType::Research))
        .cloned();

    ClassifiedFeedEntry {
        article_type: FeedArticleType::Research,
        article_section: research_label,
    }
}

/// Classify a feed item already stored in SQLite (where raw XML sections are no
/// longer available) using its URL, title, and summary.
pub fn classify_stored_feed_item(
    title: &str,
    link: Option<&str>,
    summary: Option<&str>,
) -> ClassifiedFeedEntry {
    classify_feed_entry(title, link, summary, &[], &[])
}

fn first_informative_section(labels: &[String]) -> Option<String> {
    labels
        .iter()
        .find(|label| {
            let norm = normalize_label(label);
            !norm.is_empty() && norm.len() <= 48
        })
        .cloned()
}

fn classify_section_label(raw: &str, is_science_org: bool) -> Option<FeedArticleType> {
    let norm = normalize_label(raw);
    if norm.is_empty() {
        return None;
    }

    // Science magazine uses "Letters" for Letters to the Editor (not research letters).
    if is_science_org && (norm == "letters" || norm == "letter") {
        return Some(FeedArticleType::NonResearch);
    }

    if is_non_research_label(&norm) {
        return Some(FeedArticleType::NonResearch);
    }
    if is_review_label(&norm) {
        return Some(FeedArticleType::Review);
    }
    if is_research_label(&norm) {
        return Some(FeedArticleType::Research);
    }
    None
}

fn is_non_research_label(norm: &str) -> bool {
    const EXACT: &[&str] = &[
        "news",
        "news & views",
        "news and views",
        "news feature",
        "news in focus",
        "news in brief",
        "news & analysis",
        "news and analysis",
        "news round-up",
        "news roundup",
        "in focus",
        "in brief",
        "in depth",
        "this week",
        "seven days",
        "daily briefing",
        "briefing",
        "nature briefing",
        "podcast",
        "nature podcast",
        "video",
        "audio",
        "multimedia",
        "comment",
        "comments",
        "commentary",
        "world view",
        "correspondence",
        "editorial",
        "editorials",
        "editorial material",
        "editorial note",
        "guest editorial",
        "issue editorial",
        "special issue editorial",
        "letters to the editor",
        "letter to the editor",
        "reader letter",
        "reader letters",
        "matters arising",
        "opinion",
        "viewpoint",
        "viewpoints",
        "forum",
        "policy forum",
        "correction",
        "corrections",
        "author correction",
        "publisher correction",
        "erratum",
        "errata",
        "corrigendum",
        "corrigenda",
        "addendum",
        "retraction",
        "retraction note",
        "expression of concern",
        "editorial expression of concern",
        "withdrawn",
        "books & arts",
        "books and arts",
        "books et al",
        "book review",
        "book reviews",
        "obituary",
        "obituaries",
        "retrospective",
        "in memoriam",
        "career",
        "careers",
        "career feature",
        "career column",
        "career q&a",
        "career q and a",
        "career brief",
        "career news",
        "working life",
        "where i work",
        "q&a",
        "interview",
        "interviews",
        "profile",
        "profiles",
        "spotlight",
        "research highlight",
        "research highlights",
        "highlights",
        "highlight",
        "technology feature",
        "feature",
        "features",
        "futures",
        "backstory",
        "behind the paper",
        "blog",
        "cover",
        "cover picture",
        "front cover",
        "back cover",
        "inside cover",
        "inside front cover",
        "inside back cover",
        "frontispiece",
        "masthead",
        "table of contents",
        "contents",
        "issue information",
        "call for papers",
        "announcement",
        "announcements",
        "notice",
        "notices",
        "acknowledgement",
        "acknowledgment",
        "acknowledgements",
        "acknowledgments",
        "award",
        "awards",
        "prize",
        "calendar",
        "meetings",
        "meeting report",
        "conference report",
        "preface",
        "foreword",
        "commit",
        "commits",
        "reply",
        "response",
        "rebuttal",
    ];
    if EXACT.contains(&norm) {
        return true;
    }

    const PREFIXES: &[&str] = &[
        "news ",
        "news &",
        "news:",
        "career ",
        "comment ",
        "comment:",
        "editorial ",
        "author correction",
        "publisher correction",
        "correction ",
        "erratum ",
        "corrigendum ",
        "retraction ",
        "book review",
        "research highlight",
        "cover picture",
        "front cover",
        "back cover",
        "inside cover",
        "inside front cover",
        "inside back cover",
    ];
    PREFIXES.iter().any(|prefix| norm.starts_with(prefix))
}

fn is_review_label(norm: &str) -> bool {
    const EXACT: &[&str] = &[
        "review",
        "reviews",
        "review article",
        "review articles",
        "review paper",
        "mini-review",
        "minireview",
        "mini review",
        "systematic review",
        "topical review",
        "invited review",
        "critical review",
        "feature review",
        "comprehensive review",
        "brief review",
        "tutorial",
        "tutorial review",
        "progress report",
        "roadmap",
        "survey",
        "perspective",
        "perspectives",
        "state of the art",
        "overviews",
        "overview",
    ];
    EXACT.contains(&norm) || norm.ends_with(" review") || norm.ends_with(" reviews")
}

fn is_research_label(norm: &str) -> bool {
    const EXACT: &[&str] = &[
        "research",
        "research article",
        "research articles",
        "research paper",
        "original article",
        "original paper",
        "original research",
        "originalPaper",
        "originalpaper",
        "article",
        "articles",
        "full paper",
        "paper",
        "regular paper",
        "letter",
        "letters",
        "rapid communication",
        "short communication",
        "brief communication",
        "communication",
        "communications",
        "technical note",
        "method",
        "methods",
        "resource",
        "analysis",
        "report",
        "reports",
        "preprint",
        "registered report",
        "data descriptor",
        "brief report",
        "fast track communication",
        "accelerated article preview",
    ];
    EXACT.contains(&norm)
}

fn classify_non_research_url(url: &str) -> Option<&'static str> {
    static NATURE_JOURNALISM_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)nature\.com/articles/d\d+").unwrap());
    static SCIENCE_NEWS_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)science\.org/content/article/").unwrap());
    static GITHUB_COMMIT_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)github\.com/[^/]+/[^/]+/commits?/").unwrap());

    if NATURE_JOURNALISM_RE.is_match(url) {
        return Some("News / Magazine");
    }
    if SCIENCE_NEWS_RE.is_match(url) {
        return Some("News");
    }
    if GITHUB_COMMIT_RE.is_match(url) {
        return Some("Commit");
    }
    None
}

fn classify_non_research_title(title: &str) -> Option<&'static str> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return None;
    }

    static RULES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
        vec![
            (Regex::new(r"(?i)^\[?(?:author|publisher)\s+correction\]?(?:\s*[:—–-]|\s+to\b|$)").unwrap(), "Correction"),
            (Regex::new(r"(?i)^\[?correction\]?(?:\s*[:—–-]|\s+to\b|$)").unwrap(), "Correction"),
            (Regex::new(r"(?i)^\[?errat(?:um|a)\]?(?:\s*[:—–-]|\s+to\b|\s+for\b|$)").unwrap(), "Erratum"),
            (Regex::new(r"(?i)^\[?corrigend(?:um|a)\]?(?:\s*[:—–-]|\s+to\b|$)").unwrap(), "Corrigendum"),
            (Regex::new(r"(?i)^\[?retraction(?:\s+note)?\]?(?:\s*[:—–-]|\s+of\b|\s+to\b|$)").unwrap(), "Retraction"),
            (Regex::new(r"(?i)^\[?expression\s+of\s+concern\]?(?:\s*[:—–-]|\s+for\b|$)").unwrap(), "Notice"),
            (Regex::new(r"(?i)^\[?addendum\]?(?:\s*[:—–-]|\s+to\b|$)").unwrap(), "Addendum"),
            (Regex::new(r"(?i)^\[?news\s*(?:&|and)\s*views\]?(?:\s*[:—–-]|$)").unwrap(), "News & Views"),
            (Regex::new(r"(?i)^\[?news(?:\s+feature|\s+in\s+focus|\s+in\s+brief)?\]?\s*[:—–-]").unwrap(), "News"),
            (Regex::new(r"(?i)^\[?(?:daily\s+)?briefing\]?\s*[:—–-]").unwrap(), "Briefing"),
            (Regex::new(r"(?i)^\[?(?:nature\s+)?podcast\]?\s*[:—–-]").unwrap(), "Podcast"),
            (Regex::new(r"(?i)^\[?world\s+view\]?\s*[:—–-]").unwrap(), "World View"),
            (Regex::new(r"(?i)^\[?commentary\]?\s*[:—–-]").unwrap(), "Commentary"),
            (Regex::new(r"(?i)^\[?comments?\]?\s*[:—–-]").unwrap(), "Comment"),
            (Regex::new(r"(?i)^comment\s+on\s+[\u{2018}\u{2019}\u{201c}\u{201d}'\x22]").unwrap(), "Comment"),
            (Regex::new(r"(?i)^reply\s+to\s+(?:comment\s+on\b|[\u{2018}\u{2019}\u{201c}\u{201d}'\x22])").unwrap(), "Reply"),
            (Regex::new(r"(?i)^response\s+to\s+(?:comment\s+on\b|[\u{2018}\u{2019}\u{201c}\u{201d}'\x22])").unwrap(), "Response"),
            (Regex::new(r"(?i)^\[?correspondence\]?\s*[:—–-]").unwrap(), "Correspondence"),
            (Regex::new(r"(?i)^\[?matters\s+arising\]?\s*[:—–-]").unwrap(), "Matters Arising"),
            (Regex::new(r"(?i)^\[?(?:guest\s+|issue\s+|special\s+issue\s+)?editorial\]?(?:\s*[:—–-]|$)").unwrap(), "Editorial"),
            (Regex::new(r"(?i)^\[?letters?\s+to\s+the\s+editor\]?(?:\s*[:—–-]|$)").unwrap(), "Letters to the Editor"),
            (Regex::new(r"(?i)^\[?book\s+reviews?\]?(?:\s*[:—–-]|$)").unwrap(), "Book Review"),
            (Regex::new(r"(?i)^\[?books\s+et\s+al\.?\]?\s*[:—–-]").unwrap(), "Books et al."),
            (Regex::new(r"(?i)^\[?policy\s+forum\]?\s*[:—–-]").unwrap(), "Policy Forum"),
            (Regex::new(r"(?i)^\[?working\s+life\]?\s*[:—–-]").unwrap(), "Working Life"),
            (Regex::new(r"(?i)^\[?career(?:\s+(?:q&a|feature|column|brief|news))?\]?\s*[:—–-]").unwrap(), "Career"),
            (Regex::new(r"(?i)^\[?obituar(?:y|ies)\]?\s*[:—–-]").unwrap(), "Obituary"),
            (Regex::new(r"(?i)^\[?in\s+memoriam\]?(?:\s*[:—–-]|$)").unwrap(), "Obituary"),
            (Regex::new(r"(?i)^\[?research\s+highlights?\]?\s*[:—–-]").unwrap(), "Research Highlight"),
            (Regex::new(r"(?i)^\[?spotlight\]?\s*[:—–-]").unwrap(), "Spotlight"),
            (Regex::new(r"(?i)^\[?in\s+brief\]?\s*[:—–-]").unwrap(), "In Brief"),
            (Regex::new(r"(?i)^\[?(?:front|back|inside(?:\s+front|\s+back)?)\s+cover(?:\s+picture)?\]?(?:\s*[:—–-]|$)").unwrap(), "Cover"),
            (Regex::new(r"(?i)^\[?cover\s+picture\]?(?:\s*[:—–-]|$)").unwrap(), "Cover"),
            (Regex::new(r"(?i)^\[?frontispiece\]?(?:\s*[:—–-]|$)").unwrap(), "Cover"),
            (Regex::new(r"(?i)^\[?(?:masthead|table\s+of\s+contents|issue\s+information)\]?(?:\s*[:—–-]|$)").unwrap(), "Issue Information"),
            (Regex::new(r"(?i)^\[?call\s+for\s+papers\]?(?:\s*[:—–-]|$)").unwrap(), "Announcement"),
            (Regex::new(r"(?i)^\[?commits?\]?\s*[:—–-]").unwrap(), "Commit"),
        ]
    });

    for (regex, section) in RULES.iter() {
        if regex.is_match(trimmed) {
            return Some(*section);
        }
    }
    None
}

fn classify_non_research_summary(summary: &str) -> Option<&'static str> {
    let trimmed = summary.trim();
    if trimmed.is_empty() {
        return None;
    }
    static SUMMARY_RULES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
        vec![
            (Regex::new(r"(?i)^(?:author|publisher)\s+correction\b").unwrap(), "Correction"),
            (Regex::new(r"(?i)^news\s*(?:&|and)\s*views\b").unwrap(), "News & Views"),
            (Regex::new(r"(?i)^nature\s+briefing\b").unwrap(), "Briefing"),
            (Regex::new(r"(?i)^nature\s+podcast\b").unwrap(), "Podcast"),
            (Regex::new(r"(?i)^(?:front|back|inside(?:\s+front|\s+back)?)\s+cover\s*[:—–-]").unwrap(), "Cover"),
            (Regex::new(r"(?i)^cover\s+picture\s*[:—–-]").unwrap(), "Cover"),
        ]
    });
    for (regex, section) in SUMMARY_RULES.iter() {
        if regex.is_match(trimmed) {
            return Some(*section);
        }
    }
    None
}

fn is_review_title(title: &str) -> bool {
    static REVIEW_TITLE_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(?:^\[?(?:mini-?review|review(?:\s+article)?|tutorial\s+review|topical\s+review|invited\s+review)\]?\s*[:—–-]|:\s*a\s+(?:comprehensive\s+|mini-?|systematic\s+|topical\s+|critical\s+|brief\s+|tutorial\s+)?review\b|\b(?:mini-?review|topical\s+review|tutorial\s+review)\b)",
        )
        .unwrap()
    });
    REVIEW_TITLE_RE.is_match(title.trim())
}

fn normalize_label(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| matches!(c, '[' | ']' | '(' | ')' | ':' | '.' | ',' | ';'))
        .to_ascii_lowercase()
}

fn normalize_lookup_key(raw: &str) -> String {
    raw.trim()
        .trim_end_matches('/')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn push_key(keys: &mut Vec<String>, raw: &str) {
    let key = normalize_lookup_key(raw);
    if !key.is_empty() && !keys.contains(&key) {
        keys.push(key);
    }
}

fn clean_xml_text(raw: &str) -> String {
    let stripped = raw
        .trim()
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
        .unwrap_or(raw.trim());
    let decoded = stripped
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'");
    let mut out = String::with_capacity(decoded.len());
    let mut in_tag = false;
    for ch in decoded.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_xml_extracts_prism_section_and_dc_type() {
        let xml = br#"
        <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
                 xmlns:dc="http://purl.org/dc/elements/1.1/"
                 xmlns:prism="http://prismstandard.org/namespaces/basic/2.0/">
          <item rdf:about="https://www.nature.com/articles/s41566-026-0001-x">
            <title>Integrated lithium niobate microcomb</title>
            <link>https://www.nature.com/articles/s41566-026-0001-x</link>
            <prism:section>Article</prism:section>
          </item>
          <item rdf:about="https://www.nature.com/articles/d41586-026-0002-y">
            <title>Quantum funding rises in Europe</title>
            <link>https://www.nature.com/articles/d41586-026-0002-y</link>
            <prism:section>News</prism:section>
          </item>
          <item rdf:about="https://www.nature.com/articles/s41578-026-0003-z">
            <title>Nanophotonic metasurfaces</title>
            <link>https://www.nature.com/articles/s41578-026-0003-z</link>
            <dc:type>Review Article</dc:type>
          </item>
        </rdf:RDF>
        "#;

        let index = RawFeedTypeIndex::parse_xml(xml);
        assert_eq!(
            index.lookup(
                "https://www.nature.com/articles/s41566-026-0001-x",
                Some("https://www.nature.com/articles/s41566-026-0001-x"),
                "Integrated lithium niobate microcomb"
            ),
            vec!["Article"]
        );
        assert_eq!(
            index.lookup(
                "https://www.nature.com/articles/d41586-026-0002-y",
                None,
                "Quantum funding rises in Europe"
            ),
            vec!["News"]
        );
        assert_eq!(
            index.lookup(
                "https://www.nature.com/articles/s41578-026-0003-z",
                None,
                "Nanophotonic metasurfaces"
            ),
            vec!["Review Article"]
        );
    }

    #[test]
    fn classifies_research_and_review_as_scholarly() {
        let research = classify_feed_entry(
            "Topological photonics on a chip",
            Some("https://www.nature.com/articles/s41566-026-01234-5"),
            Some("We demonstrate a topological laser."),
            &[],
            &["Research Article".into()],
        );
        assert_eq!(research.article_type, FeedArticleType::Research);

        let review = classify_feed_entry(
            "Nonlinear optics in thin-film lithium niobate",
            Some("https://www.nature.com/articles/s41578-026-00999-1"),
            None,
            &["Review".into()],
            &[],
        );
        assert_eq!(review.article_type, FeedArticleType::Review);

        let review_from_title = classify_feed_entry(
            "Integrated photonic quantum computing: a comprehensive review",
            Some("https://opg.optica.org/optica/abstract.cfm?uri=optica-13-1-1"),
            None,
            &[],
            &[],
        );
        assert_eq!(review_from_title.article_type, FeedArticleType::Review);
    }

    #[test]
    fn filters_out_news_comments_editorials_corrections_and_commits() {
        let cases = [
            (
                "Quantum budget debate heats up",
                Some("https://www.nature.com/articles/d41586-026-00111-1"),
                vec![],
            ),
            (
                "Author Correction: High-Q silicon nitride resonators",
                Some("https://www.nature.com/articles/s41566-026-01235-6"),
                vec![],
            ),
            (
                "Daily briefing: Why lasers are shrinking",
                Some("https://www.nature.com/articles/s41586-026-01236-7"),
                vec![],
            ),
            (
                "Comment on \"Entanglement swapping in optical fibers\"",
                Some("https://journals.aps.org/prl/abstract/10.1103/PhysRevLett.136.018901"),
                vec![],
            ),
            (
                "Reply to Comment on \"Entanglement swapping in optical fibers\"",
                Some("https://journals.aps.org/prl/abstract/10.1103/PhysRevLett.136.018902"),
                vec![],
            ),
            (
                "Editorial: Open optics data",
                Some("https://opg.optica.org/optica/abstract.cfm?uri=optica-13-1-2"),
                vec![],
            ),
            (
                "Cover Picture: Photonic crystal waveguide",
                Some("https://onlinelibrary.wiley.com/doi/10.1002/adom.202600001"),
                vec![],
            ),
            (
                "Open science needs reform",
                Some("https://www.science.org/doi/10.1126/science.abc1234"),
                vec!["Letters".into()],
            ),
            (
                "Fix typo in README",
                Some("https://github.com/org/repo/commit/abcdef123456"),
                vec![],
            ),
            (
                "Peer review reform",
                Some("https://example.org/item"),
                vec!["News & Views".into()],
            ),
        ];

        for (title, link, sections) in cases {
            let result = classify_feed_entry(title, link, None, &[], &sections);
            assert_eq!(
                result.article_type,
                FeedArticleType::NonResearch,
                "expected non_research for title={title:?} link={link:?} sections={sections:?}"
            );
        }
    }

    #[test]
    fn keeps_real_papers_mentioning_news_or_comments_in_topic() {
        let fake_news_paper = classify_feed_entry(
            "Fake News Detection Using Graph Neural Networks",
            Some("https://arxiv.org/abs/2601.00001"),
            Some("We propose a graph neural network for social media misinformation."),
            &[],
            &[],
        );
        assert_eq!(fake_news_paper.article_type, FeedArticleType::Research);

        let comment_code_paper = classify_feed_entry(
            "Automatic Code Comment Generation via Retrieval-Augmented Transformers",
            Some("https://arxiv.org/abs/2601.00002"),
            None,
            &[],
            &[],
        );
        assert_eq!(comment_code_paper.article_type, FeedArticleType::Research);
    }
}
