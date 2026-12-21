use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub const MAX_SYMBOL_HITS: usize = 500;

#[derive(Clone, Debug)]
pub struct SymbolEntry {
    pub text: String,
    pub keywords: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SymbolCategory {
    pub id: String,
    pub title: String,
    pub keywords: Vec<String>,
    pub entries: Vec<SymbolEntry>,
}

#[derive(Clone, Debug)]
pub struct SymbolBook {
    categories: Vec<SymbolCategory>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SymbolHit {
    Category(usize),
    Entry { category: usize, entry: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SymbolLevel {
    Root,
    Category(usize),
}

#[derive(Clone, Debug)]
pub struct SymbolSession {
    pub level: SymbolLevel,
    pub query: String,
    pub hits: Vec<SymbolHit>,
}

static BOOK: OnceLock<SymbolBook> = OnceLock::new();

pub fn symbol_book() -> &'static SymbolBook {
    BOOK.get_or_init(|| SymbolBook::parse(include_str!("../resources/symbols.tsv")))
}

fn split_keywords(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    raw.split(|c: char| c.is_whitespace() || matches!(c, ',' | '，' | ';' | '；'))
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| seen.insert(s.clone()))
        .collect()
}

fn keyword_score(keywords: &[String], q: &str) -> u32 {
    let mut best = 0;
    for kw in keywords {
        let score = if kw == q {
            100
        } else if kw.starts_with(q) {
            85
        } else if kw.contains(q) {
            60
        } else {
            0
        };
        best = best.max(score);
    }
    best
}

impl SymbolBook {
    fn parse(tsv: &str) -> Self {
        let mut categories: Vec<SymbolCategory> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        for line in tsv.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() != 5 {
                continue;
            }
            let (id, title, cat_kw, text, sym_kw) =
                (cols[0].trim(), cols[1].trim(), cols[2], cols[3], cols[4]);
            if id.is_empty() || title.is_empty() || text.is_empty() {
                continue;
            }
            let cat_idx = match index.get(id) {
                Some(&i) => i,
                None => {
                    let i = categories.len();
                    index.insert(id.to_string(), i);
                    categories.push(SymbolCategory {
                        id: id.to_string(),
                        title: title.to_string(),
                        keywords: split_keywords(cat_kw),
                        entries: Vec::new(),
                    });
                    i
                }
            };
            let cat = &mut categories[cat_idx];
            let keywords = split_keywords(sym_kw);
            if let Some(existing) = cat.entries.iter_mut().find(|e| e.text == text) {
                for kw in keywords {
                    if !existing.keywords.contains(&kw) {
                        existing.keywords.push(kw);
                    }
                }
            } else {
                cat.entries.push(SymbolEntry {
                    text: text.to_string(),
                    keywords,
                });
            }
        }
        SymbolBook { categories }
    }

    fn category_visible(&self, cat: usize, emoji_enabled: bool) -> bool {
        let c = match self.categories.get(cat) {
            Some(c) => c,
            None => return false,
        };
        if emoji_enabled {
            return true;
        }
        !(c.id.starts_with("emoji") || c.title.contains("Emoji"))
    }

    fn entry_visible(&self, cat: usize, entry: usize, emoji_enabled: bool) -> bool {
        if emoji_enabled {
            return true;
        }
        if !self.category_visible(cat, emoji_enabled) {
            return false;
        }
        let text = self.categories[cat].entries[entry].text.as_str();
        !text.chars().any(|c| c as u32 >= 0x1F000 || c == '\u{fe0f}')
    }

    fn visible_categories(&self, emoji_enabled: bool) -> Vec<usize> {
        (0..self.categories.len())
            .filter(|&i| self.category_visible(i, emoji_enabled))
            .collect()
    }

    fn category_hits(&self, q: &str, emoji_enabled: bool) -> Vec<(u32, usize)> {
        let mut hits: Vec<(u32, usize)> = Vec::new();
        for cat_idx in self.visible_categories(emoji_enabled) {
            let cat = &self.categories[cat_idx];
            let mut score = keyword_score(&cat.keywords, q);
            let title = cat.title.to_lowercase();
            let id = cat.id.to_lowercase();
            if title == q || id == q {
                score = score.max(100);
            } else if title.starts_with(q) || id.starts_with(q) {
                score = score.max(85);
            } else if title.contains(q) || id.contains(q) {
                score = score.max(60);
            }
            if score > 0 {
                hits.push((score, cat_idx));
            }
        }
        hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        hits
    }

    fn entry_score(&self, cat_idx: usize, entry_idx: usize, q: &str) -> u32 {
        let cat = &self.categories[cat_idx];
        let entry = &cat.entries[entry_idx];
        if entry.text.to_lowercase() == q {
            return 110;
        }
        keyword_score(&entry.keywords, q)
    }

    fn entry_hits(&self, q: &str, emoji_enabled: bool, only: Option<usize>, limit: usize) -> Vec<SymbolHit> {
        let mut scored: Vec<(u32, usize, usize)> = Vec::new();
        let categories: Vec<usize> = match only {
            Some(cat) => {
                if self.category_visible(cat, emoji_enabled) {
                    vec![cat]
                } else {
                    Vec::new()
                }
            }
            None => self.visible_categories(emoji_enabled),
        };
        for cat_idx in categories {
            let cat = &self.categories[cat_idx];
            for entry_idx in 0..cat.entries.len() {
                if !self.entry_visible(cat_idx, entry_idx, emoji_enabled) {
                    continue;
                }
                let score = if q.is_empty() {
                    1
                } else {
                    self.entry_score(cat_idx, entry_idx, q)
                };
                if score > 0 {
                    scored.push((score, cat_idx, entry_idx));
                }
            }
        }
        if !q.is_empty() {
            scored.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then(a.1.cmp(&b.1))
                    .then(a.2.cmp(&b.2))
            });
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut out = Vec::with_capacity(limit.min(scored.len()));
        for (_, category, entry) in scored {
            let text = &self.categories[category].entries[entry].text;
            if !seen.insert(text.clone()) {
                continue;
            }
            out.push(SymbolHit::Entry { category, entry });
            if out.len() >= limit {
                break;
            }
        }
        out
    }

    pub fn category_count(&self) -> usize {
        self.categories.len()
    }

    pub fn category_title(&self, cat: usize) -> &str {
        self.categories
            .get(cat)
            .map(|c| c.title.as_str())
            .unwrap_or("")
    }

    pub fn hit_text(&self, hit: &SymbolHit) -> &str {
        match *hit {
            SymbolHit::Category(cat) => self.category_title(cat),
            SymbolHit::Entry { category, entry } => self
                .categories
                .get(category)
                .and_then(|c| c.entries.get(entry))
                .map(|e| e.text.as_str())
                .unwrap_or(""),
        }
    }

    pub fn hits(&self, level: &SymbolLevel, query: &str, emoji_enabled: bool, limit: usize) -> Vec<SymbolHit> {
        let q = query.trim().to_ascii_lowercase();
        match level {
            SymbolLevel::Category(cat) => self.entry_hits(&q, emoji_enabled, Some(*cat), limit),
            SymbolLevel::Root => {
                if q.is_empty() {
                    return self
                        .visible_categories(emoji_enabled)
                        .into_iter()
                        .take(limit)
                        .map(SymbolHit::Category)
                        .collect();
                }
                let cats = self.category_hits(&q, emoji_enabled);
                let mut out: Vec<SymbolHit> = cats
                    .into_iter()
                    .take(limit.min(24))
                    .map(|(_, cat)| SymbolHit::Category(cat))
                    .collect();
                let remaining = limit.saturating_sub(out.len());
                if remaining > 0 {
                    out.extend(self.entry_hits(&q, emoji_enabled, None, remaining + 64));
                    let mut seen = HashSet::new();
                    out.retain(|h| match h {
                        SymbolHit::Category(_) => true,
                        SymbolHit::Entry { .. } => seen.insert(self.hit_text(h).to_string()),
                    });
                    out.truncate(limit);
                }
                out
            }
        }
    }
}

impl SymbolSession {
    pub fn new() -> Self {
        let mut s = SymbolSession {
            level: SymbolLevel::Root,
            query: String::new(),
            hits: Vec::new(),
        };
        s.refresh(true);
        s
    }

    pub fn refresh(&mut self, emoji_enabled: bool) {
        let book = symbol_book();
        if let SymbolLevel::Category(cat) = self.level {
            if !book.category_visible(cat, emoji_enabled) {
                self.level = SymbolLevel::Root;
                self.query.clear();
            }
        }
        let limit = if matches!(self.level, SymbolLevel::Root) && self.query.is_empty() {
            MAX_SYMBOL_HITS
        } else if matches!(self.level, SymbolLevel::Root) {
            120
        } else {
            MAX_SYMBOL_HITS
        };
        self.hits = book.hits(&self.level, &self.query, emoji_enabled, limit);
    }

    pub fn display(&self) -> String {
        let book = symbol_book();
        match &self.level {
            SymbolLevel::Root => {
                if self.query.is_empty() {
                    "符号".to_string()
                } else {
                    format!("符号 · {}", self.query)
                }
            }
            SymbolLevel::Category(cat) => {
                let title = book.category_title(*cat);
                if self.query.is_empty() {
                    format!("符号 · {title}")
                } else {
                    format!("符号 · {title} · {}", self.query)
                }
            }
        }
    }

    pub fn hit_text(&self, index: usize) -> Option<&str> {
        self.hits.get(index).map(|h| symbol_book().hit_text(h))
    }
}

impl Default for SymbolSession {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root_hits(query: &str) -> Vec<SymbolHit> {
        symbol_book().hits(&SymbolLevel::Root, query, true, MAX_SYMBOL_HITS)
    }

    #[test]
    fn kana_aliases_find_japanese_category_and_entries() {
        for query in [
            "jiaming",
            "pingjiaming",
            "pianjiaming",
            "hiragana",
            "katakana",
            "kana",
        ] {
            let jp = root_hits(query).into_iter().find_map(|hit| match hit {
                SymbolHit::Category(cat)
                    if symbol_book().category_title(cat) == "日文符号" =>
                {
                    Some(cat)
                }
                _ => None,
            });
            assert!(
                jp.is_some(),
                "query {query} should find japaneseSymbols category"
            );
        }
        let jp = root_hits("jiaming")
            .into_iter()
            .find_map(|hit| match hit {
                SymbolHit::Category(cat)
                    if symbol_book().category_title(cat) == "日文符号" =>
                {
                    Some(cat)
                }
                _ => None,
            })
            .expect("japanese category");
        let entries = symbol_book().hits(
            &SymbolLevel::Category(jp),
            "katakana",
            true,
            MAX_SYMBOL_HITS,
        );
        assert!(entries
            .iter()
            .any(|hit| symbol_book().hit_text(hit) == "カ"));
    }

    #[test]
    fn bianhao_alias_finds_numeric_category() {
        let hits = root_hits("bianhao");
        assert!(hits.iter().any(|hit| matches!(
            hit,
            SymbolHit::Category(cat) if symbol_book().category_title(*cat) == "数字序号"
        )));
    }
}
