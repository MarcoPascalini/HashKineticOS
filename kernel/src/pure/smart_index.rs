// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! M07 Smart Explorer and Intelligent Workspaces (`HKUX-07-01`..`HKUX-07-10`).
//!
//! Offline-first per-user local index with query-time permission recheck, integer hybrid
//! lexical + local-embedding search with provenance, exact SHA-256 deduplication vs
//! non-destructive similarity suggestions, virtual smart folders, bounded file relationship
//! graph, opt-in file version timeline, searchable clipboard history, semantic workspace
//! grouping, permitted window recall, and Desktop Time Machine checkpoints.
//!
//! Pure `#![no_std]` + `alloc` logic: zero floating-point, zero `unsafe`, zero panics.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::clipboard::CanonicalFormat;
use crate::wm_registry::{
    DisplayId, DisplayWorkArea, LogicalRect, SessionId, WindowAbi, WindowHandle, WindowRegistry,
    WindowState, WorkspaceId,
};

/// Default maximum indexed documents per user.
pub const DEFAULT_MAX_INDEX_DOCS: usize = 4096;
/// Default maximum total excerpt bytes held in RAM by `LocalIndex` (4 MiB).
pub const DEFAULT_MAX_INDEX_BYTES: usize = 4 * 1024 * 1024;
/// Maximum edges tracked in `FileGraph`.
pub const MAX_GRAPH_EDGES: usize = 2048;
/// Maximum saved file versions per tracked path.
pub const MAX_VERSIONS_PER_FILE: usize = 32;
/// Maximum retained clipboard history entries per user.
pub const MAX_SMART_CLIPBOARD_HISTORY: usize = 64;
/// Maximum retained Desktop Time Machine checkpoints per session.
pub const MAX_CHECKPOINTS: usize = 32;

/// Errors returned by M07 smart explorer and workspace operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmartError {
    IndexPaused,
    ExcludedPath,
    BudgetExceeded,
    PermissionDenied,
    CrossUserDenied,
    ApprovalRequired,
    AlreadyExecuted,
    NotFound,
    UntrackedNoHistory,
    SensitiveExcluded,
    PayloadTooLarge,
}

/// Resource budget capping `LocalIndex` memory and disk footprint (`HKUX-07-01`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexBudget {
    pub max_docs: usize,
    pub max_bytes: usize,
}

impl Default for IndexBudget {
    fn default() -> Self {
        Self {
            max_docs: DEFAULT_MAX_INDEX_DOCS,
            max_bytes: DEFAULT_MAX_INDEX_BYTES,
        }
    }
}

/// Distinguishes deterministic exact matches from inferred local-model matches (`HKUX-07-02`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MatchProvenance {
    ExactFilename,
    ExactContent,
    InferredSemantic,
}

/// Single document record stored inside a per-user `LocalIndex`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexRecord {
    pub doc_id: u64,
    pub owner_uid: u32,
    pub path: String,
    pub file_type: String,
    pub modified_secs: u64,
    pub size_bytes: u64,
    pub sha256: [u8; 32],
    pub mounted: bool,
    pub text_excerpt: String,
    /// Optional quantized 8-D local semantic embedding (`i16`, zero floating-point).
    pub local_embedding: Option<[i16; 8]>,
}

/// Query parameters for hybrid offline lexical + optional local semantic search.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SearchFilter {
    pub query: String,
    pub path_prefix: Option<String>,
    pub file_type: Option<String>,
    pub min_modified_secs: Option<u64>,
    pub semantic_query: Option<[i16; 8]>,
    pub min_semantic_permille: u16,
}

/// Search hit carrying explicit provenance and snippet evidence (`HKUX-07-02`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub doc_id: u64,
    pub path: String,
    pub snippet: String,
    pub provenance: MatchProvenance,
    pub score_permille: u16,
    pub mounted: bool,
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h: String = haystack.chars().map(|c| c.to_ascii_lowercase()).collect();
    let n: String = needle.chars().map(|c| c.to_ascii_lowercase()).collect();
    h.contains(&n)
}

fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let mut x = 1u128 << ((128 - n.leading_zeros()).div_ceil(2));
    loop {
        let next = (x + n / x) / 2;
        if next >= x {
            return x;
        }
        x = next;
    }
}

/// Integer cosine similarity in permille (`0..=1000`), clamping negative correlations to `0`.
pub fn cosine_similarity_permille(a: &[i16; 8], b: &[i16; 8]) -> u16 {
    let mut dot: i128 = 0;
    let mut na: u128 = 0;
    let mut nb: u128 = 0;
    for i in 0..8 {
        let ai = a[i] as i128;
        let bi = b[i] as i128;
        dot += ai * bi;
        na += (ai * ai) as u128;
        nb += (bi * bi) as u128;
    }
    if dot <= 0 || na == 0 || nb == 0 {
        return 0;
    }
    let denom = isqrt_u128(na.saturating_mul(nb));
    if denom == 0 {
        return 0;
    }
    (((dot as u128).saturating_mul(1000)) / denom).min(1000) as u16
}

/// Offline-first per-user incremental local index (`HKUX-07-01`, `HKUX-07-02`).
#[derive(Clone, Debug)]
pub struct LocalIndex {
    owner_uid: u32,
    budget: IndexBudget,
    paused: bool,
    exclusions: Vec<String>,
    docs: BTreeMap<u64, IndexRecord>,
    used_bytes: usize,
}

impl LocalIndex {
    pub fn new(owner_uid: u32, budget: IndexBudget) -> Self {
        Self {
            owner_uid,
            budget,
            paused: false,
            exclusions: Vec::new(),
            docs: BTreeMap::new(),
            used_bytes: 0,
        }
    }

    pub fn owner_uid(&self) -> u32 {
        self.owner_uid
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn clear_all(&mut self) {
        self.docs.clear();
        self.used_bytes = 0;
    }

    pub fn doc_count(&self) -> usize {
        self.docs.len()
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    /// Add an excluded path prefix and immediately purge any previously indexed matching docs.
    pub fn add_exclusion(&mut self, prefix: &str) {
        let p = prefix.trim().to_string();
        if p.is_empty() {
            return;
        }
        if !self.exclusions.iter().any(|e| e == &p) {
            self.exclusions.push(p.clone());
        }
        let to_remove: Vec<u64> = self
            .docs
            .values()
            .filter(|d| d.path.starts_with(&p))
            .map(|d| d.doc_id)
            .collect();
        for id in to_remove {
            self.remove_doc(id);
        }
    }

    pub fn is_excluded(&self, path: &str) -> bool {
        self.exclusions.iter().any(|ex| path.starts_with(ex.as_str()))
    }

    pub fn exclusions(&self) -> &[String] {
        &self.exclusions
    }

    pub fn remove_exclusion(&mut self, prefix: &str) -> bool {
        let p = prefix.trim();
        let before = self.exclusions.len();
        self.exclusions.retain(|e| e != p);
        self.exclusions.len() != before
    }

    pub fn get_doc(&self, doc_id: u64) -> Option<&IndexRecord> {
        self.docs.get(&doc_id)
    }

    /// Incrementally ingest or update a document obeying pause, owner, exclusion, and RAM budgets.
    pub fn ingest(&mut self, record: IndexRecord) -> Result<(), SmartError> {
        if self.paused {
            return Err(SmartError::IndexPaused);
        }
        if record.owner_uid != self.owner_uid {
            return Err(SmartError::CrossUserDenied);
        }
        if self.is_excluded(&record.path) {
            return Err(SmartError::ExcludedPath);
        }
        let rec_bytes = record.path.len().saturating_add(record.text_excerpt.len());
        let old_bytes = self
            .docs
            .get(&record.doc_id)
            .map(|d| d.path.len().saturating_add(d.text_excerpt.len()))
            .unwrap_or(0);
        let replacing = self.docs.contains_key(&record.doc_id);
        if !replacing && self.docs.len() >= self.budget.max_docs {
            return Err(SmartError::BudgetExceeded);
        }
        let next_bytes = self.used_bytes.saturating_sub(old_bytes).saturating_add(rec_bytes);
        if next_bytes > self.budget.max_bytes {
            return Err(SmartError::BudgetExceeded);
        }
        self.used_bytes = next_bytes;
        self.docs.insert(record.doc_id, record);
        Ok(())
    }

    /// Remove a deleted or permission-revoked document from the index.
    pub fn remove_doc(&mut self, doc_id: u64) -> bool {
        if let Some(old) = self.docs.remove(&doc_id) {
            let b = old.path.len().saturating_add(old.text_excerpt.len());
            self.used_bytes = self.used_bytes.saturating_sub(b);
            true
        } else {
            false
        }
    }

    /// Rebuild index cleanly from a fresh snapshot of permitted records.
    pub fn rebuild(&mut self, records: Vec<IndexRecord>) -> usize {
        self.clear_all();
        let was_paused = self.paused;
        self.paused = false;
        let mut count = 0;
        for rec in records {
            if self.ingest(rec).is_ok() {
                count += 1;
            }
        }
        self.paused = was_paused;
        count
    }

    /// Query-time permission-rechecked hybrid offline lexical + optional local semantic search.
    /// Automatically prunes any entry whose permission was revoked or whose file disappeared!
    pub fn hybrid_search<F>(
        &mut self,
        caller_uid: u32,
        filter: &SearchFilter,
        mut can_read: F,
    ) -> Result<Vec<SearchHit>, SmartError>
    where
        F: FnMut(u64, &str) -> bool,
    {
        if caller_uid != self.owner_uid {
            return Err(SmartError::CrossUserDenied);
        }
        let mut revoked = Vec::new();
        let mut hits = Vec::new();
        let q = filter.query.trim();

        for doc in self.docs.values() {
            if !can_read(doc.doc_id, &doc.path) {
                revoked.push(doc.doc_id);
                continue;
            }
            if let Some(ref pref) = filter.path_prefix {
                if !doc.path.starts_with(pref.as_str()) {
                    continue;
                }
            }
            if let Some(ref ft) = filter.file_type {
                if !doc.file_type.eq_ignore_ascii_case(ft) {
                    continue;
                }
            }
            if let Some(min_mod) = filter.min_modified_secs {
                if doc.modified_secs < min_mod {
                    continue;
                }
            }

            let file_match = !q.is_empty() && contains_ci(&doc.path, q);
            let content_match = !q.is_empty() && contains_ci(&doc.text_excerpt, q);

            if q.is_empty() && filter.semantic_query.is_none() {
                hits.push(SearchHit {
                    doc_id: doc.doc_id,
                    path: doc.path.clone(),
                    snippet: doc.text_excerpt.clone(),
                    provenance: MatchProvenance::ExactFilename,
                    score_permille: 1000,
                    mounted: doc.mounted,
                });
            } else if file_match {
                hits.push(SearchHit {
                    doc_id: doc.doc_id,
                    path: doc.path.clone(),
                    snippet: doc.text_excerpt.clone(),
                    provenance: MatchProvenance::ExactFilename,
                    score_permille: 1000,
                    mounted: doc.mounted,
                });
            } else if content_match {
                hits.push(SearchHit {
                    doc_id: doc.doc_id,
                    path: doc.path.clone(),
                    snippet: doc.text_excerpt.clone(),
                    provenance: MatchProvenance::ExactContent,
                    score_permille: 900,
                    mounted: doc.mounted,
                });
            } else if let (Some(ref qv), Some(ref dv)) = (filter.semantic_query, doc.local_embedding) {
                let sim = cosine_similarity_permille(qv, dv);
                if sim >= filter.min_semantic_permille.max(1) {
                    hits.push(SearchHit {
                        doc_id: doc.doc_id,
                        path: doc.path.clone(),
                        snippet: doc.text_excerpt.clone(),
                        provenance: MatchProvenance::InferredSemantic,
                        score_permille: sim,
                        mounted: doc.mounted,
                    });
                }
            }
        }

        for id in revoked {
            self.remove_doc(id);
        }
        let prov_rank = |p: MatchProvenance| -> u8 {
            match p {
                MatchProvenance::ExactFilename => 2,
                MatchProvenance::ExactContent => 1,
                MatchProvenance::InferredSemantic => 0,
            }
        };
        hits.sort_by(|a, b| {
            prov_rank(b.provenance)
                .cmp(&prov_rank(a.provenance))
                .then_with(|| b.score_permille.cmp(&a.score_permille))
                .then_with(|| a.doc_id.cmp(&b.doc_id))
        });
        Ok(hits)
    }

    pub fn docs_iter(&self) -> impl Iterator<Item = &IndexRecord> {
        self.docs.values()
    }
}

/// Exact byte-identical duplicate group keyed by SHA-256 (`HKUX-07-03`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateGroup {
    pub sha256: [u8; 32],
    pub size_bytes: u64,
    pub paths: Vec<String>,
}

/// Non-destructive similarity suggestion; `auto_delete_allowed` is permanently `false`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimilaritySuggestion {
    pub path_a: String,
    pub path_b: String,
    pub score_permille: u16,
    pub auto_delete_allowed: bool,
}

/// Proposed file organization step generated in dry-run mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrganizeAction {
    CreateDir { path: String },
    Move { from: String, to: String },
}

/// Dry-run organization plan requiring explicit user approval before execution (`HKUX-07-03`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrganizePlan {
    pub plan_id: u64,
    pub actions: Vec<OrganizeAction>,
    pub approved: bool,
    pub executed: bool,
}

/// Exact SHA-256 duplicate finder, similarity proposer, and approval-gated organizer.
pub struct OrganizerAndDedup;

impl OrganizerAndDedup {
    /// Group exact SHA-256 duplicates for `caller_uid` (requires >= 2 files with identical hash).
    pub fn find_exact_duplicates(
        index: &LocalIndex,
        caller_uid: u32,
    ) -> Result<Vec<DuplicateGroup>, SmartError> {
        if caller_uid != index.owner_uid() {
            return Err(SmartError::CrossUserDenied);
        }
        let mut by_hash: BTreeMap<[u8; 32], (u64, Vec<String>)> = BTreeMap::new();
        for doc in index.docs_iter() {
            let entry = by_hash.entry(doc.sha256).or_insert_with(|| (doc.size_bytes, Vec::new()));
            entry.1.push(doc.path.clone());
        }
        let mut groups = Vec::new();
        for (sha256, (size_bytes, mut paths)) in by_hash {
            if paths.len() >= 2 {
                paths.sort();
                groups.push(DuplicateGroup { sha256, size_bytes, paths });
            }
        }
        Ok(groups)
    }

    /// Propose non-identical similar files by local embedding score; never allows auto-delete.
    pub fn find_similar_suggestions(
        index: &LocalIndex,
        caller_uid: u32,
        min_score_permille: u16,
    ) -> Result<Vec<SimilaritySuggestion>, SmartError> {
        if caller_uid != index.owner_uid() {
            return Err(SmartError::CrossUserDenied);
        }
        let docs: Vec<&IndexRecord> = index
            .docs_iter()
            .filter(|d| d.local_embedding.is_some())
            .collect();
        let mut out = Vec::new();
        for i in 0..docs.len() {
            let Some(ea) = docs[i].local_embedding else { continue };
            for j in (i + 1)..docs.len() {
                if docs[i].sha256 == docs[j].sha256 {
                    continue;
                }
                let Some(eb) = docs[j].local_embedding else { continue };
                let score = cosine_similarity_permille(&ea, &eb);
                if score >= min_score_permille {
                    out.push(SimilaritySuggestion {
                        path_a: docs[i].path.clone(),
                        path_b: docs[j].path.clone(),
                        score_permille: score,
                        auto_delete_allowed: false,
                    });
                }
            }
        }
        Ok(out)
    }

    /// Build a dry-run organization plan grouping files under `target_root/<file_type>/<name>`.
    pub fn propose_by_type(
        plan_id: u64,
        index: &LocalIndex,
        caller_uid: u32,
        target_root: &str,
    ) -> Result<OrganizePlan, SmartError> {
        if caller_uid != index.owner_uid() {
            return Err(SmartError::CrossUserDenied);
        }
        let root = target_root.trim_end_matches('/');
        let mut dirs: Vec<String> = Vec::new();
        let mut actions = Vec::new();
        for doc in index.docs_iter() {
            let dir = alloc::format!("{}/{}", root, doc.file_type.to_ascii_lowercase());
            if !dirs.iter().any(|d| d == &dir) {
                dirs.push(dir.clone());
                actions.push(OrganizeAction::CreateDir { path: dir.clone() });
            }
            let file_name = doc.path.rsplit('/').next().unwrap_or(&doc.path);
            let to = alloc::format!("{}/{}", dir, file_name);
            if to != doc.path {
                actions.push(OrganizeAction::Move { from: doc.path.clone(), to });
            }
        }
        Ok(OrganizePlan { plan_id, actions, approved: false, executed: false })
    }

    /// Execute a dry-run plan ONLY after explicit user approval (`plan.approved == true`).
    pub fn execute_approved(plan: &mut OrganizePlan) -> Result<Vec<OrganizeAction>, SmartError> {
        if !plan.approved {
            return Err(SmartError::ApprovalRequired);
        }
        if plan.executed {
            return Err(SmartError::AlreadyExecuted);
        }
        plan.executed = true;
        Ok(plan.actions.clone())
    }

    /// Produce reversible undo moves for an executed organization plan.
    pub fn undo_moves(plan: &OrganizePlan) -> Vec<OrganizeAction> {
        if !plan.executed {
            return Vec::new();
        }
        plan.actions
            .iter()
            .rev()
            .filter_map(|a| match a {
                OrganizeAction::Move { from, to } => Some(OrganizeAction::Move {
                    from: to.clone(),
                    to: from.clone(),
                }),
                OrganizeAction::CreateDir { .. } => None,
            })
            .collect()
    }
}

/// Live virtual Smart Folder definition (`HKUX-07-04`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmartFolder {
    pub id: u64,
    pub name: String,
    pub filter: SearchFilter,
    pub exclude_hidden: bool,
}

/// Materialized virtual view item; unmounted targets are explicitly labeled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmartFolderItem {
    pub doc_id: u64,
    pub path: String,
    pub mounted: bool,
    pub display_label: String,
    pub provenance: MatchProvenance,
}

/// Store of virtual smart folders. Deleting a virtual view NEVER deletes source files.
#[derive(Clone, Debug, Default)]
pub struct SmartFolderStore {
    next_id: u64,
    views: BTreeMap<u64, SmartFolder>,
}

impl SmartFolderStore {
    pub fn new() -> Self {
        Self { next_id: 1, views: BTreeMap::new() }
    }

    pub fn create(&mut self, name: &str, filter: SearchFilter, exclude_hidden: bool) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        self.views.insert(id, SmartFolder { id, name: name.to_string(), filter, exclude_hidden });
        id
    }

    /// Delete ONLY the virtual Smart Folder definition; source files remain untouched.
    pub fn delete_view(&mut self, id: u64) -> bool {
        self.views.remove(&id).is_some()
    }

    pub fn list(&self) -> Vec<&SmartFolder> {
        self.views.values().collect()
    }

    pub fn update(&mut self, id: u64, name: &str, filter: SearchFilter, exclude_hidden: bool) -> bool {
        let Some(v) = self.views.get_mut(&id) else { return false };
        v.name = name.to_string();
        v.filter = filter;
        v.exclude_hidden = exclude_hidden;
        true
    }

    pub fn evaluate<F>(
        &self,
        id: u64,
        index: &mut LocalIndex,
        caller_uid: u32,
        can_read: F,
    ) -> Result<Vec<SmartFolderItem>, SmartError>
    where
        F: FnMut(u64, &str) -> bool,
    {
        let view = self.views.get(&id).ok_or(SmartError::NotFound)?;
        let hits = index.hybrid_search(caller_uid, &view.filter, can_read)?;
        let mut items = Vec::new();
        for hit in hits {
            let fname = hit.path.rsplit('/').next().unwrap_or(&hit.path);
            if view.exclude_hidden && fname.starts_with('.') {
                continue;
            }
            let display_label = if hit.mounted {
                fname.to_string()
            } else {
                alloc::format!("{} [unmounted]", fname)
            };
            items.push(SmartFolderItem {
                doc_id: hit.doc_id,
                path: hit.path,
                mounted: hit.mounted,
                display_label,
                provenance: hit.provenance,
            });
        }
        Ok(items)
    }
}

/// Relationship classification distinguishing explicit links from inferred edges (`HKUX-07-05`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RelationKind {
    ExplicitLink,
    VersionOf,
    SameProject,
    InferredSemantic,
}

/// Directed edge in the bounded file relationship graph with explicit provenance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEdge {
    pub from_doc: u64,
    pub to_doc: u64,
    pub kind: RelationKind,
    pub inferred: bool,
    pub evidence: String,
}

/// Bounded file relationship graph supporting permission-revocation pruning (`HKUX-07-05`).
#[derive(Clone, Debug, Default)]
pub struct FileGraph {
    edges: Vec<FileEdge>,
}

impl FileGraph {
    pub fn new() -> Self {
        Self { edges: Vec::new() }
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    pub fn edges(&self) -> &[FileEdge] {
        &self.edges
    }

    pub fn clear(&mut self) {
        self.edges.clear();
    }

    pub fn add_edge(&mut self, edge: FileEdge) -> Result<(), SmartError> {
        if self.edges.len() >= MAX_GRAPH_EDGES {
            return Err(SmartError::BudgetExceeded);
        }
        if !self
            .edges
            .iter()
            .any(|e| e.from_doc == edge.from_doc && e.to_doc == edge.to_doc && e.kind == edge.kind)
        {
            self.edges.push(edge);
        }
        Ok(())
    }

    pub fn remove_edge(&mut self, from_doc: u64, to_doc: u64, kind: RelationKind) -> bool {
        let before = self.edges.len();
        self.edges
            .retain(|e| !(e.from_doc == from_doc && e.to_doc == to_doc && e.kind == kind));
        self.edges.len() != before
    }

    /// Remove all edges touching a deleted or permission-revoked document.
    pub fn prune_doc(&mut self, doc_id: u64) -> usize {
        let before = self.edges.len();
        self.edges
            .retain(|e| e.from_doc != doc_id && e.to_doc != doc_id);
        before.saturating_sub(self.edges.len())
    }

    /// Query outgoing/incoming neighbors while pruning any edge whose endpoint lost permission.
    pub fn neighbors_checked<F>(&mut self, doc_id: u64, mut can_read: F) -> Vec<FileEdge>
    where
        F: FnMut(u64) -> bool,
    {
        if !can_read(doc_id) {
            self.prune_doc(doc_id);
            return Vec::new();
        }
        let mut denied = Vec::new();
        let mut result = Vec::new();
        for edge in &self.edges {
            if edge.from_doc == doc_id || edge.to_doc == doc_id {
                let other = if edge.from_doc == doc_id { edge.to_doc } else { edge.from_doc };
                if can_read(other) {
                    result.push(edge.clone());
                } else {
                    denied.push(other);
                }
            }
        }
        for d in denied {
            self.prune_doc(d);
        }
        result
    }
}

/// Stored immutable snapshot of a tracked file version (`HKUX-07-06`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileVersion {
    pub version_id: u64,
    pub path: String,
    pub created_secs: u64,
    pub size_bytes: u64,
    pub sha256: [u8; 32],
    pub content: Vec<u8>,
}

/// Comparison summary between two tracked file versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionDiff {
    pub from_version: u64,
    pub to_version: u64,
    pub identical_hash: bool,
    pub size_delta: i64,
}

/// Opt-in File Time Machine version store (`HKUX-07-06`).
/// Honestly reports `UntrackedNoHistory` for files that were never opted in.
#[derive(Clone, Debug, Default)]
pub struct FileVersionTimeline {
    next_version_id: u64,
    tracked: BTreeMap<String, Vec<FileVersion>>,
}

impl FileVersionTimeline {
    pub fn new() -> Self {
        Self { next_version_id: 1, tracked: BTreeMap::new() }
    }

    pub fn enable_tracking(&mut self, path: &str) {
        self.tracked.entry(path.to_string()).or_default();
    }

    pub fn is_tracked(&self, path: &str) -> bool {
        self.tracked.contains_key(path)
    }

    pub fn tracked_paths(&self) -> Vec<&str> {
        self.tracked.keys().map(String::as_str).collect()
    }

    pub fn record_version(
        &mut self,
        path: &str,
        created_secs: u64,
        sha256: [u8; 32],
        content: Vec<u8>,
    ) -> Result<u64, SmartError> {
        let list = self.tracked.get_mut(path).ok_or(SmartError::UntrackedNoHistory)?;
        let vid = self.next_version_id.max(1);
        self.next_version_id = vid.saturating_add(1);
        let size_bytes = content.len() as u64;
        list.push(FileVersion {
            version_id: vid,
            path: path.to_string(),
            created_secs,
            size_bytes,
            sha256,
            content,
        });
        if list.len() > MAX_VERSIONS_PER_FILE {
            let excess = list.len() - MAX_VERSIONS_PER_FILE;
            list.drain(0..excess);
        }
        Ok(vid)
    }

    pub fn list_versions(&self, path: &str) -> Result<&[FileVersion], SmartError> {
        self.tracked
            .get(path)
            .map(Vec::as_slice)
            .ok_or(SmartError::UntrackedNoHistory)
    }

    pub fn compare(&self, path: &str, v1: u64, v2: u64) -> Result<VersionDiff, SmartError> {
        let list = self.list_versions(path)?;
        let a = list.iter().find(|v| v.version_id == v1).ok_or(SmartError::NotFound)?;
        let b = list.iter().find(|v| v.version_id == v2).ok_or(SmartError::NotFound)?;
        Ok(VersionDiff {
            from_version: v1,
            to_version: v2,
            identical_hash: a.sha256 == b.sha256,
            size_delta: (b.size_bytes as i64).saturating_sub(a.size_bytes as i64),
        })
    }

    /// Restore a tracked version to a new alternate path (non-destructive).
    pub fn restore_as(&self, path: &str, version_id: u64, new_path: &str) -> Result<(String, Vec<u8>), SmartError> {
        let list = self.list_versions(path)?;
        let v = list.iter().find(|v| v.version_id == version_id).ok_or(SmartError::NotFound)?;
        Ok((new_path.to_string(), v.content.clone()))
    }

    /// Restore a tracked version in place, recording a new lineage checkpoint first.
    pub fn restore_in_place(
        &mut self,
        path: &str,
        version_id: u64,
        now_secs: u64,
    ) -> Result<(u64, Vec<u8>), SmartError> {
        let (sha, content) = {
            let list = self.list_versions(path)?;
            let v = list.iter().find(|v| v.version_id == version_id).ok_or(SmartError::NotFound)?;
            (v.sha256, v.content.clone())
        };
        let new_vid = self.record_version(path, now_secs, sha, content.clone())?;
        Ok((new_vid, content))
    }
}

/// Single searchable entry in universal clipboard history (`HKUX-07-07`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryItem {
    pub id: u64,
    pub owner_uid: u32,
    pub format: CanonicalFormat,
    pub abi: WindowAbi,
    pub payload: Vec<u8>,
    pub pinned: bool,
    pub created_ms: u64,
    pub ttl_ms: u64,
}

/// Universal searchable clipboard history with pin/delete, TTL/size caps, sensitive exclusion,
/// and strict user-switch purge (`HKUX-07-07`).
#[derive(Clone, Debug)]
pub struct ClipboardHistory {
    active_uid: u32,
    max_item_bytes: usize,
    default_ttl_ms: u64,
    next_id: u64,
    items: Vec<HistoryItem>,
}

impl ClipboardHistory {
    pub fn new(active_uid: u32, max_item_bytes: usize, default_ttl_ms: u64) -> Self {
        Self {
            active_uid,
            max_item_bytes,
            default_ttl_ms,
            next_id: 1,
            items: Vec::new(),
        }
    }

    pub fn active_uid(&self) -> u32 {
        self.active_uid
    }

    /// Record a clipboard item; strictly rejects sensitive/password entries and oversized blobs.
    pub fn record(
        &mut self,
        uid: u32,
        format: CanonicalFormat,
        abi: WindowAbi,
        payload: &[u8],
        sensitive: bool,
        now_ms: u64,
    ) -> Result<u64, SmartError> {
        if uid != self.active_uid {
            return Err(SmartError::CrossUserDenied);
        }
        if sensitive {
            return Err(SmartError::SensitiveExcluded);
        }
        if payload.len() > self.max_item_bytes {
            return Err(SmartError::PayloadTooLarge);
        }
        self.prune_expired(now_ms);
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.items.push(HistoryItem {
            id,
            owner_uid: uid,
            format,
            abi,
            payload: payload.to_vec(),
            pinned: false,
            created_ms: now_ms,
            ttl_ms: self.default_ttl_ms,
        });
        while self.items.len() > MAX_SMART_CLIPBOARD_HISTORY {
            if let Some(pos) = self.items.iter().position(|it| !it.pinned) {
                self.items.remove(pos);
            } else {
                self.items.remove(0);
            }
        }
        Ok(id)
    }

    pub fn pin(&mut self, uid: u32, id: u64, pinned: bool) -> Result<(), SmartError> {
        if uid != self.active_uid {
            return Err(SmartError::CrossUserDenied);
        }
        let item = self.items.iter_mut().find(|i| i.id == id).ok_or(SmartError::NotFound)?;
        item.pinned = pinned;
        Ok(())
    }

    pub fn delete(&mut self, uid: u32, id: u64) -> Result<(), SmartError> {
        if uid != self.active_uid {
            return Err(SmartError::CrossUserDenied);
        }
        let pos = self.items.iter().position(|i| i.id == id).ok_or(SmartError::NotFound)?;
        self.items.remove(pos);
        Ok(())
    }

    pub fn clear(&mut self, uid: u32, keep_pinned: bool) -> Result<usize, SmartError> {
        if uid != self.active_uid {
            return Err(SmartError::CrossUserDenied);
        }
        let before = self.items.len();
        if keep_pinned {
            self.items.retain(|it| it.pinned);
        } else {
            self.items.clear();
        }
        Ok(before.saturating_sub(self.items.len()))
    }

    /// Search clipboard history for `uid`, purging expired non-pinned items first.
    pub fn search(&mut self, uid: u32, query: &str, now_ms: u64) -> Result<Vec<HistoryItem>, SmartError> {
        if uid != self.active_uid {
            return Err(SmartError::CrossUserDenied);
        }
        self.prune_expired(now_ms);
        let q = query.trim();
        let mut out: Vec<HistoryItem> = self
            .items
            .iter()
            .filter(|it| {
                if q.is_empty() {
                    return true;
                }
                core::str::from_utf8(&it.payload).map_or(false, |s| contains_ci(s, q))
            })
            .cloned()
            .collect();
        out.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.created_ms.cmp(&a.created_ms)));
        Ok(out)
    }

    /// Purge previous user's clipboard history completely on user switch (`HKUX-07-07`).
    pub fn on_user_switch(&mut self, next_uid: u32) -> usize {
        if next_uid == self.active_uid {
            return 0;
        }
        let cleared = self.items.len();
        self.items.clear();
        self.active_uid = next_uid;
        cleared
    }

    fn prune_expired(&mut self, now_ms: u64) {
        self.items.retain(|it| {
            it.pinned || it.ttl_ms == 0 || now_ms.saturating_sub(it.created_ms) < it.ttl_ms
        });
    }
}

/// Explicit semantic window-grouping rule (`HKUX-07-08`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticGroupRule {
    pub name: String,
    pub app_id_prefixes: Vec<String>,
    pub title_keywords: Vec<String>,
}

/// Proposed semantic window group requiring explicit user acceptance (with undo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedWindowGroup {
    pub name: String,
    pub handles: Vec<WindowHandle>,
    pub provenance: MatchProvenance,
}

/// Intelligent semantic window grouping from explicit rules/permitted metadata (`HKUX-07-08`).
pub struct SemanticWorkspace;

impl SemanticWorkspace {
    pub fn propose_groups(
        registry: &WindowRegistry,
        session: SessionId,
        rules: &[SemanticGroupRule],
    ) -> Vec<ProposedWindowGroup> {
        let taskbar = registry.project_taskbar(session, &[]);
        let mut out = Vec::new();
        for rule in rules {
            let mut matched = Vec::new();
            for group in &taskbar {
                for item in &group.windows {
                    let app_ok = rule
                        .app_id_prefixes
                        .iter()
                        .any(|p| group.app_id.starts_with(&p.to_ascii_lowercase()));
                    let title_ok = rule
                        .title_keywords
                        .iter()
                        .any(|k| contains_ci(&item.title, k));
                    if (app_ok || title_ok) && !matched.contains(&item.handle) {
                        matched.push(item.handle);
                    }
                }
            }
            if !matched.is_empty() {
                out.push(ProposedWindowGroup {
                    name: rule.name.clone(),
                    handles: matched,
                    provenance: MatchProvenance::ExactFilename,
                });
            }
        }
        out
    }
}

/// Open-window recall result with provenance and stable handle (`HKUX-07-09`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowRecallHit {
    pub handle: WindowHandle,
    pub title: String,
    pub app_id: String,
    pub abi: WindowAbi,
    pub workspace_id: WorkspaceId,
    pub provenance: MatchProvenance,
    pub evidence: String,
}

/// Permitted open-window recall engine (no unrestricted background screen scraping).
pub struct WindowRecall;

impl WindowRecall {
    /// Search live non-hidden windows in `session` by title/app_id and explicitly permitted
    /// per-window metadata only; protected/hidden/stale windows are excluded.
    pub fn search(
        registry: &WindowRegistry,
        session: SessionId,
        query: &str,
        permitted_metadata: &BTreeMap<WindowHandle, String>,
        protected_windows: &[WindowHandle],
    ) -> Vec<WindowRecallHit> {
        let q = query.trim();
        let switcher = crate::wm_registry::SwitcherModel::build(registry, session, None, "");
        let mut hits = Vec::new();
        for entry in switcher.entries {
            if entry.state == WindowState::Hidden || protected_windows.contains(&entry.handle) {
                continue;
            }
            if q.is_empty() || contains_ci(&entry.title, q) || contains_ci(&entry.app_id, q) {
                hits.push(WindowRecallHit {
                    handle: entry.handle,
                    title: entry.title.clone(),
                    app_id: entry.app_id.clone(),
                    abi: entry.abi,
                    workspace_id: entry.workspace_id,
                    provenance: MatchProvenance::ExactFilename,
                    evidence: entry.title,
                });
            } else if let Some(meta) = permitted_metadata.get(&entry.handle) {
                if contains_ci(meta, q) {
                    hits.push(WindowRecallHit {
                        handle: entry.handle,
                        title: entry.title,
                        app_id: entry.app_id,
                        abi: entry.abi,
                        workspace_id: entry.workspace_id,
                        provenance: MatchProvenance::ExactContent,
                        evidence: meta.clone(),
                    });
                }
            }
        }
        hits
    }
}

/// Explicit versioned descriptor for a window inside a Desktop Time Machine checkpoint (`HKUX-07-10`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointWindowDesc {
    pub app_id: String,
    pub abi: WindowAbi,
    pub title: String,
    pub workspace_id: WorkspaceId,
    pub display_id: DisplayId,
    pub frame_rect: LogicalRect,
    pub document_ref: Option<String>,
    pub supports_session_restore: bool,
}

/// Versioned desktop/workspace checkpoint snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopCheckpoint {
    pub checkpoint_id: u64,
    pub owner_session: SessionId,
    pub label: String,
    pub created_secs: u64,
    pub windows: Vec<CheckpointWindowDesc>,
}

/// Preview/restore plan mapped safely onto current monitor topology with honest limitations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointRestorePlan {
    pub checkpoint_id: u64,
    pub mapped_windows: Vec<(CheckpointWindowDesc, DisplayId, LogicalRect)>,
    pub missing_documents: Vec<String>,
    pub unsupported_memory_notes: Vec<String>,
}

/// Desktop Time Machine managing explicit desktop/workspace checkpoints (`HKUX-07-10`).
/// Never claims arbitrary foreign process-memory restoration.
#[derive(Clone, Debug, Default)]
pub struct DesktopTimeMachine {
    next_id: u64,
    checkpoints: Vec<DesktopCheckpoint>,
}

impl DesktopTimeMachine {
    pub fn new() -> Self {
        Self { next_id: 1, checkpoints: Vec::new() }
    }

    pub fn checkpoints(&self) -> &[DesktopCheckpoint] {
        &self.checkpoints
    }

    pub fn capture_checkpoint(
        &mut self,
        registry: &WindowRegistry,
        session: SessionId,
        label: &str,
        now_secs: u64,
        doc_refs: &BTreeMap<WindowHandle, String>,
    ) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        let switcher = crate::wm_registry::SwitcherModel::build(registry, session, None, "");
        let mut windows = Vec::new();
        for entry in switcher.entries {
            if let Some(rec) = registry.get(entry.handle) {
                windows.push(CheckpointWindowDesc {
                    app_id: rec.app_id.clone(),
                    abi: rec.abi,
                    title: rec.title.clone(),
                    workspace_id: rec.workspace_id,
                    display_id: rec.display_id,
                    frame_rect: rec.frame_rect,
                    document_ref: doc_refs.get(&rec.handle).cloned(),
                    supports_session_restore: rec.caps.restore_session,
                });
            }
        }
        self.checkpoints.push(DesktopCheckpoint {
            checkpoint_id: id,
            owner_session: session,
            label: label.to_string(),
            created_secs: now_secs,
            windows,
        });
        if self.checkpoints.len() > MAX_CHECKPOINTS {
            let excess = self.checkpoints.len() - MAX_CHECKPOINTS;
            self.checkpoints.drain(0..excess);
        }
        id
    }

    /// Build a non-destructive restore preview mapped onto `current_displays`, enforcing
    /// session ownership and reporting missing documents & unsupported foreign process memory.
    pub fn plan_restore<F>(
        &self,
        checkpoint_id: u64,
        caller_session: SessionId,
        current_displays: &[DisplayWorkArea],
        mut doc_exists: F,
    ) -> Result<CheckpointRestorePlan, SmartError>
    where
        F: FnMut(&str) -> bool,
    {
        let cp = self
            .checkpoints
            .iter()
            .find(|c| c.checkpoint_id == checkpoint_id)
            .ok_or(SmartError::NotFound)?;
        if cp.owner_session != caller_session {
            return Err(SmartError::CrossUserDenied);
        }
        let fallback = current_displays
            .iter()
            .copied()
            .find(|d| d.primary)
            .or_else(|| current_displays.first().copied())
            .ok_or(SmartError::NotFound)?;

        let mut mapped_windows = Vec::new();
        let mut missing_documents = Vec::new();
        let mut unsupported_memory_notes = Vec::new();

        for desc in &cp.windows {
            if let Some(ref doc) = desc.document_ref {
                if !doc_exists(doc) {
                    missing_documents.push(doc.clone());
                }
            }
            if !desc.supports_session_restore {
                unsupported_memory_notes.push(alloc::format!(
                    "{} ({:?}): launches fresh; unsaved process memory is not restored",
                    desc.app_id, desc.abi
                ));
            }
            let target = current_displays
                .iter()
                .copied()
                .find(|d| d.id == desc.display_id)
                .unwrap_or(fallback);
            let wa = target.work_area;
            let w = desc.frame_rect.width.min(wa.width.max(1)).max(1);
            let h = desc.frame_rect.height.min(wa.height.max(1)).max(1);
            let max_x = wa.x.saturating_add((wa.width as i32).saturating_sub(w as i32).max(0));
            let max_y = wa.y.saturating_add((wa.height as i32).saturating_sub(h as i32).max(0));
            let mapped_rect = LogicalRect::new(desc.frame_rect.x.clamp(wa.x, max_x), desc.frame_rect.y.clamp(wa.y, max_y), w, h);
            mapped_windows.push((desc.clone(), target.id, mapped_rect));
        }
        Ok(CheckpointRestorePlan {
            checkpoint_id,
            mapped_windows,
            missing_documents,
            unsupported_memory_notes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wm_registry::{
        BridgeRef, IconId, ModalScope, SizeConstraints, WindowCaps, WindowCreateSpec,
    };
    use alloc::vec;

    fn sample_doc(id: u64, uid: u32, path: &str, ft: &str, sha_tag: u8, text: &str, emb: Option<[i16; 8]>) -> IndexRecord {
        IndexRecord {
            doc_id: id,
            owner_uid: uid,
            path: path.to_string(),
            file_type: ft.to_string(),
            modified_secs: 1000 + id * 10,
            size_bytes: 512,
            sha256: [sha_tag; 32],
            mounted: true,
            text_excerpt: text.to_string(),
            local_embedding: emb,
        }
    }

    #[test]
    fn local_index_exclusions_pause_budget_permission_revocation_and_hybrid_provenance() {
        let mut idx = LocalIndex::new(1000, IndexBudget { max_docs: 4, max_bytes: 4096 });
        idx.add_exclusion("/home/alice/.secrets");
        // Excluded content is never ingested.
        assert_eq!(
            idx.ingest(sample_doc(1, 1000, "/home/alice/.secrets/key.txt", "txt", 1, "secret", None)),
            Err(SmartError::ExcludedPath)
        );
        // Cross-user ingest rejected.
        assert_eq!(
            idx.ingest(sample_doc(2, 1001, "/home/bob/a.txt", "txt", 2, "hi", None)),
            Err(SmartError::CrossUserDenied)
        );
        // Ingest lexical + semantic docs.
        idx.ingest(sample_doc(
            10, 1000, "/home/alice/budget_2026.pdf", "pdf", 10, "Annual financial summary", Some([10, 2, 0, 0, 0, 0, 0, 0]),
        )).unwrap();
        idx.ingest(sample_doc(
            11, 1000, "/home/alice/notes.md", "md", 11, "Vacation itinerary", Some([9, 3, 0, 0, 0, 0, 0, 0]),
        )).unwrap();
        idx.ingest(sample_doc(
            12, 1000, "/home/alice/revoked.txt", "txt", 12, "financial ledger", None,
        )).unwrap();

        // Pause prevents background ingestion.
        idx.pause();
        assert_eq!(
            idx.ingest(sample_doc(13, 1000, "/home/alice/new.txt", "txt", 13, "x", None)),
            Err(SmartError::IndexPaused)
        );
        idx.resume();

        // Hybrid query: doc 10 matches ExactContent, doc 11 matches InferredSemantic, doc 12 permission revoked -> pruned!
        let filter = SearchFilter {
            query: "financial".to_string(),
            semantic_query: Some([10, 2, 0, 0, 0, 0, 0, 0]),
            min_semantic_permille: 800,
            ..Default::default()
        };
        let hits = idx.hybrid_search(1000, &filter, |id, _| id != 12).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].doc_id, 10);
        assert_eq!(hits[0].provenance, MatchProvenance::ExactContent);
        assert_eq!(hits[1].doc_id, 11);
        assert_eq!(hits[1].provenance, MatchProvenance::InferredSemantic);
        // Revoked doc 12 was pruned from index!
        assert_eq!(idx.doc_count(), 2);
    }

    #[test]
    fn dedup_similarity_approval_gated_organize_smart_folders_and_graph() {
        let mut idx = LocalIndex::new(1000, IndexBudget::default());
        idx.ingest(sample_doc(1, 1000, "/home/a/invoice1.pdf", "pdf", 0xAA, "inv", Some([10, 0, 0, 0, 0, 0, 0, 0]))).unwrap();
        idx.ingest(sample_doc(2, 1000, "/home/a/copy_invoice1.pdf", "pdf", 0xAA, "inv", Some([10, 0, 0, 0, 0, 0, 0, 0]))).unwrap();
        let mut unmounted = sample_doc(3, 1000, "/mnt/usb/invoice2.pdf", "pdf", 0xBB, "similar", Some([9, 1, 0, 0, 0, 0, 0, 0]));
        unmounted.mounted = false;
        idx.ingest(unmounted).unwrap();

        let dups = OrganizerAndDedup::find_exact_duplicates(&idx, 1000).unwrap();
        assert_eq!(dups.len(), 1);
        assert_eq!(dups[0].paths.len(), 2);

        let sims = OrganizerAndDedup::find_similar_suggestions(&idx, 1000, 900).unwrap();
        assert!(!sims.is_empty());
        assert!(sims.iter().all(|s| !s.auto_delete_allowed));

        let mut plan = OrganizerAndDedup::propose_by_type(1, &idx, 1000, "/home/a/sorted").unwrap();
        assert_eq!(OrganizerAndDedup::execute_approved(&mut plan), Err(SmartError::ApprovalRequired));
        plan.approved = true;
        let ran = OrganizerAndDedup::execute_approved(&mut plan).unwrap();
        assert!(!ran.is_empty());
        assert!(!OrganizerAndDedup::undo_moves(&plan).is_empty());

        // Smart Folder: unmounted labeled, deleting view preserves real docs in index!
        let mut sf = SmartFolderStore::new();
        let vid = sf.create("All PDFs", SearchFilter { file_type: Some("pdf".to_string()), ..Default::default() }, true);
        let items = sf.evaluate(vid, &mut idx, 1000, |_, _| true).unwrap();
        assert_eq!(items.len(), 3);
        assert!(items.iter().any(|i| !i.mounted && i.display_label.contains("[unmounted]")));
        assert!(sf.delete_view(vid));
        assert_eq!(idx.doc_count(), 3);

        // FileGraph: explicit vs inferred labels + permission-revocation pruning!
        let mut g = FileGraph::new();
        g.add_edge(FileEdge { from_doc: 1, to_doc: 3, kind: RelationKind::InferredSemantic, inferred: true, evidence: "sim=995".to_string() }).unwrap();
        g.add_edge(FileEdge { from_doc: 1, to_doc: 2, kind: RelationKind::ExplicitLink, inferred: false, evidence: "user".to_string() }).unwrap();
        let n = g.neighbors_checked(1, |id| id != 3);
        assert_eq!(n.len(), 1);
        assert!(!n[0].inferred);
        assert_eq!(g.edge_count(), 1);
    }

    #[test]
    fn version_timeline_and_universal_clipboard_history() {
        let mut tl = FileVersionTimeline::new();
        assert_eq!(tl.list_versions("/home/a/untracked.txt"), Err(SmartError::UntrackedNoHistory));
        tl.enable_tracking("/home/a/doc.txt");
        let v1 = tl.record_version("/home/a/doc.txt", 100, [1u8; 32], b"v1".to_vec()).unwrap();
        let v2 = tl.record_version("/home/a/doc.txt", 200, [2u8; 32], b"v2-longer".to_vec()).unwrap();
        let diff = tl.compare("/home/a/doc.txt", v1, v2).unwrap();
        assert!(!diff.identical_hash);
        assert_eq!(diff.size_delta, 7);
        let (alt_path, alt_bytes) = tl.restore_as("/home/a/doc.txt", v1, "/home/a/doc.v1.txt").unwrap();
        assert_eq!(alt_path, "/home/a/doc.v1.txt");
        assert_eq!(alt_bytes, b"v1");
        let (v3, in_place) = tl.restore_in_place("/home/a/doc.txt", v1, 300).unwrap();
        assert!(v3 > v2);
        assert_eq!(in_place, b"v1");

        // ClipboardHistory: pin/delete, TTL, sensitive exclusion, user-switch purge!
        let mut ch = ClipboardHistory::new(1000, 128, 5000);
        assert_eq!(
            ch.record(1000, CanonicalFormat::Utf8Text, WindowAbi::Native, b"pw", true, 100),
            Err(SmartError::SensitiveExcluded)
        );
        let id1 = ch.record(1000, CanonicalFormat::Utf8Text, WindowAbi::Pe32Plus, b"pinned snippet", false, 100).unwrap();
        let _id2 = ch.record(1000, CanonicalFormat::Utf8Text, WindowAbi::Elf64, b"ephemeral snippet", false, 200).unwrap();
        ch.pin(1000, id1, true).unwrap();
        // At t=6000, ephemeral expired while pinned survives!
        let hits = ch.search(1000, "snippet", 6000).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, id1);
        // User switch purges previous user's history completely!
        assert_eq!(ch.on_user_switch(1001), 1);
        assert!(ch.search(1001, "", 6010).unwrap().is_empty());
        assert_eq!(ch.search(1000, "", 6010), Err(SmartError::CrossUserDenied));
    }

    #[test]
    fn semantic_workspace_window_recall_and_desktop_time_machine() {
        let mut reg = WindowRegistry::new();
        let mk = |pid: u32, app: &str, abi: WindowAbi, title: &str, disp: u32, rect: LogicalRect, restore: bool| WindowCreateSpec {
            owner_session: SessionId(1),
            pid,
            tid: pid * 10,
            app_id: app.to_string(),
            abi,
            bridge_ref: BridgeRef(pid as u64),
            title: title.to_string(),
            icon_id: IconId(pid),
            client_rect: rect,
            frame_rect: rect,
            constraints: SizeConstraints::default(),
            display_id: DisplayId(disp),
            workspace_id: WorkspaceId(0),
            state: WindowState::Visible,
            parent: None,
            owner: None,
            modal_scope: ModalScope::None,
            caps: WindowCaps { restore_session: restore, ..WindowCaps::standard() },
            transient: false,
            splash: false,
            topmost: false,
        };
        let w_nat = reg.register_window(mk(10, "org.hkos.code", WindowAbi::Native, "HKOS Kernel", 1, LogicalRect::new(20, 20, 800, 600), true)).unwrap();
        let w_pe = reg.register_window(mk(20, "win.cad.app", WindowAbi::Pe32Plus, "Bridge Spec", 2, LogicalRect::new(2000, 50, 700, 500), false)).unwrap();
        let w_prot = reg.register_window(mk(30, "org.vault.pass", WindowAbi::Elf64, "Vault Secrets", 1, LogicalRect::new(50, 50, 400, 300), false)).unwrap();

        let rules = vec![SemanticGroupRule {
            name: "Dev".to_string(),
            app_id_prefixes: vec!["org.hkos.".to_string()],
            title_keywords: vec!["bridge".to_string()],
        }];
        let groups = SemanticWorkspace::propose_groups(&reg, SessionId(1), &rules);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].handles.len(), 2);

        // WindowRecall finds permitted metadata & excludes protected window!
        let mut meta = BTreeMap::new();
        meta.insert(w_pe, "blueprint-rev4".to_string());
        let r1 = WindowRecall::search(&reg, SessionId(1), "blueprint", &meta, &[w_prot]);
        assert_eq!(r1.len(), 1);
        assert_eq!(r1[0].handle, w_pe);
        assert_eq!(r1[0].provenance, MatchProvenance::ExactContent);
        assert!(WindowRecall::search(&reg, SessionId(1), "Vault", &meta, &[w_prot]).is_empty());

        // Desktop Time Machine: maps Display 2 window onto Display 1, reports missing docs & foreign process memory note.
        let mut dtm = DesktopTimeMachine::new();
        let mut docs = BTreeMap::new();
        docs.insert(w_nat, "/home/alice/kernel.rs".to_string());
        docs.insert(w_pe, "/home/alice/missing.dwg".to_string());
        let cp = dtm.capture_checkpoint(&reg, SessionId(1), "Pre-reboot", 5000, &docs);

        let disp1 = DisplayWorkArea {
            id: DisplayId(1),
            bounds: LogicalRect::new(0, 0, 1280, 800),
            work_area: LogicalRect::new(0, 0, 1280, 760),
            scale_pct: 100,
            primary: true,
        };
        assert_eq!(dtm.plan_restore(cp, SessionId(2), &[disp1], |_| true), Err(SmartError::CrossUserDenied));
        let plan = dtm.plan_restore(cp, SessionId(1), &[disp1], |p| p == "/home/alice/kernel.rs").unwrap();
        assert_eq!(plan.missing_documents, vec!["/home/alice/missing.dwg".to_string()]);
        assert_eq!(plan.unsupported_memory_notes.len(), 2); // w_pe and w_prot have restore_session=false
        for (_, mapped_disp, mapped_rect) in &plan.mapped_windows {
            assert_eq!(*mapped_disp, DisplayId(1));
            assert!(disp1.work_area.contains(mapped_rect.x, mapped_rect.y));
        }
    }

    #[test]
    fn hkux_07_ui_support_helpers_exclusions_rules_graph_clip_and_checkpoints() {
        let mut idx = LocalIndex::new(1000, IndexBudget::default());
        idx.add_exclusion("/home/.hkos");
        idx.add_exclusion("/tmp");
        assert_eq!(idx.exclusions().len(), 2);
        assert!(idx.remove_exclusion("/tmp"));
        assert!(!idx.remove_exclusion("/tmp"));
        assert_eq!(idx.exclusions(), &["/home/.hkos".to_string()]);

        let mut store = SmartFolderStore::new();
        let id = store.create("Docs", SearchFilter { file_type: Some("txt".to_string()), ..SearchFilter::default() }, true);
        assert_eq!(store.list().len(), 1);
        assert!(store.update(id, "Markdown", SearchFilter { file_type: Some("md".to_string()), ..SearchFilter::default() }, true));
        assert_eq!(store.list()[0].name, "Markdown");
        assert!(store.delete_view(id));
        assert!(store.list().is_empty());

        let mut g = FileGraph::new();
        g.add_edge(FileEdge { from_doc: 1, to_doc: 2, kind: RelationKind::SameProject, inferred: false, evidence: "same dir".to_string() }).unwrap();
        assert_eq!(g.edges().len(), 1);
        g.clear();
        assert!(g.edges().is_empty());

        let mut tl = FileVersionTimeline::new();
        tl.enable_tracking("/home/user/notes.txt");
        assert_eq!(tl.tracked_paths(), vec!["/home/user/notes.txt"]);

        let mut ch = ClipboardHistory::new(1000, 4096, 60_000);
        let a = ch.record(1000, CanonicalFormat::Utf8Text, WindowAbi::Native, b"keep", false, 1).unwrap();
        let _b = ch.record(1000, CanonicalFormat::Utf8Text, WindowAbi::Native, b"drop", false, 2).unwrap();
        ch.pin(1000, a, true).unwrap();
        assert_eq!(ch.clear(1000, true).unwrap(), 1);
        assert_eq!(ch.search(1000, "", 3).unwrap().len(), 1);
        assert_eq!(ch.clear(1000, false).unwrap(), 1);
        assert!(ch.search(1000, "", 4).unwrap().is_empty());
    }
}
