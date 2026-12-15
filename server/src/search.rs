//! Search index over the content of all sessions (tantivy).
//!
//! One document per session. The ranking follows `mnemoloom`: each word or
//! `"quoted phrase"` of the query can match, the full query as one phrase
//! gets a boost, and newer sessions rank higher. Two additions make the
//! search tolerant: the last word also matches as a prefix (search while you
//! type), and each long word also matches with one typing error.
//!
//! The index is in `<dir>`, with `state.json` (`{key: stamp}`) next to it.
//! [`Search::sync`] adds new and changed sessions and removes deleted ones.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use serde::Serialize;
use tantivy::collector::TopDocs;
use tantivy::directory::MmapDirectory;
use tantivy::query::{
    BooleanQuery, BoostQuery, FuzzyTermQuery, Occur, PhraseQuery, Query, TermQuery,
};
use tantivy::schema::{Field, IndexRecordOption, STORED, STRING, Schema, TEXT, Term, Value as _};
use tantivy::snippet::SnippetGenerator;
use tantivy::{DocAddress, Index, IndexReader, IndexWriter, ReloadPolicy, TantivyDocument};

use crate::model::{Agent, Event};
use crate::parse;
use crate::sessions::Session;

/// Change this when the schema or the content of a document changes.
/// A different stamp makes the server build the index again.
/// All versions of the stamp start with this text.
const VERSION_PREFIX: &str = "switchboard-idx";
const VERSION: &str = "switchboard-idx2";
const WRITER_BUDGET: usize = 50_000_000;
/// Documents that the text query returns before the recency sort.
const TOP_HITS: usize = 200;
const PHRASE_BOOST: f32 = 5.0;
const TITLE_BOOST: f32 = 3.0;
/// A match with a typing error counts less than an exact match.
const FUZZY_BOOST: f32 = 0.3;
/// Shorter words have too many neighbours for a tolerant match.
const FUZZY_MIN_CHARS: usize = 5;
const STATE_FILE: &str = "state.json";
const RECENCY_SECS: f64 = 7.0 * 86_400.0;
const SNIPPET_CHARS: usize = 160;
/// Units of a query that are used. A longer query is cut.
const MAX_UNITS: usize = 16;
/// Text before the matching word in the snippet of a tolerant match.
const SNIPPET_LEAD: usize = 40;
/// Maximum length of one tool input in a document.
const TOOL_INPUT_CHARS: usize = 2000;

#[derive(Clone, Copy)]
struct Fields {
    /// `<agent>:<session id>`. Identifies the document. Also a fast column,
    /// so that a query reads it without the stored content.
    key: Field,
    /// Name of the agent, for the agent filter.
    agent: Field,
    title: Field,
    cwd: Field,
    content: Field,
}

fn schema() -> Schema {
    let mut b = Schema::builder();
    b.add_text_field("key", STRING.set_fast("raw"));
    b.add_text_field("agent", STRING);
    b.add_text_field("title", TEXT);
    b.add_text_field("cwd", TEXT);
    b.add_text_field("content", TEXT | STORED);
    b.build()
}

/// One piece of a snippet. `hit` is true for text that matches the query.
#[derive(Debug, Serialize, PartialEq)]
pub struct Part {
    pub text: String,
    pub hit: bool,
}

#[derive(Debug)]
pub struct Hit {
    /// Key of the session. See [`key`].
    pub key: String,
    pub snippet: Vec<Part>,
}

pub struct Search {
    dir: PathBuf,
    index: Index,
    reader: IndexReader,
    fields: Fields,
    writer: Mutex<IndexWriter<TantivyDocument>>,
    /// Stamp of each indexed session, by key.
    state: Mutex<HashMap<String, String>>,
}

fn agent_name(agent: Agent) -> String {
    let value = serde_json::to_value(agent).ok();
    value
        .as_ref()
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// `<agent>:<session id>`. Identifies a session in the index.
pub fn key(s: &Session) -> String {
    format!("{}:{}", agent_name(s.agent), s.id)
}

/// A session is indexed again when its file, title or directory changes.
fn stamp(s: &Session) -> String {
    let size = fs::metadata(&s.path).map_or(0, |m| m.len());
    format!("{}:{size}:{}:{}", s.updated, s.title, s.cwd)
}

/// The searchable text of a session: prompts, answers, reasoning, and the
/// names and inputs of tool calls. Tool outputs are not included: they are
/// large and they hide the conversation in the results.
fn content(events: &[Event]) -> String {
    let mut out = String::new();
    for e in events {
        let Event::Block { text, tool, .. } = e else {
            continue;
        };
        if let Some(tool) = tool {
            out.push_str(&tool.name);
            out.push(' ');
            let input = match &tool.input {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            out.extend(input.chars().take(TOOL_INPUT_CHARS));
        } else {
            out.push_str(text);
        }
        out.push_str("\n\n");
    }
    out
}

impl Search {
    /// Open the index in `dir`. Make it if it does not exist. Build it again
    /// if another version of the server made it.
    pub fn open(dir: &Path) -> anyhow::Result<Search> {
        let version = dir.join("VERSION");
        let found = fs::read_to_string(&version).ok();
        let empty = fs::read_dir(dir).map_or(true, |mut d| d.next().is_none());
        match found.as_deref() {
            Some(VERSION) => {}
            // An index of an older version. It is safe to delete it.
            Some(v) if v.starts_with(VERSION_PREFIX) => {
                fs::remove_dir_all(dir).with_context(|| format!("remove {}", dir.display()))?;
            }
            _ if empty => {}
            _ => anyhow::bail!(
                "{} is not empty and is not a search index. Give an empty directory.",
                dir.display()
            ),
        }
        fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;

        let index = Index::open_or_create(MmapDirectory::open(dir)?, schema())?;
        let s = index.schema();
        let fields = Fields {
            key: s.get_field("key")?,
            agent: s.get_field("agent")?,
            title: s.get_field("title")?,
            cwd: s.get_field("cwd")?,
            content: s.get_field("content")?,
        };
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;
        let mut writer: IndexWriter<TantivyDocument> =
            index.writer_with_num_threads(1, WRITER_BUDGET)?;
        let state = fs::read(dir.join(STATE_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        // Without the state, the server cannot know which documents are
        // old. Start with an empty index.
        let state = match state {
            Some(state) => state,
            None => {
                writer.delete_all_documents()?;
                writer.commit()?;
                reader.reload()?;
                HashMap::new()
            }
        };
        fs::write(&version, VERSION)?;
        Ok(Search {
            dir: dir.to_path_buf(),
            index,
            reader,
            fields,
            writer: Mutex::new(writer),
            state: Mutex::new(state),
        })
    }

    /// Make the index agree with `sessions`. Returns the number of documents
    /// that changed.
    pub fn sync(&self, sessions: &[Session]) -> anyhow::Result<usize> {
        let mut writer = self.writer.lock().unwrap();
        let mut state = self.state.lock().unwrap().clone();
        let staged = self.stage(&mut writer, &mut state, sessions);
        let changed = match staged {
            Ok(0) => return Ok(0),
            Ok(n) => n,
            Err(e) => {
                // Drop the staged changes. If not, the next pass commits them.
                writer.rollback()?;
                return Err(e);
            }
        };
        // Write the state before the commit. After a crash between the two,
        // the state is ahead of the index: sessions can be missing from the
        // index until they change, but no deleted session stays in it.
        let tmp = self.dir.join("state.json.tmp");
        fs::write(&tmp, serde_json::to_vec(&state)?)?;
        fs::rename(&tmp, self.dir.join(STATE_FILE))?;
        writer.commit()?;
        self.reader.reload()?;
        *self.state.lock().unwrap() = state;
        Ok(changed)
    }

    /// Add the changes to the writer and to `state`. Does not commit.
    fn stage(
        &self,
        writer: &mut IndexWriter<TantivyDocument>,
        state: &mut HashMap<String, String>,
        sessions: &[Session],
    ) -> anyhow::Result<usize> {
        let f = self.fields;
        let mut changed = 0;
        let mut seen = HashSet::new();
        for s in sessions {
            let (key, stamp) = (key(s), stamp(s));
            seen.insert(key.clone());
            if state.get(&key) == Some(&stamp) {
                continue;
            }
            let Ok(events) = parse::transcript(s.agent, &s.path) else {
                continue;
            };
            let mut doc = TantivyDocument::default();
            doc.add_text(f.key, &key);
            doc.add_text(f.agent, agent_name(s.agent));
            doc.add_text(f.title, &s.title);
            doc.add_text(f.cwd, &s.cwd);
            doc.add_text(f.content, content(&events));
            writer.delete_term(Term::from_field_text(f.key, &key));
            writer.add_document(doc)?;
            state.insert(key, stamp);
            changed += 1;
        }
        let gone: Vec<String> = state
            .keys()
            .filter(|k| !seen.contains(*k))
            .cloned()
            .collect();
        for key in gone {
            writer.delete_term(Term::from_field_text(f.key, &key));
            state.remove(&key);
            changed += 1;
        }
        Ok(changed)
    }

    /// Number of sessions in the index.
    pub fn len(&self) -> usize {
        self.state.lock().unwrap().len()
    }

    fn tokens(&self, field: Field, text: &str) -> Vec<Term> {
        let Ok(mut analyzer) = self.index.tokenizer_for_field(field) else {
            return Vec::new();
        };
        let mut stream = analyzer.token_stream(text);
        let mut out = Vec::new();
        while stream.advance() {
            out.push(Term::from_field_text(field, &stream.token().text));
        }
        out
    }

    /// Exact query for one unit in one field: a term, or a phrase when the
    /// unit has more than one token (`"a b"`, `std::fs`).
    fn exact(&self, field: Field, unit: &str) -> Option<Box<dyn Query>> {
        let mut terms = self.tokens(field, unit);
        match terms.len() {
            0 => None,
            1 => Some(Box::new(TermQuery::new(
                terms.remove(0),
                IndexRecordOption::WithFreqs,
            ))),
            _ => Some(Box::new(PhraseQuery::new(terms))),
        }
    }

    /// Search for `raw`. Returns the best `limit` sessions. `agent` limits
    /// the search to one agent. `updated` gives the time of the last change
    /// of each session, by key, for the ranking.
    pub fn query(
        &self,
        raw: &str,
        agent: Option<Agent>,
        updated: &HashMap<String, u64>,
        limit: usize,
    ) -> Vec<Hit> {
        let f = self.fields;
        let mut units = query_units(raw);
        units.truncate(MAX_UNITS);
        // While the user types, the last word is not complete.
        let typing = !raw.ends_with(char::is_whitespace) && !raw.ends_with('"');

        let mut clauses: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        // Exact matches in the content. Also the source of the snippets.
        let mut exact_content: Vec<(Occur, Box<dyn Query>)> = Vec::new();
        // Words that match in a tolerant way, for the snippets.
        let mut tolerant = Tolerant::default();
        for (i, unit) in units.iter().enumerate() {
            if let Some(q) = self.exact(f.content, unit) {
                exact_content.push((Occur::Should, q.box_clone()));
                clauses.push((Occur::Should, q));
            }
            if let Some(q) = self.exact(f.title, unit) {
                clauses.push((Occur::Should, Box::new(BoostQuery::new(q, TITLE_BOOST))));
            }
            if let Some(q) = self.exact(f.cwd, unit) {
                clauses.push((Occur::Should, q));
            }
            // Tolerant matches, for a unit that is one word.
            let words = self.tokens(f.content, unit);
            let [word] = words.as_slice() else { continue };
            let text = word.value().as_str().unwrap_or("").to_string();
            let chars = text.chars().count();
            let prefix = typing && i == units.len() - 1 && chars >= 2;
            let fuzzy = chars >= FUZZY_MIN_CHARS;
            for (field, boost) in [(f.content, 1.0), (f.title, TITLE_BOOST)] {
                let term = Term::from_field_text(field, &text);
                if prefix {
                    let q = FuzzyTermQuery::new_prefix(term.clone(), 0, true);
                    clauses.push((Occur::Should, Box::new(BoostQuery::new(Box::new(q), boost))));
                }
                if fuzzy {
                    let q = FuzzyTermQuery::new(term, 1, true);
                    clauses.push((
                        Occur::Should,
                        Box::new(BoostQuery::new(Box::new(q), boost * FUZZY_BOOST)),
                    ));
                }
            }
            if prefix {
                tolerant.prefix = Some(text.chars().collect());
            }
            if fuzzy {
                tolerant.fuzzy.push(text.chars().collect());
            }
        }
        if clauses.is_empty() {
            return Vec::new();
        }
        let all: Vec<Term> = units
            .iter()
            .flat_map(|u| self.tokens(f.content, u))
            .collect();
        if all.len() > 1 {
            let phrase = BoostQuery::new(Box::new(PhraseQuery::new(all)), PHRASE_BOOST);
            clauses.push((Occur::Should, Box::new(phrase)));
        }
        let mut query = BooleanQuery::new(clauses);
        if let Some(agent) = agent {
            let term = Term::from_field_text(f.agent, &agent_name(agent));
            let only = TermQuery::new(term, IndexRecordOption::Basic);
            query = BooleanQuery::new(vec![
                (Occur::Must, Box::new(query)),
                (Occur::Must, Box::new(only)),
            ]);
        }

        let searcher = self.reader.searcher();
        let hits = searcher
            .search(&query, &TopDocs::with_limit(TOP_HITS).order_by_score())
            .unwrap_or_default();

        // Read the key of each hit from the fast column. This does not
        // load the stored content, which can be large.
        let keys: Vec<_> = searcher
            .segment_readers()
            .iter()
            .map(|seg| seg.fast_fields().str("key").ok().flatten())
            .collect();
        let key_of = |address: DocAddress| -> Option<String> {
            let column = keys.get(address.segment_ord as usize)?.as_ref()?;
            let ord = column.term_ords(address.doc_id).next()?;
            let mut key = String::new();
            column.ord_to_str(ord, &mut key).ok()?.then_some(key)
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut ranked: Vec<(f64, String, DocAddress)> = hits
            .into_iter()
            .filter_map(|(score, address)| {
                let key = key_of(address)?;
                let age = now.saturating_sub(*updated.get(&key)?) as f64;
                Some((f64::from(score) * recency(age), key, address))
            })
            .collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));

        let snippets =
            SnippetGenerator::create(&searcher, &BooleanQuery::new(exact_content), f.content)
                .map(|mut g| {
                    g.set_max_num_chars(SNIPPET_CHARS);
                    g
                })
                .ok();
        ranked
            .into_iter()
            .take(limit)
            .map(|(_, key, address)| {
                let doc = searcher.doc::<TantivyDocument>(address).ok();
                let text = doc
                    .as_ref()
                    .and_then(|d| d.get_first(f.content)?.as_str())
                    .unwrap_or("");
                let exact = snippets.as_ref().map(|g| g.snippet(text));
                let snippet = match exact.filter(|s| !s.highlighted().is_empty()) {
                    Some(s) => parts(s.fragment(), s.highlighted()),
                    None => tolerant.snippet(text),
                };
                Hit { key, snippet }
            })
            .collect()
    }
}

/// Split the input into units: `"quoted"` segments and words. There is no
/// query syntax: `:`, `(`, `+`, `-`, `*` are plain text.
fn query_units(raw: &str) -> Vec<&str> {
    raw.split('"')
        .enumerate()
        .flat_map(|(i, seg)| {
            if i % 2 == 1 {
                vec![seg]
            } else {
                seg.split_whitespace().collect()
            }
        })
        .filter(|u| !u.trim().is_empty())
        .collect()
}

/// `1 + exp(-age / 7d)`: a session from today counts twice.
fn recency(age_secs: f64) -> f64 {
    1.0 + (-age_secs.max(0.0) / RECENCY_SECS).exp()
}

/// Replace each run of whitespace with one space, so that a snippet fits
/// on few lines.
fn squeeze(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let c = if c.is_whitespace() { ' ' } else { c };
        if c != ' ' || !out.ends_with(' ') {
            out.push(c);
        }
    }
    out
}

/// Cut text into matching and other parts. `hits` are sorted byte ranges.
fn parts(text: &str, hits: &[std::ops::Range<usize>]) -> Vec<Part> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut push = |range: std::ops::Range<usize>, hit: bool| {
        if !range.is_empty() {
            out.push(Part {
                text: squeeze(&text[range]),
                hit,
            });
        }
    };
    for r in hits {
        push(at..r.start, false);
        push(r.clone(), true);
        at = r.end;
    }
    push(at..text.len(), false);
    out
}

/// True if `a` becomes `b` with one insert, delete, replace or swap of
/// adjacent characters.
fn one_edit(a: &[char], b: &[char]) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let start = short.iter().zip(long).take_while(|(x, y)| x == y).count();
    let (s, l) = (&short[start..], &long[start..]);
    match (long.len() - short.len(), s.len()) {
        (0, 0) => false,
        (0, 1) => true,
        (0, _) => s[1..] == l[1..] || (s[0] == l[1] && s[1] == l[0] && s[2..] == l[2..]),
        (1, _) => s == &l[1..],
        _ => false,
    }
}

/// The query words that can match in a tolerant way, in lower case.
#[derive(Default)]
struct Tolerant {
    /// The last word, while the user types it.
    prefix: Option<Vec<char>>,
    /// Words that can match with one typing error.
    fuzzy: Vec<Vec<char>>,
}

impl Tolerant {
    fn matches(&self, token: &[char]) -> bool {
        self.prefix.as_ref().is_some_and(|p| token.starts_with(p))
            || self
                .fuzzy
                .iter()
                .any(|w| token != w.as_slice() && one_edit(token, w))
    }

    /// Snippet for a session that has no exact match in its content: find
    /// the first word that matches by prefix or with one typing error, and
    /// show the text around it.
    fn snippet(&self, content: &str) -> Vec<Part> {
        if self.prefix.is_none() && self.fuzzy.is_empty() {
            return Vec::new();
        }
        let mut token: Vec<char> = Vec::new();
        let mut start = 0;
        let ends = content
            .char_indices()
            .map(|(i, c)| (i, Some(c)))
            .chain([(content.len(), None)]);
        for (i, c) in ends {
            if let Some(c) = c.filter(|c| c.is_alphanumeric()) {
                if token.is_empty() {
                    start = i;
                }
                token.extend(c.to_lowercase());
                continue;
            }
            if !token.is_empty() && self.matches(&token) {
                // Show a little text before the word and more after it, so
                // that the word is on the first line of the snippet.
                let mut lo = start.saturating_sub(SNIPPET_LEAD);
                while !content.is_char_boundary(lo) {
                    lo -= 1;
                }
                let mut hi = (i + SNIPPET_CHARS - SNIPPET_LEAD).min(content.len());
                while !content.is_char_boundary(hi) {
                    hi += 1;
                }
                let hit = start - lo..i - lo;
                return parts(&content[lo..hi], std::slice::from_ref(&hit));
            }
            token.clear();
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Agent;

    /// Make an index with three Claude sessions. Returns the sessions too.
    fn fixture(name: &str) -> (Search, Vec<Session>, PathBuf) {
        let root =
            std::env::temp_dir().join(format!("switchboard-search-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let texts = [
            (
                "a",
                "Rate limit fix",
                "the gateway returns 429 when the rate limit is reached",
            ),
            (
                "b",
                "Deploy pipeline",
                "kubernetes deployment rollout failed on staging",
            ),
            (
                "c",
                "Notes",
                "we must limit the rate of the importer. the limit is ten",
            ),
        ];
        let sessions = texts
            .iter()
            .map(|(id, title, text)| {
                let path = root.join(format!("{id}.jsonl"));
                let line = serde_json::json!({"type":"user","uuid":id,"message":{"content":text}});
                fs::write(&path, format!("{line}\n")).unwrap();
                Session {
                    project: None,
                    agent: Agent::Claude,
                    model_info: None,
                    activity: Default::default(),
                    last_answer: None,
                    id: id.to_string(),
                    title: title.to_string(),
                    cwd: "/tmp/app".to_string(),
                    updated: 1_000,
                    path,
                }
            })
            .collect::<Vec<_>>();
        let search = Search::open(&root.join("index")).unwrap();
        assert_eq!(search.sync(&sessions).unwrap(), 3);
        (search, sessions, root)
    }

    fn ids(search: &Search, sessions: &[Session], q: &str) -> Vec<String> {
        let updated = sessions.iter().map(|s| (key(s), s.updated)).collect();
        search
            .query(q, None, &updated, 10)
            .into_iter()
            .map(|h| h.key.trim_start_matches("claude:").to_string())
            .collect()
    }

    #[test]
    fn ranks_phrase_first_and_makes_snippets() {
        let (search, sessions, root) = fixture("phrase");
        // Both `a` and `c` have the two words. Only `a` has the phrase.
        assert_eq!(ids(&search, &sessions, "rate limit "), ["a", "c"]);
        let updated = sessions.iter().map(|s| (key(s), s.updated)).collect();
        let hit = &search.query("staging ", None, &updated, 10)[0];
        assert_eq!(hit.key, "claude:b");
        assert!(hit.snippet.contains(&Part {
            text: "staging".into(),
            hit: true
        }));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn matches_prefix_typo_and_title() {
        let (search, sessions, root) = fixture("fuzzy");
        // The last word is not complete.
        assert_eq!(ids(&search, &sessions, "kube"), ["b"]);
        // One wrong letter.
        assert_eq!(ids(&search, &sessions, "kubernetas "), ["b"]);
        // A word that is only in the title.
        assert_eq!(ids(&search, &sessions, "pipeline "), ["b"]);
        assert!(ids(&search, &sessions, "zzzzzz ").is_empty());
        // A tolerant match has a snippet too.
        let updated = sessions.iter().map(|s| (key(s), s.updated)).collect();
        let hit = &search.query("kubernetas ", None, &updated, 10)[0];
        assert_eq!(
            hit.snippet,
            [
                Part {
                    text: "kubernetes".into(),
                    hit: true
                },
                Part {
                    text: " deployment rollout failed on staging ".into(),
                    hit: false
                }
            ]
        );
        let chars = |s: &str| s.chars().collect::<Vec<_>>();
        assert!(one_edit(&chars("limit"), &chars("limti")));
        assert!(one_edit(&chars("limit"), &chars("limits")));
        assert!(!one_edit(&chars("limit"), &chars("lament")));
        assert!(!one_edit(&chars("limit"), &chars("limit")));
        // The agent filter. All sessions of the fixture are Claude sessions.
        assert!(
            search
                .query("kube", Some(Agent::Codex), &updated, 10)
                .is_empty()
        );
        assert_eq!(
            search
                .query("kube", Some(Agent::Claude), &updated, 10)
                .len(),
            1
        );
        // A word that is complete does not match as a prefix.
        assert!(ids(&search, &sessions, "kube ").is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn open_refuses_a_directory_that_is_not_an_index() {
        let root =
            std::env::temp_dir().join(format!("switchboard-search-open-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("notes.txt"), "keep me").unwrap();
        assert!(Search::open(&root).is_err());
        assert!(root.join("notes.txt").exists());
        // An index of an older version is replaced.
        fs::remove_file(root.join("notes.txt")).unwrap();
        fs::write(root.join("VERSION"), "switchboard-idx0").unwrap();
        assert!(Search::open(&root).is_ok());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sync_is_incremental() {
        let (search, mut sessions, root) = fixture("sync");
        assert_eq!(search.sync(&sessions).unwrap(), 0);
        // A changed file is indexed again. A deleted session is removed.
        let line =
            serde_json::json!({"type":"user","uuid":"a","message":{"content":"terraform plan"}});
        fs::write(&sessions[0].path, format!("{line}\n")).unwrap();
        sessions[0].updated = 2_000;
        sessions.pop();
        assert_eq!(search.sync(&sessions).unwrap(), 2);
        assert_eq!(ids(&search, &sessions, "terraform "), ["a"]);
        assert!(ids(&search, &sessions, "importer ").is_empty());
        assert_eq!(search.len(), 2);
        // The state survives a restart.
        drop(search);
        let search = Search::open(&root.join("index")).unwrap();
        assert_eq!(search.sync(&sessions).unwrap(), 0);
        fs::remove_dir_all(root).unwrap();
    }
}
