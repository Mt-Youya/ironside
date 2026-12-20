//! Reactive UI-thread state for `workspace-pilot`, synchronized with `KernelHandle` approvals,
//! real filesystem scans, full-text search, and persistent JSON preferences.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use ironside_core::agent::{
    ActionLogEntry, ActionRequest, Actor, ApprovalDecision, ApprovalId, ApprovalRecord,
    ApprovalStatus, DispatchOutcome,
};
use ironside_core::component::Clipboard;
use ironside_core::text::TextEditor;
use ironside_engine::runtime::MemoryClipboard;
use ironside_kernel::KernelHandle;
use ironside_reactivity::Signal;
use ironside_widget::{TableColumn, TableState, TreeNode, TreeState};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::scanner::{
    FileEntry, ScanSnapshot, SearchMatch, build_markdown_report, read_file_preview, scan_workspace,
    search_workspace,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PilotTab {
    Files,
    Search,
    Health,
    Cleanup,
    Approvals,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PilotPrefs {
    max_lines: usize,
    include_build_dirs: bool,
    last_root: Option<String>,
}

impl Default for PilotPrefs {
    fn default() -> Self {
        Self {
            max_lines: 500,
            include_build_dirs: false,
            last_root: None,
        }
    }
}

pub type SearchCallback = Rc<dyn Fn(PathBuf, Vec<FileEntry>, String, bool, String)>;

#[derive(Default)]
pub struct HostCallbacks {
    pub pick_folder: Option<Rc<dyn Fn()>>,
    pub trigger_rescan: Option<Rc<dyn Fn(PathBuf, bool)>>,
    pub trigger_search: Option<SearchCallback>,
    pub save_report: Option<Rc<dyn Fn(String)>>,
    pub open_report_window: Option<Rc<dyn Fn()>>,
}

pub struct PilotState {
    pub root_path: Signal<PathBuf>,
    pub snapshot: Signal<ScanSnapshot>,
    pub tree_nodes: Signal<Vec<TreeNode>>,
    pub tree_state: Signal<TreeState>,
    pub tree_scroll: Signal<f32>,
    pub table_state: Signal<TableState>,
    pub table_scroll: Signal<f32>,
    pub active_tab: Signal<PilotTab>,
    pub language_filter: Signal<String>,
    pub path_filter: Signal<TextEditor>,
    pub only_oversized: Signal<bool>,
    pub max_lines: Signal<f64>,
    pub include_build_dirs: Signal<bool>,
    pub scanning: Signal<bool>,
    pub search_editor: Signal<TextEditor>,
    pub search_case_sensitive: Signal<bool>,
    pub search_results: Signal<Vec<SearchMatch>>,
    pub selected_path: Signal<Option<String>>,
    pub preview_text: Signal<String>,
    pub cleanup_queue: Signal<BTreeSet<String>>,
    pub approvals: Signal<Vec<ApprovalRecord>>,
    pub action_log: Signal<Vec<ActionLogEntry>>,
    pub report_modal_open: Signal<bool>,
    pub report_markdown: Signal<String>,
    pub status: Signal<String>,
    pub clipboard: Arc<dyn Clipboard>,
    pub kernel: KernelHandle,
    pub host: RefCell<HostCallbacks>,
}

impl PilotState {
    pub fn new(
        root: PathBuf,
        initial_snapshot: ScanSnapshot,
        max_lines: usize,
        kernel: KernelHandle,
        clipboard: Option<Arc<dyn Clipboard>>,
    ) -> Rc<Self> {
        let tree_nodes = initial_snapshot.build_tree_nodes();
        let mut tree_state = TreeState::default();
        for node in tree_nodes.iter().take(4) {
            tree_state.expand(&node.id);
        }
        let columns = vec![
            TableColumn::new("path", "相对路径", 300.0).sortable(true),
            TableColumn::new("lang", "语言", 96.0).sortable(true),
            TableColumn::new("lines", "行数", 78.0).sortable(true),
            TableColumn::new("size", "体积", 92.0).sortable(true),
            TableColumn::new("health", "巡检状态", 112.0).sortable(true),
        ];
        let first_file = initial_snapshot.files.first().map(|f| f.rel_path.clone());
        let first_preview = first_file
            .as_deref()
            .map(|p| read_file_preview(&root, p))
            .unwrap_or_else(|| "选择任意文件以预览真实源码。".to_string());

        let state = Rc::new(Self {
            root_path: Signal::new(root),
            snapshot: Signal::new(initial_snapshot),
            tree_nodes: Signal::new(tree_nodes),
            tree_state: Signal::new(tree_state),
            tree_scroll: Signal::new(0.0),
            table_state: Signal::new(TableState::new(columns)),
            table_scroll: Signal::new(0.0),
            active_tab: Signal::new(PilotTab::Files),
            language_filter: Signal::new("all".to_string()),
            path_filter: Signal::new(TextEditor::new()),
            only_oversized: Signal::new(false),
            max_lines: Signal::new(max_lines as f64),
            include_build_dirs: Signal::new(false),
            scanning: Signal::new(false),
            search_editor: Signal::new(TextEditor::new()),
            search_case_sensitive: Signal::new(false),
            search_results: Signal::new(Vec::new()),
            selected_path: Signal::new(first_file),
            preview_text: Signal::new(first_preview),
            cleanup_queue: Signal::new(BTreeSet::new()),
            approvals: Signal::new(Vec::new()),
            action_log: Signal::new(Vec::new()),
            report_modal_open: Signal::new(false),
            report_markdown: Signal::new(String::new()),
            status: Signal::new("就绪 · 已加载真实工作区快照".to_string()),
            clipboard: clipboard.unwrap_or_else(|| Arc::new(MemoryClipboard::new())),
            kernel,
            host: RefCell::new(HostCallbacks::default()),
        });
        state.refresh_kernel_views();
        state
    }

    pub fn max_lines_usize(&self) -> usize {
        self.max_lines.get().round().clamp(50.0, 5000.0) as usize
    }

    pub fn apply_snapshot(&self, snap: ScanSnapshot, new_root: PathBuf) {
        let nodes = snap.build_tree_nodes();
        let mut tree = TreeState::default();
        for node in nodes.iter().take(4) {
            tree.expand(&node.id);
        }
        let status = format!(
            "扫描完成：{} 个文件 · {} 行 · 发现 {} 个缓存候选",
            snap.files.len(),
            snap.total_lines,
            snap.cleanup_candidates.len()
        );
        self.root_path.set(new_root.clone());
        self.snapshot.set(snap);
        self.tree_nodes.set(nodes);
        self.tree_state.set(tree);
        self.scanning.set(false);
        self.status.set(status);
        self.save_prefs(&new_root);
    }

    pub fn request_rescan(&self, root: PathBuf) {
        let include = self.include_build_dirs.get();
        if let Some(cb) = self.host.borrow().trigger_rescan.clone() {
            self.scanning.set(true);
            self.status
                .set(format!("后台扫描中：{} ...", root.display()));
            cb(root, include);
        } else {
            let snap = scan_workspace(&root, include);
            self.apply_snapshot(snap, root);
        }
    }

    pub fn run_search(&self) {
        let query = self.search_editor.get().text;
        let case_sensitive = self.search_case_sensitive.get();
        let lang = self.language_filter.get();
        let root = self.root_path.get();
        let files = self.snapshot.get().files;

        if let Some(cb) = self.host.borrow().trigger_search.clone() {
            self.status.set(format!("全文检索中：{query} ..."));
            cb(root, files, query, case_sensitive, lang);
        } else {
            let hits = search_workspace(&root, &files, &query, case_sensitive, Some(&lang));
            self.status
                .set(format!("全文检索完成：命中 {} 处匹配", hits.len()));
            self.search_results.set(hits);
        }
    }

    pub fn filtered_files(&self) -> Vec<FileEntry> {
        let snap = self.snapshot.get();
        let lang = self.language_filter.get();
        let kw = self.path_filter.get().text.trim().to_lowercase();
        let only_over = self.only_oversized.get();
        let max_lines = self.max_lines_usize();
        let checked = self.tree_state.get().checked_leaves;

        snap.files
            .into_iter()
            .filter(|f| {
                if lang != "all" && f.language != lang {
                    return false;
                }
                if only_over && !f.is_oversized(max_lines) {
                    return false;
                }
                if !kw.is_empty() && !f.rel_path.to_lowercase().contains(&kw) {
                    return false;
                }
                if !checked.is_empty() && !checked.contains(&f.rel_path) {
                    return false;
                }
                true
            })
            .collect()
    }

    pub fn inspect_path(&self, rel_path: &str) {
        let root = self.root_path.get();
        self.selected_path.set(Some(rel_path.to_string()));
        self.preview_text.set(read_file_preview(&root, rel_path));
        let _ = self
            .kernel
            .dispatch(ActionRequest::new(
                Actor::human("desktop-user"),
                "pilot.inspect_file",
                json!({ "path": rel_path }),
            ))
            .wait();
        self.refresh_kernel_views();
    }

    pub fn stage_cleanup(&self, path: String) {
        let mut queue = self.cleanup_queue.get();
        queue.insert(path.clone());
        self.cleanup_queue.set(queue);
        let _ = self
            .kernel
            .dispatch(ActionRequest::new(
                Actor::human("desktop-user"),
                "pilot.queue_cleanup",
                json!({ "path": path }),
            ))
            .wait();
        self.refresh_kernel_views();
        self.status.set(format!("已加入待清理队列：{path}"));
    }

    pub fn unstage_cleanup(&self, path: &str) {
        let mut queue = self.cleanup_queue.get();
        queue.remove(path);
        self.cleanup_queue.set(queue);
        let _ = self
            .kernel
            .dispatch(ActionRequest::new(
                Actor::human("desktop-user"),
                "pilot.unqueue_cleanup",
                json!({ "path": path }),
            ))
            .wait();
        self.refresh_kernel_views();
    }

    /// Submits a destructive cleanup request as an AI Agent actor so users can directly test the
    /// live human-in-the-loop Approval pipeline inside the desktop or terminal surface.
    pub fn request_agent_cleanup_approval(&self) {
        if self.cleanup_queue.get().is_empty() {
            let candidate = self
                .snapshot
                .get()
                .cleanup_candidates
                .first()
                .map(|c| c.rel_path.clone())
                .unwrap_or_else(|| "target".to_string());
            self.stage_cleanup(candidate);
        }
        let req = ActionRequest::new(
            Actor::agent("workspace-janitor-agent").with_session("pilot-local"),
            "pilot.execute_cleanup",
            json!({ "reason": "AI Agent 请求清理已暂存的构建缓存目录" }),
        );
        match self.kernel.dispatch(req).wait() {
            Ok(DispatchOutcome::PendingApproval(record)) => {
                self.status.set(format!(
                    "已拦截高危 Agent 操作，生成审批单 #{}，请前往「审批」页处理",
                    record.id
                ));
                self.active_tab.set(PilotTab::Approvals);
            }
            Ok(DispatchOutcome::Applied(outcome)) => {
                self.status
                    .set(format!("操作已直接应用（rev {}）", outcome.revision.0));
            }
            Err(err) => {
                self.status.set(format!("请求失败：{err:?}"));
            }
        }
        self.refresh_kernel_views();
    }

    pub fn decide_approval(&self, id: ApprovalId, approve: bool) {
        let decision = if approve {
            ApprovalDecision::Approve {
                reason: Some("人类操作员在工作台复核通过".to_string()),
            }
        } else {
            ApprovalDecision::Reject {
                reason: "人类操作员拒绝本次高危清理".to_string(),
            }
        };
        match self
            .kernel
            .decide_approval(id, Actor::human("desktop-reviewer"), decision)
            .wait()
        {
            Ok(_) => {
                if approve {
                    self.cleanup_queue.set(BTreeSet::new());
                    self.status.set(format!("审批单 #{id} 已批准并执行完成"));
                } else {
                    self.status.set(format!("审批单 #{id} 已拒绝"));
                }
            }
            Err(err) => self.status.set(format!("审批处理失败：{err:?}")),
        }
        self.refresh_kernel_views();
    }

    pub fn generate_report(&self) -> String {
        let snap = self.snapshot.get();
        let queue: Vec<String> = self.cleanup_queue.get().into_iter().collect();
        let md = build_markdown_report(&snap, self.max_lines_usize(), &queue);
        self.report_markdown.set(md.clone());
        let _ = self
            .kernel
            .dispatch(ActionRequest::new(
                Actor::human("desktop-user"),
                "pilot.export_report",
                json!({}),
            ))
            .wait();
        self.refresh_kernel_views();
        md
    }

    pub fn open_in_file_manager(&self, rel_path: &str) {
        let full = self.root_path.get().join(rel_path);
        let dir = if full.is_dir() {
            full
        } else {
            full.parent().map(Path::to_path_buf).unwrap_or(full)
        };
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(&dir).spawn();
        #[cfg(target_os = "windows")]
        let _ = std::process::Command::new("explorer").arg(&dir).spawn();
        #[cfg(all(unix, not(target_os = "macos")))]
        let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
        self.status
            .set(format!("已在系统文件管理器打开：{}", dir.display()));
    }

    pub fn refresh_kernel_views(&self) {
        let approvals = self.kernel.approvals().wait();
        self.approvals.set(approvals);
        if let Ok(entries) = self.kernel.action_log().wait() {
            self.action_log.set(entries);
        }
    }

    pub fn pending_approval_count(&self) -> usize {
        self.approvals
            .get()
            .iter()
            .filter(|a| a.status == ApprovalStatus::Pending)
            .count()
    }

    fn save_prefs(&self, root: &Path) {
        let prefs = PilotPrefs {
            max_lines: self.max_lines_usize(),
            include_build_dirs: self.include_build_dirs.get(),
            last_root: Some(root.display().to_string()),
        };
        let path = prefs_file_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&prefs) {
            let _ = fs::write(path, json);
        }
    }
}

pub fn load_saved_max_lines(fallback: usize) -> usize {
    fs::read_to_string(prefs_file_path())
        .ok()
        .and_then(|s| serde_json::from_str::<PilotPrefs>(&s).ok())
        .map(|p| p.max_lines)
        .unwrap_or(fallback)
}

fn prefs_file_path() -> PathBuf {
    std::env::temp_dir()
        .join("ironside-examples")
        .join("workspace-pilot-prefs.json")
}
