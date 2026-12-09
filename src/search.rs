use crate::error::AppError;
use crate::vault::Vault;
use serde::Serialize;

#[derive(Default)]
pub struct SearchIndex {
    docs: Vec<Doc>,
}

struct Doc {
    path: String,
    title: String,
    content: String,
}

#[derive(Serialize)]
pub struct Hit {
    pub path: String,
    pub title: String,
    pub snippet: String,
    pub score: u32,
}

impl SearchIndex {
    pub fn rebuild(&mut self, vault: &Vault) -> Result<(), AppError> {
        let mut docs = Vec::new();
        for (path, content) in vault.all_notes()? {
            docs.push(make_doc(path, content));
        }
        self.docs = docs;
        Ok(())
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let terms: Vec<&str> = q.split_whitespace().collect();
        let mut hits = Vec::new();
        for doc in &self.docs {
            let mut score = 0u32;
            let mut all = true;
            for term in &terms {
                let mut s = 0u32;
                if doc.path.to_lowercase().contains(term) {
                    s += 200;
                }
                if doc.title.to_lowercase().contains(term) {
                    s += 100;
                }
                let count = doc.content.matches(term).count() as u32;
                if count > 0 {
                    s += (count * 5).min(50);
                }
                if s == 0 {
                    all = false;
                    break;
                }
                score += s;
            }
            if !all {
                continue;
            }
            let snippet = snippet_for(&doc.content, terms.first().copied().unwrap_or(&q));
            hits.push(Hit {
                path: doc.path.clone(),
                title: doc.title.clone(),
                snippet,
                score,
            });
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
        hits.truncate(limit);
        hits
    }

    pub fn len(&self) -> usize {
        self.docs.len()
    }
}

fn make_doc(path: String, content: String) -> Doc {
    let title = content
        .lines()
        .find_map(|l| l.strip_prefix("# ").map(|s| s.trim().to_string()))
        .unwrap_or_else(|| {
            path.rsplit('/')
                .next()
                .unwrap_or(&path)
                .trim_end_matches(".md")
                .to_string()
        });
    Doc {
        path,
        title,
        content: content.to_lowercase(),
    }
}

fn snippet_for(content: &str, term: &str) -> String {
    let flat = content.replace('\n', " ");
    match flat.find(term) {
        Some(idx) => {
            let chars: Vec<char> = flat.chars().collect();
            let byte_to_char = flat[..idx].chars().count();
            let start = byte_to_char.saturating_sub(40);
            let end = (byte_to_char + term.chars().count() + 60).min(chars.len());
            let mut s: String = chars[start..end].iter().collect();
            if start > 0 {
                s.insert_str(0, "…");
            }
            if end < chars.len() {
                s.push('…');
            }
            s
        }
        None => flat.chars().take(120).collect(),
    }
}
