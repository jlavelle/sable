use std::cmp::Ordering;
use std::collections::HashMap;

pub mod fixtures;

use sable::prelude::*;

use crate::fixtures::{
    AppScreen, EnvVarRow, ObsLogRow, ServiceNodeCard, TriageItem, filter_regions, initial_env_vars,
    initial_obs_logs, initial_service_cards, initial_triage_items,
};
use serde_json::{Value, json};

const CANARY_STEPS: [&str; 4] = ["10%", "25%", "50%", "100%"];

#[derive(Clone, Debug)]
pub enum DemoMsg {
    ToggleTreeBranch(&'static str),
    SetTriageFilter(String),
    ApproveSelected,
    RerunSelected,
    ArchiveSelected,
    RateNext,
    ArchiveKeys(Vec<String>),
    Undo,
    Redo,
    RenamePrTitle(String, String),
    SetInspectorTab(&'static str),
    YankInspectorPatch(String),
    InspectPr(String),
    SwitchDrawerTab(String),
    ApproveDrawerPr(String),
    DismissDrawer,
    OpenConfirmDeploy,
    ToggleDialogRollback,
    SetDialogCanary(String),
    CommitDeploy,
    DismissDeploy,
    SetSlug(String),
    SetImage(String),
    SetNotes(String),
    OpenRegionPicker,
    PickRegion(String),
    DismissRegionPicker,
    SetStrategy(String),
    SetTraffic(String),
    TogglePolicyRollback,
    TogglePolicyTls,
    TogglePolicyPdb,
    SetEnvKey(String),
    SetEnvVal(String),
    AddEnvVar,
    MoveEnvVar(String, isize),
    DeleteEnvVar(String),
    LoadEnvVar(String),
    ApplyConfig,
    YankManifest,
    ResetConfig,
    FocusServiceCard(&'static str),
    RestartService(&'static str),
    ToggleObsErrors,
    YankTelemetry,
    InspectLog(String),
    ReviewRate(&'static str),
    ReviewPrev,
    ReviewOpenNote,
    ReviewSetNote(String, String),
    Noop,
}

pub struct DemoApp {
    pub triage_items: Vec<TriageItem>,
    removed: Vec<Removed>,
    restored: Vec<Restored>,
    deploy_ids: Vec<String>,
    pub triage_filter: String,
    tree_queues_open: bool,
    tree_clusters_open: bool,
    tree_services_open: bool,
    inspector_tab: &'static str,
    drawer_pr_id: Option<String>,
    drawer_tab: String,
    pub dialog_auto_rollback: bool,
    pub dialog_canary_pct: &'static str,
    pub dialog_deploy_count: usize,
    form_slug: String,
    form_image: String,
    form_notes: String,
    pub form_region_id: String,
    form_strategy: String,
    form_traffic: String,
    form_auto_rollback: bool,
    form_strict_tls: bool,
    form_pdb_enabled: bool,
    env_vars: Vec<EnvVarRow>,
    env_staging_key: String,
    env_staging_val: String,
    service_cards: Vec<ServiceNodeCard>,
    focused_service: &'static str,
    obs_logs: Vec<ObsLogRow>,
    pub obs_errors_only: bool,
    review_idx: usize,
    review_ratings: Vec<(String, &'static str)>,
    review_notes: HashMap<String, String>,
}

impl Default for DemoApp {
    fn default() -> Self {
        Self {
            triage_items: initial_triage_items(),
            removed: Vec::new(),
            restored: Vec::new(),
            deploy_ids: Vec::new(),
            triage_filter: "all".into(),
            tree_queues_open: true,
            tree_clusters_open: true,
            tree_services_open: false,
            inspector_tab: "diff",
            drawer_pr_id: None,
            drawer_tab: "overview".into(),
            dialog_auto_rollback: true,
            dialog_canary_pct: "25%",
            dialog_deploy_count: 0,
            form_slug: "gateway-api".into(),
            form_image: "registry.example.com/gateway:2.8.4".into(),
            form_notes: "Drain connections over 20s window.\nVerify error rate < 0.2% before 100% shift.\nRollback hook: canary-abort".into(),
            form_region_id: "us-east-1".into(),
            form_strategy: "rolling".into(),
            form_traffic: "25%".into(),
            form_auto_rollback: true,
            form_strict_tls: true,
            form_pdb_enabled: true,
            env_vars: initial_env_vars(),
            env_staging_key: "CACHE_TTL_SECS".into(),
            env_staging_val: "300".into(),
            service_cards: initial_service_cards(),
            focused_service: "gateway",
            obs_logs: initial_obs_logs(),
            obs_errors_only: false,
            review_idx: 0,
            review_ratings: Vec::new(),
            review_notes: HashMap::new(),
        }
    }
}

enum Removed {
    PullRequests(Vec<(usize, TriageItem)>),
    Variable(usize, EnvVarRow),
}

enum Restored {
    PullRequests(Vec<String>),
    Variable(String),
}

fn marks_hint(marked: usize, hidden: usize) -> String {
    if marked > 0 {
        format!("Buttons act on {marked} marked")
    } else {
        format!("{hidden} marked, out of view")
    }
}

fn approval(item: &TriageItem) -> &'static str {
    if item.approved { "Approved" } else { "Pending" }
}

fn log_drawer(row: &ObsLogRow) -> DrawerSpec<DemoMsg> {
    DrawerSpec {
        title: format!("Event {} ({})", row.id, row.service),
        active_tab: "overview".into(),
        tabs: vec![("overview".into(), "Event".into(), DemoMsg::Noop)],
        fields: vec![
            DrawerField {
                key: "Time".into(),
                value: row.time.to_owned(),
            },
            DrawerField {
                key: "Level".into(),
                value: row.cell_value(1),
            },
            DrawerField {
                key: "Service".into(),
                value: row.service.to_owned(),
            },
        ],
        body_text: Some(row.message.clone()),
        primary_action: None,
        yank_payload: row.yank_item(),
        on_dismiss: DemoMsg::DismissDrawer,
    }
}

impl DemoApp {
    fn count_matching(&self, f: &str) -> usize {
        self.triage_items
            .iter()
            .filter(|item| Self::matches_triage_filter(item, f))
            .count()
    }

    fn matches_triage_filter(item: &TriageItem, f: &str) -> bool {
        match f {
            "all" | "" => true,
            "failing" => item.status.to_ascii_lowercase().contains("fail"),
            "review" => item.status.to_ascii_lowercase().contains("review"),
            "ready" => item.status.to_ascii_lowercase().contains("ready"),
            "approved" => item.approved,
            "us-east-prod" | "prod" => item.cluster.to_ascii_lowercase().contains("prod"),
            "eu-west-stage" | "staging" => item.cluster.to_ascii_lowercase().contains("stag"),
            svc => item.service.to_ascii_lowercase().contains(svc),
        }
    }

    fn log_title(&self) -> String {
        format!(
            "CLUSTER EVENT STREAM ({} shown)",
            self.filtered_obs_logs().len()
        )
    }

    fn review_title(&self, item: &TriageItem) -> String {
        format!(
            "RAPID REVIEW · {}/{} · {}",
            self.review_idx + 1,
            self.triage_items.len(),
            item.id
        )
    }

    fn queue_counts(&self) -> [(&'static str, &'static str, usize); 4] {
        [
            ("all", "All Open", self.triage_items.len()),
            ("review", "Needs Review", self.count_matching("review")),
            ("failing", "Failing CI", self.count_matching("failing")),
            ("ready", "Ready", self.count_matching("ready")),
        ]
    }

    fn filtered_triage(&self) -> Vec<TriageItem> {
        let f = self.triage_filter.as_str();
        self.triage_items
            .iter()
            .filter(|item| Self::matches_triage_filter(item, f))
            .cloned()
            .collect()
    }

    fn focused_triage_item(&self, row: Option<&str>) -> Option<&TriageItem> {
        self.triage_items
            .iter()
            .find(|i| Some(i.id.as_str()) == row)
    }

    fn filtered_obs_logs(&self) -> Vec<ObsLogRow> {
        self.obs_logs
            .iter()
            .filter(|row| {
                if self.obs_errors_only {
                    let lvl = row.cell_value(1);
                    lvl == "ERROR" || lvl == "WARN"
                } else {
                    true
                }
            })
            .cloned()
            .collect()
    }

    // Marks hidden by the filter were still a choice, so refuse like the
    // shell does for `dd` instead of acting on another row.
    fn chosen_prs(&self, ctx: &mut ShellCtx<AppScreen, DemoMsg>) -> Option<Vec<String>> {
        let marks = ctx.table_selection("triage").cloned().unwrap_or_default();
        if !marks.matching.is_empty() {
            return Some(marks.matching);
        }
        if !marks.hidden.is_empty() {
            ctx.set_status("No marked rows in this view");
            return None;
        }
        let row = ctx.current_row("triage").map(str::to_owned);
        if row.is_none() {
            ctx.set_status(NO_PR);
        }
        row.map(|id| vec![id])
    }

    fn reviewed(&self) -> Option<&TriageItem> {
        self.triage_items.get(self.review_idx)
    }

    // Stay on the same PR when the queue changes, or on the one that took
    // its place.
    fn keep_review_place(&mut self, id: Option<String>) {
        self.review_idx = self
            .triage_items
            .iter()
            .position(|item| Some(&item.id) == id.as_ref())
            .unwrap_or(self.review_idx)
            .min(self.triage_items.len().saturating_sub(1));
    }

    fn review_record(&self) -> String {
        let Some(item) = self.reviewed() else {
            return String::new();
        };
        let verdict = self.review_ratings.iter().find(|(id, _)| *id == item.id);
        let rating = match verdict {
            _ if item.approved => "Approved",
            Some((_, "changes")) => "Changes requested",
            Some(_) => "Skipped",
            None => "Not rated yet",
        };
        match self.review_notes.get(&item.id) {
            Some(note) => format!("{rating} · Note: {note}"),
            None => rating.to_owned(),
        }
    }

    fn remove(&mut self, removed: Removed, ctx: &mut ShellCtx<AppScreen, DemoMsg>) {
        self.removed.push(removed);
        self.restored.clear();
        ctx.record_change();
    }

    fn archive(&mut self, ids: &[String], ctx: &mut ShellCtx<AppScreen, DemoMsg>) {
        let reviewing = self.reviewed().map(|item| item.id.clone());
        let mut removed = Vec::new();
        for (at, item) in std::mem::take(&mut self.triage_items)
            .into_iter()
            .enumerate()
        {
            if ids.contains(&item.id) {
                removed.push((at, item));
            } else {
                self.triage_items.push(item);
            }
        }
        self.keep_review_place(reviewing);
        if removed.is_empty() {
            ctx.set_status(NO_PR);
        } else {
            ctx.set_status(format!("Archived {} (u to undo)", name_prs(ids)));
            for id in ids {
                ctx.unmark("triage", id);
            }
            self.remove(Removed::PullRequests(removed), ctx);
        }
    }

    fn build_confirm_spec(&self) -> ConfirmSpec<DemoMsg> {
        ConfirmSpec::new(
            "Confirm Production Deploy",
            format!(
                "Roll out {} to production cluster.",
                self.deploy_ids.join(", ")
            ),
            "Confirm Deploy",
            DemoMsg::CommitDeploy,
            DemoMsg::DismissDeploy,
        )
        .with_option(ConfirmOption::Choice {
            id: "canary_pct".into(),
            label: "Canary traffic slice".into(),
            selected: self.dialog_canary_pct.to_owned(),
            choices: CANARY_STEPS
                .iter()
                .map(|s| ((*s).to_owned(), DemoMsg::SetDialogCanary((*s).to_owned())))
                .collect(),
        })
        .with_option(ConfirmOption::Toggle {
            id: "auto_rollback".into(),
            label: "Auto-rollback on 5xx spike".into(),
            checked: self.dialog_auto_rollback,
            on_toggle: DemoMsg::ToggleDialogRollback,
        })
    }

    fn build_pr_drawer(&self, pr_id: &str) -> Option<DrawerSpec<DemoMsg>> {
        let item = self.triage_items.iter().find(|i| i.id == pr_id)?;
        let body = match self.drawer_tab.as_str() {
            "diff" => Some(item.diff.clone()),
            "checks" => Some(format!(
                "CI Gate: {}\nCluster: {}\nApproved: {}\nBranch: {}",
                item.status, item.cluster, item.approved, item.branch
            )),
            _ => None,
        };
        Some(DrawerSpec {
            title: format!("{} — {}", item.id, item.title),
            active_tab: self.drawer_tab.clone(),
            tabs: vec![
                (
                    "overview".into(),
                    "Overview".into(),
                    DemoMsg::SwitchDrawerTab("overview".into()),
                ),
                (
                    "diff".into(),
                    "Diff".into(),
                    DemoMsg::SwitchDrawerTab("diff".into()),
                ),
                (
                    "checks".into(),
                    "Checks".into(),
                    DemoMsg::SwitchDrawerTab("checks".into()),
                ),
            ],
            fields: vec![
                DrawerField {
                    key: "PR".into(),
                    value: item.id.clone(),
                },
                DrawerField {
                    key: "Service".into(),
                    value: item.service.clone(),
                },
                DrawerField {
                    key: "Cluster".into(),
                    value: item.cluster.clone(),
                },
                DrawerField {
                    key: "Gate".into(),
                    value: item.status.to_owned(),
                },
            ],
            body_text: body,
            primary_action: Some((
                if item.approved {
                    "Approved".into()
                } else {
                    "Approve PR".into()
                },
                DemoMsg::ApproveDrawerPr(item.id.clone()),
            )),
            yank_payload: item.yank_item(),
            on_dismiss: DemoMsg::DismissDrawer,
        })
    }

    fn region_label(&self) -> String {
        filter_regions("")
            .into_iter()
            .find(|r| r.id == self.form_region_id)
            .map(|r| r.label)
            .unwrap_or_else(|| self.form_region_id.clone())
    }

    fn generated_toml(&self) -> String {
        let mut out = format!(
            "[service]\nslug = \"{}\"\nimage = \"{}\"\nregion = \"{}\"\nstrategy = \"{}\"\ntraffic = \"{}\"\nautoscale = {}\npager_alerts = {}\ncanary_rollback = {}\n\n[env]\n",
            self.form_slug,
            self.form_image,
            self.form_region_id,
            self.form_strategy,
            self.form_traffic,
            self.form_pdb_enabled,
            self.form_strict_tls,
            self.form_auto_rollback,
        );
        for ev in &self.env_vars {
            out.push_str(&format!("{} = \"{}\"\n", ev.key, ev.value));
        }
        out.push_str("\n# Rollout notes\n");
        for line in self.form_notes.lines() {
            out.push_str(&format!("# {line}\n"));
        }
        out
    }
}

fn pr_id_cell(i: &TriageItem) -> String {
    i.id.clone()
}
fn pr_title_cell(i: &TriageItem) -> String {
    i.title.clone()
}
fn pr_service_cell(i: &TriageItem) -> String {
    i.service.clone()
}
fn pr_status_cell(i: &TriageItem) -> String {
    i.status.to_owned()
}
fn pr_age_cell(i: &TriageItem) -> String {
    i.age.to_owned()
}
fn pr_title_render(i: &TriageItem) -> SableElement {
    let suffix = if i.approved { " · ✓ approved" } else { "" };
    SableElement::title_sub(i.title.clone(), format!("{}{suffix}", i.branch))
}
fn pr_title_status_render(i: &TriageItem) -> SableElement {
    let suffix = if i.approved { " · ✓ approved" } else { "" };
    SableElement::title_sub(i.title.clone(), format!("{}{suffix}", i.status))
}
fn pr_service_render(i: &TriageItem) -> SableElement {
    SableElement::pill(i.service.clone())
}
fn pr_status_render(i: &TriageItem) -> SableElement {
    let low = i.status.to_ascii_lowercase();
    let tone = if low.contains("fail") {
        SableTone::Danger
    } else if low.contains("ready") {
        SableTone::Success
    } else if low.contains("review") || low.contains("run") {
        SableTone::Warning
    } else {
        SableTone::Info
    };
    SableElement::status(i.status, tone)
}
fn cmp_pr_id(a: &TriageItem, b: &TriageItem) -> Ordering {
    a.id.cmp(&b.id)
}
fn cmp_pr_title(a: &TriageItem, b: &TriageItem) -> Ordering {
    a.title.cmp(&b.title)
}
fn cmp_pr_service(a: &TriageItem, b: &TriageItem) -> Ordering {
    a.service.cmp(&b.service)
}
fn cmp_pr_status(a: &TriageItem, b: &TriageItem) -> Ordering {
    a.status.cmp(b.status)
}
fn cmp_pr_age(a: &TriageItem, b: &TriageItem) -> Ordering {
    a.age_mins.cmp(&b.age_mins)
}
fn commit_pr_title(item: &TriageItem, next: String) -> DemoMsg {
    DemoMsg::RenamePrTitle(item.id.clone(), next)
}

fn obs_time_cell(r: &ObsLogRow) -> String {
    r.time.to_owned()
}
fn obs_level_cell(r: &ObsLogRow) -> String {
    r.cell_value(1)
}
fn obs_service_cell(r: &ObsLogRow) -> String {
    r.service.to_owned()
}
fn obs_msg_cell(r: &ObsLogRow) -> String {
    r.message.clone()
}
fn obs_level_render(r: &ObsLogRow) -> SableElement {
    let lvl = r.cell_value(1);
    let tone = match lvl.as_str() {
        "ERROR" => SableTone::Danger,
        "WARN" => SableTone::Warning,
        _ => SableTone::Info,
    };
    SableElement::badge(lvl, tone)
}
fn cmp_obs_time(a: &ObsLogRow, b: &ObsLogRow) -> Ordering {
    a.time.cmp(b.time)
}
fn cmp_obs_svc(a: &ObsLogRow, b: &ObsLogRow) -> Ordering {
    a.service.cmp(b.service)
}

impl ModalApp for DemoApp {
    type Screen = AppScreen;
    type Msg = DemoMsg;

    fn screens(&self) -> Vec<ScreenSpec<Self::Screen>> {
        vec![
            ScreenSpec {
                id: AppScreen::Triage,
                slug: "triage",
                title: "PR & Deploy Triage",
                has_sidebar: true,
                default_bottom_open: false,
            },
            ScreenSpec {
                id: AppScreen::Configurator,
                slug: "form",
                title: "Service Config Form",
                has_sidebar: false,
                default_bottom_open: false,
            },
            ScreenSpec {
                id: AppScreen::Observability,
                slug: "obs",
                title: "Observability Grid",
                has_sidebar: false,
                default_bottom_open: true,
            },
            ScreenSpec {
                id: AppScreen::Review,
                slug: "review",
                title: "Rapid Review",
                has_sidebar: false,
                default_bottom_open: false,
            },
        ]
    }

    fn default_focus(&self, screen: Self::Screen) -> Option<&'static str> {
        match screen {
            AppScreen::Triage => Some("triage:row:PR-418"),
            AppScreen::Configurator => Some("form:slug"),
            AppScreen::Observability => Some("obs:card:gateway"),
            AppScreen::Review => Some("review:approve"),
        }
    }

    fn local_keymap(&self, screen: Self::Screen) -> LocalKeymap<Self::Msg> {
        let mut km = LocalKeymap::new();
        match screen {
            AppScreen::Triage => {
                km.bind('a', "Approve selected PRs", DemoMsg::ApproveSelected)
                    .unwrap();
                km.bind('r', "Re-run CI checks", DemoMsg::RerunSelected)
                    .unwrap();
                km.bind('d', "Deploy selected PRs", DemoMsg::OpenConfirmDeploy)
                    .unwrap();
            }
            AppScreen::Configurator => {
                km.bind('s', "Apply release config", DemoMsg::ApplyConfig)
                    .unwrap();
                km.bind('y', "Yank release TOML", DemoMsg::YankManifest)
                    .unwrap();
                km.bind('e', "Stage env var", DemoMsg::AddEnvVar).unwrap();
                km.bind('r', "Reset release config", DemoMsg::ResetConfig)
                    .unwrap();
                km.bind('g', "Pick target region", DemoMsg::OpenRegionPicker)
                    .unwrap();
            }
            AppScreen::Observability => {
                km.bind('f', "Toggle warn/error logs", DemoMsg::ToggleObsErrors)
                    .unwrap();
                km.bind('y', "Yank telemetry JSON", DemoMsg::YankTelemetry)
                    .unwrap();
            }
            AppScreen::Review => {
                km.bind('e', "Edit review note", DemoMsg::ReviewOpenNote)
                    .unwrap();
            }
        }
        km
    }

    fn leader_keymap(&self) -> LeaderKeymap<Self::Msg> {
        let mut keys = LeaderKeymap::new();
        keys.bind("r", "Rate the next PR", DemoMsg::RateNext)
            .unwrap();
        keys
    }

    fn screen_count(&self, screen: Self::Screen) -> Option<usize> {
        (screen == AppScreen::Triage).then_some(self.triage_items.len())
    }

    fn capture(&self, screen: Self::Screen) -> Option<CaptureSpec<Self::Msg>> {
        if screen != AppScreen::Review {
            return None;
        }
        let pr_id = self
            .triage_items
            .get(self.review_idx)
            .map(|i| i.id.as_str())
            .unwrap_or("done");
        let mut spec = CaptureSpec::new(format!("review:{pr_id}"));
        let _ = spec.bind(
            CaptureKey::Char('a'),
            "Approve",
            DemoMsg::ReviewRate("approve"),
        );
        let _ = spec.bind(
            CaptureKey::Char('r'),
            "Request changes",
            DemoMsg::ReviewRate("changes"),
        );
        let _ = spec.bind(CaptureKey::Char('s'), "Skip", DemoMsg::ReviewRate("skip"));
        let _ = spec.bind(CaptureKey::Char('n'), "Note", DemoMsg::ReviewOpenNote);
        let _ = spec.bind(CaptureKey::Backspace, "Previous", DemoMsg::ReviewPrev);
        spec.scroll_target("review-code");
        Some(spec)
    }

    fn on_delete_selected(&self, table_id: &'static str, keys: &[String]) -> Option<Self::Msg> {
        if table_id == "triage" && !keys.is_empty() {
            Some(DemoMsg::ArchiveKeys(keys.to_vec()))
        } else {
            None
        }
    }

    fn on_undo(&self) -> Option<Self::Msg> {
        (!self.removed.is_empty()).then_some(DemoMsg::Undo)
    }

    fn on_redo(&self) -> Option<Self::Msg> {
        (!self.restored.is_empty()).then_some(DemoMsg::Redo)
    }

    fn update(&mut self, msg: Self::Msg, ctx: &mut ShellCtx<Self::Screen, Self::Msg>) {
        match msg {
            DemoMsg::ToggleTreeBranch(branch) => match branch {
                "queues" => self.tree_queues_open = !self.tree_queues_open,
                "clusters" => self.tree_clusters_open = !self.tree_clusters_open,
                "services" => self.tree_services_open = !self.tree_services_open,
                _ => {}
            },
            DemoMsg::SetTriageFilter(f) => {
                if f != "all" && self.triage_filter == f {
                    self.triage_filter = "all".into();
                } else {
                    self.triage_filter = f;
                }
                ctx.set_status(format!("Triage filter -> {}", self.triage_filter));
            }
            DemoMsg::ApproveSelected => {
                let Some(ids) = self.chosen_prs(ctx) else {
                    return;
                };
                for id in &ids {
                    if let Some(item) = self.triage_items.iter_mut().find(|i| &i.id == id) {
                        item.approved = true;
                    }
                }
                ctx.set_status(format!("Approved {}", name_prs(&ids)));
            }
            DemoMsg::RerunSelected => {
                let Some(ids) = self.chosen_prs(ctx) else {
                    return;
                };
                for id in &ids {
                    if let Some(item) = self.triage_items.iter_mut().find(|i| &i.id == id) {
                        item.status = "Running";
                    }
                }
                ctx.set_status(format!("Re-running CI for {}", name_prs(&ids)));
            }
            DemoMsg::ArchiveSelected => {
                if let Some(ids) = self.chosen_prs(ctx) {
                    self.archive(&ids, ctx);
                }
            }
            DemoMsg::ArchiveKeys(ids) => self.archive(&ids, ctx),
            DemoMsg::RateNext => ctx.switch_screen(AppScreen::Review),
            DemoMsg::Undo => match self.removed.pop() {
                Some(Removed::PullRequests(batch)) => {
                    let reviewing = self.reviewed().map(|item| item.id.clone());
                    let n = batch.len();
                    let ids = batch.iter().map(|(_, item)| item.id.clone()).collect();
                    for (at, item) in batch {
                        self.triage_items
                            .insert(at.min(self.triage_items.len()), item);
                    }
                    self.keep_review_place(reviewing);
                    self.restored.push(Restored::PullRequests(ids));
                    ctx.set_status(format!("Restored {n} archived PR(s)"));
                }
                Some(Removed::Variable(at, variable)) => {
                    let key = &variable.key;
                    ctx.focus_control(format!("form:env:{key}"));
                    if self.env_vars.iter().any(|other| other.key == *key) {
                        ctx.set_status(format!("{key} was added again · kept its new value"));
                    } else {
                        ctx.set_status(format!("Restored env var {key}"));
                        self.restored.push(Restored::Variable(key.clone()));
                        self.env_vars.insert(at.min(self.env_vars.len()), variable);
                    }
                }
                None => ctx.set_status("Nothing to undo"),
            },
            DemoMsg::Redo => {
                let mut restored = std::mem::take(&mut self.restored);
                match restored.pop() {
                    Some(Restored::PullRequests(ids)) => self.archive(&ids, ctx),
                    Some(Restored::Variable(key)) => {
                        self.update(DemoMsg::DeleteEnvVar(key), ctx);
                    }
                    None => {}
                }
                self.restored = restored;
            }
            DemoMsg::RenamePrTitle(id, next) => {
                let trimmed = next.trim();
                if !trimmed.is_empty()
                    && let Some(item) = self.triage_items.iter_mut().find(|i| i.id == id)
                {
                    item.title = trimmed.to_owned();
                    ctx.set_status(format!("Updated {id} title"));
                }
            }
            DemoMsg::SetInspectorTab(tab) => {
                self.inspector_tab = tab;
            }
            DemoMsg::YankInspectorPatch(text) => {
                ctx.yank(YankPayload::line(text));
            }
            DemoMsg::InspectPr(pr_id) => {
                self.drawer_pr_id = Some(pr_id.clone());
                self.drawer_tab = "overview".into();
                if let Some(spec) = self.build_pr_drawer(&pr_id) {
                    ctx.push_overlay(OverlayId::new("drawer:pr"), OverlaySpec::Drawer(spec));
                }
            }
            DemoMsg::SwitchDrawerTab(tab) => {
                self.drawer_tab = tab;
                if let Some(pr_id) = self.drawer_pr_id.clone()
                    && let Some(spec) = self.build_pr_drawer(&pr_id)
                {
                    ctx.replace_overlay(OverlayId::new("drawer:pr"), OverlaySpec::Drawer(spec));
                }
            }
            DemoMsg::ApproveDrawerPr(pr_id) => {
                if let Some(item) = self.triage_items.iter_mut().find(|i| i.id == pr_id) {
                    item.approved = true;
                }
                if let Some(spec) = self.build_pr_drawer(&pr_id) {
                    ctx.replace_overlay(OverlayId::new("drawer:pr"), OverlaySpec::Drawer(spec));
                }
                ctx.set_status(format!("Approved {pr_id}"));
            }
            DemoMsg::DismissDrawer => {
                self.drawer_pr_id = None;
            }
            DemoMsg::OpenConfirmDeploy => {
                let Some(ids) = self.chosen_prs(ctx) else {
                    return;
                };
                self.deploy_ids = ids;
                let spec = self.build_confirm_spec();
                ctx.open_confirmation(OverlayId::new("confirm:deploy"), spec);
            }
            DemoMsg::ToggleDialogRollback => {
                self.dialog_auto_rollback = !self.dialog_auto_rollback;
                let spec = self.build_confirm_spec();
                ctx.replace_overlay(OverlayId::new("confirm:deploy"), OverlaySpec::Confirm(spec));
            }
            DemoMsg::SetDialogCanary(next) => {
                if let Some(&canon) = CANARY_STEPS.iter().find(|s| **s == next) {
                    self.dialog_canary_pct = canon;
                }
                let spec = self.build_confirm_spec();
                ctx.replace_overlay(OverlayId::new("confirm:deploy"), OverlaySpec::Confirm(spec));
            }
            DemoMsg::CommitDeploy => {
                let ids = std::mem::take(&mut self.deploy_ids);
                let deployed = name_prs(&ids);
                self.dialog_deploy_count += 1;
                for id in ids {
                    ctx.unmark("triage", id);
                }
                ctx.set_status(format!(
                    "Deployed {deployed} (canary={}, rollback={})",
                    self.dialog_canary_pct, self.dialog_auto_rollback
                ));
            }
            DemoMsg::DismissDeploy => {
                ctx.set_status("Deploy cancelled (selection preserved)");
            }
            DemoMsg::SetSlug(v) => self.form_slug = v,
            DemoMsg::SetImage(v) => self.form_image = v,
            DemoMsg::SetNotes(v) => self.form_notes = v,
            DemoMsg::OpenRegionPicker => {
                let regions = filter_regions("");
                let mut spec = PickerSpec::from_items(
                    "Select Target Cloud Region",
                    "Type region id or city (e.g. frankfurt, eu)...",
                    &regions,
                    |r| DemoMsg::PickRegion(r.id.clone()),
                    DemoMsg::DismissRegionPicker,
                )
                .with_active_key(self.form_region_id.clone());
                for (entry, r) in spec.entries.iter_mut().zip(regions.iter()) {
                    entry.label = r.label.clone();
                    entry.meta = Some(r.id.clone());
                }
                ctx.push_overlay(OverlayId::new("picker:region"), OverlaySpec::Picker(spec));
            }
            DemoMsg::PickRegion(rid) => {
                self.form_region_id = rid.clone();
                ctx.set_status(format!("Target region -> {rid}"));
            }
            DemoMsg::DismissRegionPicker => {}
            DemoMsg::SetStrategy(s) => self.form_strategy = s,
            DemoMsg::SetTraffic(t) => self.form_traffic = t,
            DemoMsg::TogglePolicyRollback => self.form_auto_rollback = !self.form_auto_rollback,
            DemoMsg::TogglePolicyTls => self.form_strict_tls = !self.form_strict_tls,
            DemoMsg::TogglePolicyPdb => self.form_pdb_enabled = !self.form_pdb_enabled,
            DemoMsg::SetEnvKey(k) => self.env_staging_key = k,
            DemoMsg::SetEnvVal(v) => self.env_staging_val = v,
            DemoMsg::AddEnvVar => {
                let k = self.env_staging_key.trim().to_owned();
                let v = self.env_staging_val.trim().to_owned();
                if !k.is_empty() {
                    if let Some(existing) = self.env_vars.iter_mut().find(|e| e.key == k) {
                        existing.value = v;
                    } else {
                        self.env_vars.push(EnvVarRow {
                            key: k.clone(),
                            value: v,
                        });
                    }
                    self.env_staging_key.clear();
                    self.env_staging_val.clear();
                    ctx.set_status(format!("Saved env var {k}"));
                }
            }
            DemoMsg::MoveEnvVar(key, delta) => {
                let Some(idx) = self.env_vars.iter().position(|e| e.key == key) else {
                    return;
                };
                let target = idx as isize + delta;
                if target >= 0 && (target as usize) < self.env_vars.len() {
                    self.env_vars.swap(idx, target as usize);
                    ctx.set_status("Reordered environment variable");
                }
            }
            DemoMsg::DeleteEnvVar(key) => {
                if let Some(idx) = self.env_vars.iter().position(|e| e.key == key) {
                    let variable = self.env_vars.remove(idx);
                    self.remove(Removed::Variable(idx, variable), ctx);
                    ctx.set_status(format!("Deleted env var {key} (u to undo)"));
                    if let Some(next) = self.env_vars.get(idx).or(self.env_vars.last()) {
                        ctx.focus_control(format!("form:env:{}", next.key));
                    }
                }
            }
            DemoMsg::LoadEnvVar(key) => {
                if let Some(ev) = self.env_vars.iter().find(|e| e.key == key) {
                    self.env_staging_key = ev.key.clone();
                    self.env_staging_val = ev.value.clone();
                    ctx.set_status(format!("Loaded {key} into staging editor"));
                }
            }
            DemoMsg::ApplyConfig => {
                if self.form_slug.trim().is_empty() {
                    ctx.enter_vim_field("form:slug");
                    ctx.set_status("Enter a service name");
                    return;
                }
                ctx.set_status(format!(
                    "Applied release {} -> {} ({})",
                    self.form_slug, self.form_region_id, self.form_strategy
                ));
            }
            DemoMsg::YankManifest => {
                let toml = self.generated_toml();
                ctx.yank(YankPayload::structured(
                    "release.toml",
                    toml,
                    YankFormat::Plain,
                ));
            }
            DemoMsg::ResetConfig => {
                let fresh = Self::default();
                self.form_slug = fresh.form_slug;
                self.form_image = fresh.form_image;
                self.form_notes = fresh.form_notes;
                self.form_region_id = fresh.form_region_id;
                self.form_strategy = fresh.form_strategy;
                self.form_traffic = fresh.form_traffic;
                self.form_auto_rollback = fresh.form_auto_rollback;
                self.form_strict_tls = fresh.form_strict_tls;
                self.form_pdb_enabled = fresh.form_pdb_enabled;
                self.env_vars = fresh.env_vars;
                self.removed
                    .retain(|r| matches!(r, Removed::PullRequests(_)));
                self.restored
                    .retain(|r| matches!(r, Restored::PullRequests(_)));
                self.env_staging_key = fresh.env_staging_key;
                self.env_staging_val = fresh.env_staging_val;
                ctx.set_status("Reset service configurator to defaults");
            }
            DemoMsg::FocusServiceCard(svc) => {
                self.focused_service = svc;
                if let Some(card) = self.service_cards.iter().find(|c| c.id == svc) {
                    ctx.set_status(format!("Selected {} · ,y copy telemetry", card.name));
                }
            }
            DemoMsg::RestartService(svc) => {
                self.focused_service = svc;
                if let Some(c) = self.service_cards.iter_mut().find(|c| c.id == svc) {
                    c.restarts += 1;
                    ctx.set_status(format!("Restarting {} (rolling)", c.name));
                }
            }
            DemoMsg::ToggleObsErrors => {
                self.obs_errors_only = !self.obs_errors_only;
                ctx.set_bottom_visible(true);
                ctx.set_status(if self.obs_errors_only {
                    "Showing warnings and errors"
                } else {
                    "Showing all logs"
                });
            }
            DemoMsg::YankTelemetry => {
                let card = self
                    .service_cards
                    .iter()
                    .find(|c| c.id == self.focused_service)
                    .or_else(|| self.service_cards.first());
                if let Some(c) = card {
                    let p99 = c.latency_ms.last().copied().unwrap_or(0.0);
                    let body = json!({
                        "node": c.name,
                        "status": c.status,
                        "p99_ms": p99,
                        "cpu_pct": c.cpu_pct,
                        "replicas": c.replicas,
                        "restarts": c.restarts,
                    })
                    .to_string();
                    ctx.yank(YankPayload::structured(
                        format!("telemetry:{}", c.name),
                        body,
                        YankFormat::Json,
                    ));
                }
            }
            DemoMsg::InspectLog(log_id) => {
                if let Some(row) = self.obs_logs.iter().find(|r| r.id == log_id) {
                    ctx.push_overlay(
                        OverlayId::new("drawer:log"),
                        OverlaySpec::Drawer(log_drawer(row)),
                    );
                }
            }
            DemoMsg::ReviewRate(verdict) => {
                ctx.scroll_to_top("review-code");
                if let Some(item) = self.triage_items.get_mut(self.review_idx) {
                    let id = item.id.clone();
                    match verdict {
                        "approve" => item.approved = true,
                        "changes" => item.approved = false,
                        _ => {}
                    }
                    self.review_ratings.retain(|(k, _)| k != &id);
                    self.review_ratings.push((id.clone(), verdict));
                    if self.review_idx + 1 < self.triage_items.len() {
                        self.review_idx += 1;
                    }
                    ctx.set_status(format!("Rated {id} -> {verdict}"));
                }
            }
            DemoMsg::ReviewPrev => {
                ctx.scroll_to_top("review-code");
                if self.review_idx > 0 {
                    self.review_idx -= 1;
                    ctx.set_status("Moved to previous review item");
                }
            }
            DemoMsg::ReviewOpenNote => {
                ctx.set_bottom_visible(true);
                ctx.type_in_field("review:note");
            }
            DemoMsg::ReviewSetNote(id, val) => {
                ctx.set_bottom_visible(false);
                let note = val.trim();
                if note.is_empty() {
                    self.review_notes.remove(&id);
                    ctx.set_status("No note saved");
                } else {
                    ctx.set_status(format!("Saved the note on {id}"));
                    self.review_notes.insert(id, note.to_owned());
                }
            }
            DemoMsg::Noop => {}
        }
    }

    fn view(&self, screen: Self::Screen, ui: &mut UiFrame<'_, Self::Msg>) -> SableElement {
        match screen {
            AppScreen::Triage => {
                let rows = self.filtered_triage();
                let width = ui.pane_width();
                let compact = width < 640.;
                // Labels keep their width as marks change, so a click aimed at
                // Undo cannot land on Archive. The header names the target.
                let count_tag = |short: &str, base: &str, key: &str| {
                    if compact {
                        short.to_owned()
                    } else {
                        format!("{base} ({key})")
                    }
                };
                let chip = |name: &str, count: usize| {
                    if width < 480. {
                        name.to_owned()
                    } else {
                        format!("{name} ({count})")
                    }
                };
                let all_lbl = chip("All", self.triage_items.len());
                let fail_lbl = chip("Failing", self.count_matching("failing"));
                let rev_lbl = chip("Review", self.count_matching("review"));
                let rdy_lbl = chip("Ready", self.count_matching("ready"));
                let chips = ui.filter_chips(
                    "triage:chip",
                    &self.triage_filter,
                    &[
                        ("all", &all_lbl),
                        ("failing", &fail_lbl),
                        ("review", &rev_lbl),
                        ("ready", &rdy_lbl),
                    ],
                    DemoMsg::SetTriageFilter,
                );

                let mut columns = vec![
                    TableColumn::new("pr", "PR", pr_id_cell)
                        .width(if compact { 64. } else { 76. })
                        .sortable(cmp_pr_id),
                    TableColumn::new(
                        "title",
                        if compact { "Change" } else { "Change & Branch" },
                        pr_title_cell,
                    )
                    .sortable(cmp_pr_title)
                    .editable(pr_title_cell, commit_pr_title)
                    .render(if width < 400. {
                        pr_title_status_render
                    } else {
                        pr_title_render
                    }),
                ];
                if !compact {
                    columns.push(
                        TableColumn::new("service", "Service", pr_service_cell)
                            .width(126.)
                            .sortable(cmp_pr_service)
                            .render(pr_service_render),
                    );
                }
                if width >= 400. {
                    columns.push(
                        TableColumn::new("status", "Gate", pr_status_cell)
                            .width(if compact { 110. } else { 128. })
                            .sortable(cmp_pr_status)
                            .render(pr_status_render),
                    );
                }
                if !compact {
                    columns.push(
                        TableColumn::new("age", "Age", pr_age_cell)
                            .width(52.)
                            .sortable(cmp_pr_age),
                    );
                }
                let spec = TableSpec::new("triage", columns);
                let table = ui.table(&spec, &rows, |item| DemoMsg::InspectPr(item.id.clone()));

                let actions = vec![
                    ui.styled_action_button(
                        "triage:act:approve",
                        count_tag("Approve", "✓ Approve", ",a"),
                        ButtonStyle::Primary,
                        None,
                        DemoMsg::ApproveSelected,
                    ),
                    ui.action_button(
                        "triage:act:rerun",
                        count_tag("Re-run", "↻ Re-run CI", ",r"),
                        None,
                        DemoMsg::RerunSelected,
                    ),
                    ui.styled_action_button(
                        "triage:act:deploy",
                        count_tag("Deploy", "▷ Deploy", ",d"),
                        ButtonStyle::Secondary,
                        None,
                        DemoMsg::OpenConfirmDeploy,
                    ),
                    ui.styled_action_button(
                        "triage:act:archive",
                        count_tag("Archive", "Archive", "dd"),
                        ButtonStyle::Danger,
                        None,
                        DemoMsg::ArchiveSelected,
                    ),
                    ui.action_button(
                        "triage:act:undo",
                        if compact { "Undo" } else { "Undo (u)" },
                        None,
                        DemoMsg::Undo,
                    ),
                ];
                let footer_actions = if width < 430. {
                    SableElement::grid(3, actions)
                } else {
                    SableElement::row(actions)
                };
                let (marked, hidden) = ui
                    .table_selection("triage")
                    .map_or((0, 0), |marks| (marks.matching.len(), marks.hidden.len()));
                let shown = ui.table_row_count("triage").unwrap_or(0);
                let filter = ui.table_filter("triage");
                let title = match filter {
                    Some(query) if width < 480. => format!("“{query}” · {shown}"),
                    Some(query) => format!("Pull requests matching “{query}” ({shown})"),
                    None => format!("Pull requests ({})", rows.len()),
                };
                let hint = match ui.current_row("triage") {
                    _ if marked + hidden > 0 => marks_hint(marked, hidden),
                    Some(id) if !ui.row_commands_available("triage") => {
                        format!("Buttons act on {id}")
                    }
                    _ if filter.is_some() => ":filter clear".to_owned(),
                    _ if compact => "x mark · o details".to_owned(),
                    _ => "v select · c cell · :filter".to_owned(),
                };
                SableElement::padded_fill(SableElement::fill_stack(vec![
                    ui.section_header(title, hint),
                    SableElement::panel_card(Some(chips), table, Some(footer_actions)),
                ]))
            }
            AppScreen::Configurator => {
                let compact = ui.pane_width() < 640.;
                let field = |name: &str, control: SableElement, hint: Option<&str>| {
                    if compact {
                        SableElement::field(name, hint, control)
                    } else {
                        SableElement::field_row(name, control, hint)
                    }
                };
                let controls = |items| {
                    if compact {
                        SableElement::stack(items)
                    } else {
                        SableElement::row(items)
                    }
                };
                let region_lbl = self.region_label();
                let env_rows: Vec<SableElement> = self
                    .env_vars
                    .iter()
                    .map(|ev| {
                        ui.editable_list_row(
                            format!("form:env:{}", ev.key),
                            format!("{} = {}", ev.key, ev.value),
                            YankPayload::inline(format!("{}={}", ev.key, ev.value)),
                            EditableRowActions {
                                on_activate: DemoMsg::LoadEnvVar(ev.key.clone()),
                                on_move_up: DemoMsg::MoveEnvVar(ev.key.clone(), -1),
                                on_move_down: DemoMsg::MoveEnvVar(ev.key.clone(), 1),
                                on_delete: DemoMsg::DeleteEnvVar(ev.key.clone()),
                            },
                        )
                    })
                    .collect();

                let spec_body = SableElement::stack(vec![
                    field(
                        "Service slug",
                        ui.vim_editor("form:slug", &self.form_slug)
                            .required()
                            .single_line(ui, "Service slug", DemoMsg::SetSlug),
                        None,
                    ),
                    field(
                        "Container image",
                        ui.vim_field(
                            "form:image",
                            "Container image",
                            &self.form_image,
                            false,
                            DemoMsg::SetImage,
                        ),
                        None,
                    ),
                    field(
                        "Target region",
                        ui.picker_trigger(
                            "form:region",
                            region_lbl,
                            YankPayload::inline(self.form_region_id.clone()),
                            DemoMsg::OpenRegionPicker,
                        ),
                        Some("Press RET or ,g to open searchable region picker"),
                    ),
                    field(
                        "Strategy",
                        ui.radio_group(
                            "form:strategy",
                            "Strategy",
                            &self.form_strategy,
                            &[
                                ("rolling", "Rolling"),
                                ("blue-green", "Blue/Green"),
                                ("canary", "Canary"),
                            ],
                            DemoMsg::SetStrategy,
                        ),
                        None,
                    ),
                    field(
                        "Traffic split",
                        ui.segmented(
                            "form:traffic",
                            "Traffic split",
                            &self.form_traffic,
                            &[
                                ("10%", "10%"),
                                ("25%", "25%"),
                                ("50%", "50%"),
                                ("100%", "100%"),
                            ],
                            DemoMsg::SetTraffic,
                        ),
                        None,
                    ),
                    field(
                        "Policies",
                        controls(vec![
                            ui.toggle(
                                "form:pdb_enabled",
                                "Autoscale replicas",
                                self.form_pdb_enabled,
                                DemoMsg::TogglePolicyPdb,
                            ),
                            ui.toggle(
                                "form:strict_tls",
                                "Pager alerts",
                                self.form_strict_tls,
                                DemoMsg::TogglePolicyTls,
                            ),
                            ui.toggle(
                                "form:auto_rollback",
                                "Canary auto-rollback",
                                self.form_auto_rollback,
                                DemoMsg::TogglePolicyRollback,
                            ),
                        ]),
                        None,
                    ),
                    field(
                        "Environment",
                        SableElement::stack(vec![
                            SableElement::stack(env_rows),
                            SableElement::row(vec![
                                SableElement::grow(ui.vim_field(
                                    "form:env-key",
                                    "Env Key",
                                    &self.env_staging_key,
                                    false,
                                    DemoMsg::SetEnvKey,
                                )),
                                SableElement::grow(ui.vim_field(
                                    "form:env-val",
                                    "Env Value",
                                    &self.env_staging_val,
                                    false,
                                    DemoMsg::SetEnvVal,
                                )),
                                ui.action_button(
                                    "form:env-add",
                                    "+ Stage (,e)",
                                    None,
                                    DemoMsg::AddEnvVar,
                                ),
                            ]),
                        ]),
                        Some("Enter loads a variable into the inputs"),
                    ),
                    field(
                        "Rollout notes",
                        ui.vim_field(
                            "form:notes",
                            "Rollout notes",
                            &self.form_notes,
                            true,
                            DemoMsg::SetNotes,
                        ),
                        Some(
                            "Embedded vim-engine-rs buffer: Enter types · e Vim Normal · yy copies",
                        ),
                    ),
                ]);

                let footer = controls(vec![
                    ui.submit_button("form:apply", "✓ Apply Release (,s)", DemoMsg::ApplyConfig),
                    ui.styled_button(
                        "form:yank",
                        "Yank Manifest (,y)",
                        ButtonStyle::Secondary,
                        YankPayload::structured(
                            "release.toml",
                            self.generated_toml(),
                            YankFormat::Plain,
                        ),
                        DemoMsg::YankManifest,
                    ),
                    ui.action_button("form:reset", "Reset (,r)", None, DemoMsg::ResetConfig),
                ]);

                SableElement::padded(SableElement::stack(vec![
                    ui.section_header(
                        "Release settings",
                        if compact {
                            "i edit · ,s apply"
                        } else {
                            "i edit · ,g region · ,s apply · ,y copy TOML"
                        },
                    ),
                    spec_body,
                    footer,
                ]))
            }
            AppScreen::Observability => {
                let cards: Vec<SableElement> = self
                    .service_cards
                    .iter()
                    .map(|card| {
                        let p99 = card.latency_ms.last().copied().unwrap_or(0.0);
                        let low = card.status.to_ascii_lowercase();
                        let tone = if low.contains("healthy") {
                            SableTone::Success
                        } else if low.contains("degraded") {
                            SableTone::Warning
                        } else {
                            SableTone::Danger
                        };
                        let yank = YankPayload::structured(
                            format!(
                                "{}: {} (p99 {:.0}ms, cpu {:.0}%)",
                                card.name, card.status, p99, card.cpu_pct
                            ),
                            json!({
                                "service": card.name,
                                "status": card.status,
                                "p99_ms": p99,
                                "cpu_pct": card.cpu_pct,
                                "replicas": card.replicas,
                                "restarts": card.restarts,
                            })
                            .to_string(),
                            YankFormat::Json,
                        );
                        let inspect_style = if self.focused_service == card.id {
                            ButtonStyle::Primary
                        } else {
                            ButtonStyle::Secondary
                        };
                        SableElement::card(
                            card.name,
                            SableElement::stack(vec![
                                SableElement::spread(
                                    SableElement::status(card.status, tone),
                                    SableElement::muted_text(format!(
                                        "CPU {:.0}% · {} replicas",
                                        card.cpu_pct, card.replicas
                                    )),
                                ),
                                SableElement::meter(card.cpu_pct, 100.0),
                                SableElement::spread(
                                    SableElement::muted_text(format!(
                                        "p99 {:.0}ms · {} restarts",
                                        p99, card.restarts
                                    )),
                                    SableElement::sparkline(card.latency_ms.clone(), tone),
                                ),
                                SableElement::row(vec![
                                    ui.styled_button(
                                        format!("obs:card:{}", card.id),
                                        "Select",
                                        inspect_style,
                                        yank,
                                        DemoMsg::FocusServiceCard(card.id),
                                    ),
                                    ui.action_button(
                                        format!("obs:restart:{}", card.id),
                                        "↻ Restart",
                                        None,
                                        DemoMsg::RestartService(card.id),
                                    ),
                                ]),
                            ]),
                            None,
                        )
                    })
                    .collect();

                let width = ui.pane_width();
                let columns = if width < 660. {
                    1
                } else if width < 930. {
                    2
                } else {
                    3
                };
                SableElement::padded(SableElement::stack(vec![
                    ui.section_header(
                        "Services",
                        if ui.viewport_height() < BOTTOM_HEIGHT {
                            "h/j/k/l move"
                        } else {
                            "h/j/k/l move · ,f errors"
                        },
                    ),
                    SableElement::grid(columns, cards),
                ]))
            }
            AppScreen::Review => {
                let item = self
                    .triage_items
                    .get(self.review_idx)
                    .or_else(|| self.triage_items.first());
                let (hdr, title, body_code) = match item {
                    Some(pr) => {
                        let mut lines = Vec::new();
                        for rep in 0..8 {
                            lines.push(format!("// chunk {}: {} ({})", rep + 1, pr.id, pr.branch));
                            for l in pr.diff.lines() {
                                lines.push(l.to_owned());
                            }
                            lines.push(String::new());
                        }
                        (self.review_title(pr), pr.title.clone(), lines.join("\n"))
                    }
                    None => ("RAPID REVIEW".into(), "Queue empty".into(), String::new()),
                };
                let actions = SableElement::row(vec![
                    ui.styled_action_button(
                        "review:approve",
                        "Approve",
                        ButtonStyle::Primary,
                        None,
                        DemoMsg::ReviewRate("approve"),
                    ),
                    ui.action_button(
                        "review:changes",
                        "Request changes",
                        None,
                        DemoMsg::ReviewRate("changes"),
                    ),
                    ui.action_button("review:skip", "Skip", None, DemoMsg::ReviewRate("skip")),
                ]);
                let scroll_body = ui.scroll_content(
                    "review-code",
                    SableElement::stack(vec![
                        SableElement::text(title),
                        SableElement::muted_text(self.review_record()),
                        SableElement::code_block_with_options(
                            "review-excerpt",
                            body_code,
                            CodeBlockOptions::new()
                                .title(
                                    item.map(|p| format!("{}.rs", p.service))
                                        .unwrap_or_else(|| "excerpt.rs".into()),
                                )
                                .first_line(96)
                                .mark_lines(98..=103)
                                .mark_lines(118..=120),
                        ),
                    ]),
                );
                SableElement::padded_fill(SableElement::fill_stack(vec![
                    ui.section_header(hdr, ""),
                    actions,
                    scroll_body,
                ]))
            }
        }
    }

    fn view_pane(
        &self,
        screen: Self::Screen,
        pane: PaneId,
        ui: &mut UiFrame<'_, Self::Msg>,
    ) -> Option<SableElement> {
        // Keep the primary workflow usable when there is no room for
        // previews. Split preferences survive the round trip to a larger window.
        match (screen, pane) {
            (_, PaneId::Sidebar) if ui.viewport_width() < 920. => None,
            (_, PaneId::Inspector) if ui.viewport_width() < 1200. => None,
            (_, PaneId::Bottom)
                if ui.viewport_height() < BOTTOM_HEIGHT && screen != AppScreen::Review =>
            {
                None
            }
            (AppScreen::Triage, PaneId::Sidebar) => {
                let mut items = vec![
                    ui.section_header("Filters", "Enter to filter"),
                    ui.tree_branch(
                        "tree:queues",
                        "Queues",
                        self.tree_queues_open,
                        DemoMsg::ToggleTreeBranch("queues"),
                    ),
                ];
                if self.tree_queues_open {
                    for (fid, lbl, cnt) in self.queue_counts() {
                        items.push(ui.tree_leaf_counted(
                            format!("tree:q:{fid}"),
                            "tree:queues",
                            lbl,
                            Some(cnt),
                            self.triage_filter == fid,
                            YankPayload::inline(fid),
                            DemoMsg::SetTriageFilter(fid.to_owned()),
                        ));
                    }
                }
                items.push(ui.tree_branch(
                    "tree:clusters",
                    "Clusters",
                    self.tree_clusters_open,
                    DemoMsg::ToggleTreeBranch("clusters"),
                ));
                if self.tree_clusters_open {
                    for cl in ["us-east-prod", "eu-west-stage"] {
                        items.push(ui.tree_leaf_counted(
                            format!("tree:cl:{cl}"),
                            "tree:clusters",
                            cl,
                            Some(self.count_matching(cl)),
                            self.triage_filter == cl,
                            YankPayload::inline(cl),
                            DemoMsg::SetTriageFilter(cl.to_owned()),
                        ));
                    }
                }
                items.push(ui.tree_branch(
                    "tree:services",
                    "Services",
                    self.tree_services_open,
                    DemoMsg::ToggleTreeBranch("services"),
                ));
                if self.tree_services_open {
                    for svc in [
                        "gateway-api",
                        "queue-worker",
                        "auth-edge",
                        "ledger-db",
                        "cache-cluster",
                    ] {
                        items.push(ui.tree_leaf_counted(
                            format!("tree:svc:{svc}"),
                            "tree:services",
                            svc,
                            Some(self.count_matching(svc)),
                            self.triage_filter == svc,
                            YankPayload::inline(svc),
                            DemoMsg::SetTriageFilter(svc.to_owned()),
                        ));
                    }
                }
                Some(SableElement::padded(SableElement::stack(items)))
            }
            (AppScreen::Triage, PaneId::Bottom) => {
                let pr = self.focused_triage_item(ui.current_row("triage"));
                let (hdr, patch) = match pr {
                    Some(p) => (
                        format!("UNIFIED DIFF · {} ({})", p.id, p.branch),
                        SableElement::diff(&p.diff),
                    ),
                    None => (
                        "UNIFIED DIFF".into(),
                        SableElement::muted_text("Choose a PR first"),
                    ),
                };
                Some(SableElement::padded_fill(SableElement::fill_stack(vec![
                    ui.section_header(hdr, "SPC w r + j/k resize height · SPC w s close"),
                    patch,
                ])))
            }
            (AppScreen::Triage, PaneId::Inspector) => {
                let pr = self.focused_triage_item(ui.current_row("triage"));
                let tab_btn = |ui: &mut UiFrame<'_, DemoMsg>,
                               id: &'static str,
                               lbl: &'static str,
                               active: bool| {
                    ui.styled_action_button(
                        format!("triage:insp:{id}"),
                        lbl,
                        if active {
                            ButtonStyle::Primary
                        } else {
                            ButtonStyle::Ghost
                        },
                        None,
                        DemoMsg::SetInspectorTab(id),
                    )
                };
                let content = match pr {
                    Some(p) => {
                        let tabs = SableElement::row(vec![
                            tab_btn(ui, "diff", "Diff", self.inspector_tab == "diff"),
                            tab_btn(ui, "json", "JSON Spec", self.inspector_tab == "json"),
                            tab_btn(ui, "checks", "Checks", self.inspector_tab == "checks"),
                        ]);
                        let yank_btn = ui.styled_button(
                            "triage:insp:yank",
                            "Yank Patch",
                            ButtonStyle::Ghost,
                            YankPayload::line(p.diff.clone()),
                            DemoMsg::YankInspectorPatch(p.diff.clone()),
                        );
                        let body = match self.inspector_tab {
                            "json" => SableElement::code_block(
                                format!("insp-json-{}", p.id),
                                serde_json::to_string_pretty(&p.spec).unwrap_or_default(),
                            ),
                            "checks" => SableElement::stack(vec![
                                SableElement::kv_row("PR", &p.id),
                                SableElement::kv_row("Branch", &p.branch),
                                SableElement::kv_row("Service", &p.service),
                                SableElement::kv_row("Cluster", &p.cluster),
                                SableElement::kv_row("Gate", p.status),
                                SableElement::kv_row("Review", approval(p)),
                            ]),
                            _ => SableElement::diff(&p.diff),
                        };
                        SableElement::stack(vec![
                            SableElement::spread(tabs, yank_btn),
                            body,
                            ui.action_button(
                                "triage:aside:inspect",
                                "Open Full Drawer (o)",
                                None,
                                DemoMsg::InspectPr(p.id.clone()),
                            ),
                        ])
                    }
                    None => SableElement::muted_text(NO_PR),
                };
                Some(SableElement::padded(SableElement::stack(vec![
                    ui.section_header(
                        pr.map_or("INSPECTOR".into(), |p| format!("INSPECTOR · {}", p.id)),
                        "o drawer · SPC w r resize",
                    ),
                    content,
                ])))
            }
            (AppScreen::Configurator, PaneId::Bottom) => {
                Some(SableElement::padded(SableElement::stack(vec![
                    ui.section_header("DRY-RUN RELEASE PLAN", "SPC w s toggle"),
                    SableElement::code_block(
                        "form-dry-run",
                        format!(
                            "Plan: deploy {} ({}) -> {} via {} ({} traffic)",
                            self.form_slug,
                            self.form_image,
                            self.form_region_id,
                            self.form_strategy,
                            self.form_traffic
                        ),
                    ),
                ])))
            }
            (AppScreen::Configurator, PaneId::Inspector) => {
                let reg0 = ui.unnamed_register();
                let reg_text = if reg0.is_empty() {
                    "(empty — try yy on a PR row or cell, then p in Service slug!)".to_owned()
                } else {
                    reg0.to_owned()
                };
                let toml = self.generated_toml();
                Some(SableElement::padded(SableElement::stack(vec![
                    ui.section_header("LIVE MANIFEST & SHARED REGISTER", "SPC w r resize"),
                    SableElement::card(
                        "Shared Register \"0 (cross-widget yank/paste)",
                        TypeStyle {
                            fit: TextFit::Clamp(3),
                            ..TypeStyle::new(TextRole::Caption)
                        }
                        .text(reg_text),
                        None,
                    ),
                    SableElement::code_block_titled("release.toml", toml.clone()),
                    ui.styled_button(
                        "form:insp:yank",
                        "Yank TOML",
                        ButtonStyle::Secondary,
                        YankPayload::structured("release.toml", toml, YankFormat::Plain),
                        DemoMsg::YankManifest,
                    ),
                ])))
            }
            (AppScreen::Observability, PaneId::Bottom) => {
                let spec = TableSpec::new(
                    "obs",
                    vec![
                        TableColumn::new("time", "Time", obs_time_cell)
                            .width(78.0)
                            .sortable(cmp_obs_time),
                        TableColumn::new("level", "Level", obs_level_cell)
                            .width(74.0)
                            .render(obs_level_render),
                        TableColumn::new("service", "Service", obs_service_cell)
                            .width(120.0)
                            .sortable(cmp_obs_svc),
                        TableColumn::new("message", "Event", obs_msg_cell),
                    ],
                );
                let rows = self.filtered_obs_logs();
                let top = SableElement::spread(
                    ui.toggle(
                        "obs:logs:filter",
                        "Warn/Error only (,f)",
                        self.obs_errors_only,
                        DemoMsg::ToggleObsErrors,
                    ),
                    SableElement::muted_text("SPC w s toggle · SPC w r + j/k resize height"),
                );
                Some(SableElement::padded_fill(SableElement::fill_stack(vec![
                    ui.section_header(
                        self.log_title(),
                        "/ search · :filter · V+RET select · C-k top",
                    ),
                    top,
                    ui.table(&spec, &rows, |row| DemoMsg::InspectLog(row.id.clone())),
                ])))
            }
            (AppScreen::Observability, PaneId::Inspector) => {
                let card = self
                    .service_cards
                    .iter()
                    .find(|c| c.id == self.focused_service)
                    .or_else(|| self.service_cards.first());
                let detail = match card {
                    Some(c) => {
                        let p99 = c.latency_ms.last().copied().unwrap_or(0.0);
                        let body_json = json!({
                            "node": c.name,
                            "status": c.status,
                            "p99_ms": p99,
                            "cpu_pct": c.cpu_pct,
                            "replicas": c.replicas,
                            "restarts": c.restarts,
                        })
                        .to_string();
                        SableElement::stack(vec![
                            SableElement::card(
                                "telemetry { 6 }",
                                SableElement::stack(vec![
                                    SableElement::kv_row("node", c.name),
                                    SableElement::kv_row("status", c.status),
                                    SableElement::kv_row("p99_ms", format!("{p99:.1}")),
                                    SableElement::kv_row("cpu_pct", format!("{:.0}%", c.cpu_pct)),
                                    SableElement::kv_row("replicas", c.replicas),
                                    SableElement::kv_row("restarts", c.restarts.to_string()),
                                ]),
                                None,
                            ),
                            ui.styled_button(
                                "obs:insp:yank",
                                "Yank Telemetry JSON (,y)",
                                ButtonStyle::Secondary,
                                YankPayload::structured(
                                    format!("telemetry:{}", c.name),
                                    body_json,
                                    YankFormat::Json,
                                ),
                                DemoMsg::YankTelemetry,
                            ),
                        ])
                    }
                    None => SableElement::muted_text("No service selected"),
                };
                Some(SableElement::padded(SableElement::stack(vec![
                    ui.section_header("NODE TELEMETRY", "SPC w v hide"),
                    detail,
                ])))
            }
            (AppScreen::Review, PaneId::Bottom) => {
                let item = self.reviewed()?;
                let note = self.review_notes.get(&item.id).map_or("", String::as_str);
                let id = item.id.clone();
                Some(SableElement::padded(SableElement::stack(vec![
                    ui.section_header(format!("NOTE ON {}", item.id), "Enter twice saves"),
                    ui.vim_field("review:note", "Review note", note, false, move |note| {
                        DemoMsg::ReviewSetNote(id.clone(), note)
                    }),
                ])))
            }
            (AppScreen::Configurator, PaneId::Main) => {
                Some(ui.scroll_area("settings", |ui| self.view(screen, ui)))
            }
            (AppScreen::Observability, PaneId::Main) => {
                Some(ui.scroll_area("services", |ui| self.view(screen, ui)))
            }
            (_, PaneId::Main) => Some(self.view(screen, ui)),
            _ => None,
        }
    }

    fn observe(&self) -> Value {
        let env_keys: Vec<&str> = self.env_vars.iter().map(|e| e.key.as_str()).collect();
        let approved_ids: Vec<&str> = self
            .triage_items
            .iter()
            .filter(|i| i.approved)
            .map(|i| i.id.as_str())
            .collect();
        json!({
            "triage_filter": self.triage_filter,
            "triage_visible_count": self.filtered_triage().len(),
            "form_region_id": self.form_region_id,
            "dialog_auto_rollback": self.dialog_auto_rollback,
            "dialog_canary_pct": self.dialog_canary_pct,
            "dialog_deploy_count": self.dialog_deploy_count,
            "obs_errors_only": self.obs_errors_only,
            "env_keys": env_keys,
            "approved_ids": approved_ids,
            "first_pr_title": self.triage_items.first().map(|i| i.title.as_str()).unwrap_or(""),
            "review_idx": self.review_idx,
            "review_rated_count": self.review_ratings.len(),
            "review_last_rating": self.review_ratings.last().map(|(_, v)| *v),
            "review_notes": self.review_notes,
        })
    }
}

const BOTTOM_HEIGHT: f32 = 620.;
const NO_PR: &str = "Choose a PR first";

fn name_prs(ids: &[String]) -> String {
    match ids {
        [] => "no PRs".into(),
        [id] => id.clone(),
        ids => format!("{} PRs", ids.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::DemoApp;
    use sable::testkit::ShellTestHarness;

    #[test]
    fn main_workflows_survive_a_short_window_and_return_to_wide() {
        let mut h = ShellTestHarness::new(DemoApp::default());
        for (keys, id) in [
            ("space 1", "triage:row:PR-418"),
            ("space 2", "form:slug"),
            ("space 3", "obs:card:gateway"),
            ("space 4", "review:approve"),
        ] {
            h.dispatch_key_tokens(keys);
            for (w, hgt) in [(400., 360.), (640., 360.), (980., 660.), (1440., 900.)] {
                h.resize(w, hgt);
                let obs = h.observe();
                assert_eq!(obs.focused_id, id);
                assert_eq!(obs.sidebar_visible, keys == "space 1" && w >= 920.);
                assert_eq!(obs.aside_visible, keys != "space 4" && w >= 1200.);
                assert_eq!(obs.bottom_split_visible, keys == "space 3" && hgt >= 620.);
                h.assert_target_visible(id);
                h.assert_target_visible("nav:btn:help");
                h.assert_invariants(keys);
            }
        }
    }

    #[test]
    fn environment_fields_show_the_variable_being_edited() {
        for (w, height) in [(1440., 840.), (900., 630.)] {
            let mut h = ShellTestHarness::with_viewport(DemoApp::default(), w, height);
            h.dispatch_key_tokens("space 2");
            for id in ["form:env-key", "form:env-val"] {
                assert!(h.target_bounds(id).w > 120., "{id} at {w}");
            }
            h.assert_invariants("environment");
        }
    }

    #[test]
    fn a_toolbar_click_acts_on_the_row_it_followed() {
        let ids = |h: &mut ShellTestHarness<DemoApp>| {
            h.read_app(|a| {
                a.triage_items
                    .iter()
                    .map(|i| i.id.clone())
                    .collect::<Vec<_>>()
            })
        };
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 1440., 840.);
        let before = ids(&mut h);
        h.click_target("triage:row:PR-427");
        h.click_target("triage:act:archive");
        assert_eq!(h.observe().status_msg, "Archived PR-427 (u to undo)");
        let mut rest = before.clone();
        rest.retain(|id| id != "PR-427");
        assert_eq!(ids(&mut h), rest);
        h.dispatch_key_tokens("u");
        assert_eq!(ids(&mut h), before);

        h.click_target("triage:row:PR-425");
        h.click_target("triage:act:deploy");
        assert!(h.region_text("confirm:summary").contains("PR-425"));
        assert!(h.screen_text().contains("a/src/shard.rs"));
        h.dispatch_key_tokens("escape");

        h.click_target("triage:row:PR-425");
        h.click_target("triage:act:approve");
        h.dispatch_app_msg(crate::DemoMsg::ArchiveKeys(vec!["PR-425".into()]));
        let left = ids(&mut h);
        h.dispatch_app_msg(crate::DemoMsg::ApproveSelected);
        assert_eq!(h.observe().status_msg, "Choose a PR first");
        assert_eq!(ids(&mut h), left);

        h.dispatch_key_tokens(": f i l t e r space c a c h e enter");
        h.click_target("triage:act:approve");
        assert!(h.observe().status_msg.starts_with("Approved PR-"));
        h.assert_invariants("filtered toolbar");
    }

    fn wide() -> ShellTestHarness<DemoApp> {
        ShellTestHarness::with_viewport(DemoApp::default(), 1440., 840.)
    }

    #[test]
    fn a_cancelled_search_leaves_the_toolbar_on_the_same_row() {
        let mut h = wide();
        h.click_target("triage:row:PR-425");
        h.click_target("triage:act:rerun");
        h.dispatch_key_tokens("/ b l o o m");
        h.dispatch_key_tokens("escape enter");
        assert_eq!(h.observe().status_msg, "Re-running CI for PR-425");
        h.dispatch_key_tokens("g g");
        h.dispatch_key_tokens("/ b l o o m enter");
        let found = h.observe().focused_id.replace("triage:row:", "");
        assert_ne!(found, "PR-418");
        h.click_target("triage:act:rerun");
        assert_eq!(h.observe().status_msg, format!("Re-running CI for {found}"));
    }

    #[test]
    fn reading_the_patch_keeps_the_pull_request() {
        let mut h = wide();
        h.click_target("triage:row:PR-421");
        let shown = h.screen_text();
        h.dispatch_key_tokens("ctrl-t");
        assert_eq!(h.observe().mode_badge, "TEXT");
        assert_eq!(h.screen_text(), shown);
    }

    #[test]
    fn buttons_stay_put_and_act_on_the_marks_that_are_showing() {
        let mut h = wide();
        let undo = h.target_bounds("triage:act:undo");
        h.click_target("triage:row:PR-425");
        h.dispatch_key_tokens("x");
        assert_eq!(h.target_bounds("triage:act:undo"), undo);
        h.click_target("triage:chip:review");
        h.click_target("triage:row:PR-421");
        h.click_target("triage:act:archive");
        assert_eq!(h.observe().status_msg, "No marked rows in this view");
        h.click_target("triage:row:PR-421");
        h.dispatch_key_tokens("d d");
        assert_eq!(h.observe().status_msg, "No marked rows in this view");
        assert!(h.has_target("triage:row:PR-421"));
        assert_eq!(h.observe().selection_counts["triage"], 1);
        h.click_target("triage:chip:ready");
        assert!(h.screen_text().contains("Choose a PR first"));
        assert!(!h.has_target("triage:insp:yank"));
    }

    #[test]
    fn a_review_note_takes_the_first_letters_and_stays_with_its_pull_request() {
        let mut h = wide();
        h.dispatch_key_tokens("space 4 n");
        assert!(h.observe().status_msg.starts_with("Enter done"));
        h.dispatch_key_tokens("k e y s");
        assert_eq!(h.observe().mode_badge, "INSERT");
        h.click_target("review:approve");
        let app = h.observe().app;
        assert_eq!(app["review_notes"]["PR-418"], "keys");
        assert_eq!(app["review_rated_count"], 1);
        h.dispatch_key_tokens("n");
        assert!(h.has_target("review:note"));
        h.dispatch_key_tokens("escape escape");
        assert_eq!(
            h.observe().app["review_notes"].as_object().unwrap().len(),
            1
        );
    }

    #[test]
    fn each_review_starts_at_the_top_and_survives_archiving() {
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 900., 630.);
        h.dispatch_key_tokens("space 4 shift-j shift-j shift-j");
        assert!(h.observe().content_scroll["review-code"].offset_px > 0.);
        h.dispatch_key_tokens("a");
        assert_eq!(h.observe().content_scroll["review-code"].offset_px, 0.);
        for _ in 0..9 {
            h.dispatch_key_tokens("s");
        }
        let ids: Vec<String> =
            h.read_app(|a| a.triage_items[..5].iter().map(|i| i.id.clone()).collect());
        let (last, next) = h.read_app(|a| {
            let at = a.review_idx;
            (
                a.triage_items[at].id.clone(),
                a.triage_items[at + 1].id.clone(),
            )
        });
        h.dispatch_app_msg(crate::DemoMsg::ArchiveKeys(ids));
        assert_eq!(h.read_app(|a| a.reviewed().unwrap().id.clone()), last);
        h.dispatch_app_msg(crate::DemoMsg::ArchiveKeys(vec![last]));
        assert_eq!(h.read_app(|a| a.reviewed().unwrap().id.clone()), next);
        h.dispatch_app_msg(crate::DemoMsg::Undo);
        h.dispatch_app_msg(crate::DemoMsg::Undo);
        assert_eq!(h.read_app(|a| a.triage_items.len()), 22);
    }

    #[test]
    fn a_moved_variable_keeps_focus_and_reset_restores_the_form() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2");
        h.click_target("form:env:RUST_LOG");
        h.dispatch_key_tokens("alt-j alt-j");
        assert_eq!(h.observe().focused_id, "form:env:RUST_LOG");
        assert_eq!(h.observe().app["env_keys"][2], "RUST_LOG");
        h.dispatch_key_tokens("d d");
        assert!(!h.has_target("form:env:RUST_LOG"));
        h.dispatch_app_msg(crate::DemoMsg::TogglePolicyRollback);
        h.dispatch_key_tokens(", r");
        h.read_app(|a| {
            let fresh = DemoApp::default();
            assert_eq!(a.generated_toml(), fresh.generated_toml());
            assert_eq!(a.env_staging_key, fresh.env_staging_key);
            assert_eq!(a.env_staging_val, fresh.env_staging_val);
        });
    }

    #[test]
    fn apply_names_the_service_and_the_region() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2 , s");
        let (slug, region) = h.read_app(|a| (a.form_slug.clone(), a.form_region_id.clone()));
        let status = h.observe().status_msg;
        assert!(
            status.contains(&slug) && status.contains(&region),
            "{status}"
        );
    }

    #[test]
    fn a_pane_that_cannot_open_says_so() {
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 640., 360.);
        for keys in ["space 3 space w s", ", f", "space w s"] {
            h.dispatch_key_tokens(keys);
            assert_eq!(h.observe().status_msg, "No lower pane at this window size");
        }
        h.dispatch_key_tokens("space 1 space w b");
        assert_eq!(h.observe().status_msg, "No side pane at this window size");
        h.resize(1440., 840.);
        h.dispatch_key_tokens("space 3 , f");
        assert_eq!(h.observe().status_msg, "Showing all logs");
        h.dispatch_key_tokens("space w s");
        assert_eq!(h.observe().status_msg, "Lower pane closed");
        h.dispatch_key_tokens("space w m space w s");
        assert_eq!(h.observe().status_msg, "Lower pane open");
    }

    #[test]
    fn a_smaller_window_does_not_swallow_resize_steps() {
        let mut h = wide();
        h.dispatch_key_tokens("space w s space w r k k k k k k k k");
        h.resize(900., 630.);
        let row = h.target_bounds("triage:act:undo").y;
        h.dispatch_key_tokens("j");
        assert!(h.target_bounds("triage:act:undo").y > row + 10.);
    }

    #[test]
    fn a_cluster_filter_lists_only_that_cluster() {
        let mut h = wide();
        h.click_target("tree:cl:us-east-prod");
        assert!(h.has_target("triage:row:PR-418"));
        h.read_app(|a| {
            let rows = a.filtered_triage();
            assert!(rows.iter().all(|i| i.cluster.contains("prod")));
        });
    }

    #[test]
    fn the_problem_filter_keeps_warnings() {
        let mut h = wide();
        h.dispatch_key_tokens("space 3 , f");
        h.read_app(|a| {
            let levels: Vec<_> = a
                .filtered_obs_logs()
                .iter()
                .map(|r| r.cell_value(1))
                .collect();
            assert!(levels.iter().any(|l| l == "WARN"), "{levels:?}");
            assert!(levels.iter().all(|l| l != "INFO"), "{levels:?}");
        });
    }

    #[test]
    fn a_second_press_releases_a_filter() {
        let mut h = wide();
        for expected in ["review", "all"] {
            h.click_target("triage:chip:review");
            assert_eq!(h.observe().app["triage_filter"], expected);
        }
    }

    #[test]
    fn deploying_marks_names_and_releases_every_one() {
        let mut h = wide();
        for id in ["PR-425", "PR-421"] {
            h.click_target(&format!("triage:row:{id}"));
            h.dispatch_key_tokens("x");
        }
        h.click_target("triage:act:deploy");
        let text = h.region_text("confirm:summary");
        assert!(text.contains("PR-425") && text.contains("PR-421"), "{text}");
        h.click_target("confirm:accept");
        assert_eq!(h.observe().selection_counts["triage"], 0);
    }

    #[test]
    fn copied_toml_keeps_each_switch_under_its_own_name() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2");
        h.click_target("form:strict_tls");
        h.dispatch_key_tokens(", y");
        let toml = h.clipboard_text().unwrap();
        assert!(toml.contains("canary_rollback = true"), "{toml}");
        assert!(toml.contains("pager_alerts = false"), "{toml}");
        assert!(toml.contains("autoscale = true"), "{toml}");
    }

    #[test]
    fn a_blank_title_keeps_the_old_one() {
        let mut h = wide();
        let before = h.read_app(|a| a.triage_items[0].title.clone());
        h.dispatch_app_msg(crate::DemoMsg::RenamePrTitle("PR-418".into(), "  ".into()));
        assert_eq!(h.read_app(|a| a.triage_items[0].title.clone()), before);
        h.dispatch_app_msg(crate::DemoMsg::RenamePrTitle(
            "PR-418".into(),
            "  Rotate keys ".into(),
        ));
        h.read_app(|a| assert_eq!(a.triage_items[0].title, "Rotate keys"));
    }

    #[test]
    fn saving_an_existing_variable_replaces_its_value() {
        let mut h = wide();
        h.dispatch_app_msg(crate::DemoMsg::SetEnvKey("RUST_LOG".into()));
        h.dispatch_app_msg(crate::DemoMsg::SetEnvVal("trace".into()));
        h.dispatch_key_tokens("space 2 , e");
        h.read_app(|a| {
            let values: Vec<_> = a
                .env_vars
                .iter()
                .filter(|e| e.key == "RUST_LOG")
                .map(|e| e.value.as_str())
                .collect();
            assert_eq!(values, ["trace"]);
        });
    }

    #[test]
    fn clearing_a_review_note_removes_it() {
        let mut h = wide();
        h.dispatch_key_tokens("space 4 n k escape escape");
        assert_eq!(h.observe().app["review_notes"]["PR-418"], "k");
        h.dispatch_key_tokens("n ctrl-u escape escape");
        assert_eq!(h.observe().app["review_notes"], serde_json::json!({}));
    }

    #[test]
    fn approving_twice_from_the_drawer_stays_approved() {
        let mut h = wide();
        h.dispatch_app_msg(crate::DemoMsg::InspectPr("PR-419".into()));
        for _ in 0..2 {
            h.dispatch_app_msg(crate::DemoMsg::ApproveDrawerPr("PR-419".into()));
            assert_eq!(h.target_label("drawer:act:primary"), "Approved");
            assert!(h.read_app(|a| {
                a.triage_items
                    .iter()
                    .any(|i| i.id == "PR-419" && i.approved)
            }));
        }
    }

    #[test]
    fn copied_telemetry_has_the_latest_latency() {
        let mut h = wide();
        h.dispatch_key_tokens("space 3 , y");
        let copied: serde_json::Value = serde_json::from_str(&h.clipboard_text().unwrap()).unwrap();
        let latest = h.read_app(|a| *a.service_cards[0].latency_ms.last().unwrap());
        assert_eq!(copied["p99_ms"], serde_json::json!(latest));
    }

    #[test]
    fn the_region_picker_opens_on_the_chosen_region() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2 , g f r a n k enter");
        let chosen = h.observe().app["form_region_id"].clone();
        assert_ne!(chosen, "us-east-1");
        h.dispatch_key_tokens(", g enter");
        assert_eq!(h.observe().app["form_region_id"], chosen);
    }

    #[test]
    fn returning_to_a_pane_returns_to_its_row() {
        let mut h = wide();
        h.click_target("triage:row:PR-421");
        h.dispatch_key_tokens("ctrl-l");
        assert!(h.observe().focused_id.starts_with("triage:insp:"));
        h.dispatch_key_tokens("ctrl-h");
        assert_eq!(h.observe().focused_id, "triage:row:PR-421");
    }

    #[test]
    fn opposite_pane_keys_return_to_the_control_they_left() {
        for (w, height) in [(1440., 840.), (1000., 630.), (320., 360.)] {
            let mut h = ShellTestHarness::with_viewport(DemoApp::default(), w, height);
            h.dispatch_key_tokens("space 2");
            h.click_target("form:slug");
            h.dispatch_key_tokens("escape escape");
            for keys in ["escape", "8 j"] {
                h.dispatch_key_tokens(keys);
                let id = h.observe().focused_id;
                h.dispatch_key_tokens("ctrl-k");
                assert_ne!(h.observe().focused_id, id);
                h.dispatch_key_tokens("ctrl-j");
                assert_eq!(h.observe().focused_id, id, "{w}");
            }
        }
        let mut h = wide();
        h.dispatch_key_tokens("space 3 ctrl-j j j");
        let log = h.observe().focused_id;
        h.dispatch_key_tokens("ctrl-l");
        assert_ne!(h.observe().focused_id, log);
        h.dispatch_key_tokens("ctrl-h");
        assert_eq!(h.observe().focused_id, log);
    }

    #[test]
    fn the_chosen_canary_share_is_deployed() {
        let mut h = wide();
        h.click_target("triage:row:PR-425");
        h.dispatch_key_tokens(", d");
        h.click_target("canary_pct:50%");
        h.click_target("auto_rollback");
        h.dispatch_key_tokens("y y");
        let shown = h.clipboard_text().unwrap();
        assert!(shown.ends_with("=false"), "{shown}");
        h.click_target("confirm:accept");
        let status = h.observe().status_msg;
        assert!(status.contains("canary=50%"), "{status}");
    }

    #[test]
    fn the_second_variable_can_move_to_the_top() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2");
        let second = h.read_app(|a| a.env_vars[1].key.clone());
        h.click_target(&format!("form:env:{second}"));
        h.dispatch_key_tokens("alt-k");
        h.read_app(|a| assert_eq!(a.env_vars[0].key, second));
        assert_eq!(h.observe().focused_id, format!("form:env:{second}"));
        h.dispatch_key_tokens("alt-j");
        h.read_app(|a| assert_eq!(a.env_vars[1].key, second));
        h.resize(900., 360.);
        let before = h.observe();
        h.dispatch_key_tokens("shift-j");
        h.read_app(|a| assert_eq!(a.env_vars[1].key, second));
        let after = h.observe();
        assert!(
            after
                .content_scroll
                .iter()
                .any(|(id, scroll)| scroll.offset_px > before.content_scroll[id].offset_px)
        );
    }

    #[test]
    fn ages_sort_by_time() {
        let mut h = wide();
        h.click_target("triage:col:age");
        let shown = h.observe().target_bounds;
        let mut rows: Vec<(f32, u32)> = h.read_app(|a| {
            a.triage_items
                .iter()
                .filter_map(|i| {
                    let row = shown.get(&format!("triage:row:{}", i.id))?;
                    Some((row.bounds.y, i.age_mins))
                })
                .collect()
        });
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(rows.len() > 3 && rows.is_sorted_by_key(|r| r.1), "{rows:?}");
    }

    #[test]
    fn selecting_a_service_names_it_as_the_card_does() {
        let mut h = wide();
        h.dispatch_key_tokens("space 3");
        h.click_target("obs:card:postgres");
        let status = h.observe().status_msg;
        assert!(status.starts_with("Selected ledger-db"), "{status}");
    }

    #[test]
    fn pane_keys_follow_the_layout_and_stop_at_its_edge() {
        use sable::prelude::PaneId;
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 1100., 700.);
        let row = h.observe().focused_id;
        h.dispatch_key_tokens("ctrl-j");
        assert_eq!(h.observe().focused_id, row);
        h.dispatch_key_tokens("space w s ctrl-j");
        assert_eq!(h.observe().focused_id, row);
        for (key, pane) in [
            ("ctrl-k", PaneId::Toolbar),
            ("ctrl-j", PaneId::Main),
            ("ctrl-h", PaneId::Sidebar),
            ("ctrl-h", PaneId::Sidebar),
            ("ctrl-l", PaneId::Main),
        ] {
            h.dispatch_key_tokens(key);
            assert_eq!(h.observe().active_pane, pane, "{key}");
        }
        let mut h = wide();
        h.dispatch_key_tokens("space 3 ctrl-j");
        let log = h.observe();
        assert_eq!(log.active_pane, PaneId::Bottom);
        h.dispatch_key_tokens("ctrl-h");
        assert_eq!(h.observe().focused_id, log.focused_id);
        h.dispatch_key_tokens("ctrl-k");
        assert_eq!(h.observe().active_pane, PaneId::Main);
    }

    #[test]
    fn telemetry_follows_the_restarted_service() {
        let mut h = wide();
        h.dispatch_key_tokens("space 3");
        h.click_target("obs:restart:worker");
        h.dispatch_key_tokens(", y");
        assert!(h.clipboard_text().unwrap().contains("worker"));
    }

    #[test]
    fn the_previous_review_opens_at_its_top() {
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 900., 630.);
        h.dispatch_key_tokens("space 4 a shift-j shift-j shift-j");
        assert!(h.observe().content_scroll["review-code"].offset_px > 0.);
        h.dispatch_key_tokens("backspace");
        assert_eq!(h.observe().content_scroll["review-code"].offset_px, 0.);
    }

    #[test]
    fn a_corrected_review_note_replaces_the_old_one() {
        let mut h = wide();
        h.dispatch_key_tokens("space 4 n o k escape escape");
        h.dispatch_key_tokens("n ctrl-u n o escape escape");
        h.read_app(|a| assert_eq!(a.review_notes["PR-418"], "no"));
    }

    #[test]
    fn undo_restores_the_order_of_a_batch() {
        let mut h = wide();
        let order = |h: &mut ShellTestHarness<DemoApp>| -> Vec<String> {
            h.read_app(|a| a.triage_items.iter().map(|i| i.id.clone()).collect())
        };
        let before = order(&mut h);
        for id in [&before[1], &before[3]] {
            h.click_target(&format!("triage:row:{id}"));
            h.dispatch_key_tokens("x");
        }
        h.dispatch_key_tokens("d d");
        assert_eq!(order(&mut h).len(), before.len() - 2);
        h.dispatch_key_tokens("u");
        assert_eq!(order(&mut h), before);
    }

    #[test]
    fn reset_restores_the_traffic_split() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2");
        h.click_target("form:traffic:50%");
        h.read_app(|a| assert_eq!(a.form_traffic, "50%"));
        h.dispatch_key_tokens(", r");
        h.read_app(|a| assert_eq!(a.form_traffic, "25%"));
    }

    #[test]
    fn each_drawer_opens_on_its_overview() {
        let mut h = wide();
        h.dispatch_app_msg(crate::DemoMsg::InspectPr("PR-419".into()));
        h.click_target("drawer:tab:diff");
        h.read_app(|a| assert_eq!(a.drawer_tab, "diff"));
        h.dispatch_key_tokens("escape");
        h.dispatch_app_msg(crate::DemoMsg::InspectPr("PR-421".into()));
        h.read_app(|a| assert_eq!(a.drawer_tab, "overview"));
    }

    #[test]
    fn a_saved_variable_empties_the_fields_for_the_next() {
        let mut h = wide();
        h.dispatch_app_msg(crate::DemoMsg::SetEnvKey("RETRIES".into()));
        h.dispatch_app_msg(crate::DemoMsg::SetEnvVal("3".into()));
        h.dispatch_app_msg(crate::DemoMsg::AddEnvVar);
        h.read_app(|a| {
            assert_eq!(a.env_vars.last().unwrap().value, "3");
            assert!(a.env_staging_key.is_empty() && a.env_staging_val.is_empty());
        });
    }

    #[test]
    fn a_deploy_takes_every_marked_pull_request() {
        let mut h = wide();
        let ids: Vec<String> = h.read_app(|a| {
            a.triage_items
                .iter()
                .take(5)
                .map(|i| i.id.clone())
                .collect()
        });
        for id in &ids {
            h.click_target(&format!("triage:row:{id}"));
            h.dispatch_key_tokens("x");
        }
        h.dispatch_key_tokens(", d");
        h.read_app(|a| assert_eq!(a.deploy_ids, ids));
    }

    #[test]
    fn undo_keeps_the_pull_request_under_review() {
        let mut h = wide();
        let ids: Vec<String> =
            h.read_app(|a| a.triage_items.iter().map(|i| i.id.clone()).collect());
        h.dispatch_app_msg(crate::DemoMsg::ArchiveKeys(vec![ids[0].clone()]));
        let reviewed = |h: &mut ShellTestHarness<DemoApp>| {
            h.read_app(|a| a.triage_items[a.review_idx].id.clone())
        };
        let before = reviewed(&mut h);
        h.dispatch_app_msg(crate::DemoMsg::Undo);
        assert_eq!(reviewed(&mut h), before);
    }

    #[test]
    fn copying_the_manifest_leaves_its_button_in_place() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2 space w l");
        assert_eq!(h.observe().focused_id, "form:insp:yank");
        let before = h.assert_target_visible("form:insp:yank");
        h.dispatch_key_tokens("enter");
        let after = h.assert_target_visible("form:insp:yank");
        assert!((after.y - before.y).abs() < 60.);
        h.assert_invariants("after copying the manifest");
    }

    #[test]
    fn a_filter_shows_its_first_result_in_full() {
        for keys in ["j", "j j", "x"] {
            let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 320., 360.);
            h.dispatch_key_tokens(keys);
            h.click_target("triage:chip:review");
            let first = h.read_app(|a| a.filtered_triage()[0].id.clone());
            h.assert_target_visible(&format!("triage:row:{first}"));
        }
    }

    #[test]
    fn a_row_key_on_a_button_asks_for_a_row() {
        for keys in ["o", "d d"] {
            let mut h = wide();
            h.click_target("triage:row:PR-421");
            h.click_target("triage:act:approve");
            h.dispatch_key_tokens(keys);
            assert_eq!(h.observe().status_msg, "Focus a row first", "{keys}");
            assert!(h.has_target("triage:row:PR-421"));
            assert!(h.observe().overlay_stack.is_empty());
        }
    }

    #[test]
    fn a_release_needs_a_service_name() {
        for name in ["", "space space "] {
            let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 320., 360.);
            h.dispatch_key_tokens(&format!("space 2 i ctrl-u {name}escape escape , s"));
            assert_eq!(h.observe().status_msg, "Enter a service name");
            assert_eq!(h.observe().focused_id, "form:slug");
        }
    }

    #[test]
    fn reset_restores_the_rollout_notes() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2");
        let before = h.read_app(|a| a.form_notes.clone());
        h.dispatch_app_msg(crate::DemoMsg::SetNotes("later".into()));
        h.dispatch_key_tokens(", r");
        h.read_app(|a| assert_eq!(a.form_notes, before));
    }

    #[test]
    fn choosing_a_region_keeps_the_traffic_split() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2");
        h.click_target("form:traffic:50%");
        h.dispatch_key_tokens(", g f r a n k enter");
        h.read_app(|a| assert_eq!(a.form_traffic, "50%"));
    }

    #[test]
    fn selecting_a_service_changes_what_is_copied() {
        let mut h = wide();
        h.dispatch_key_tokens("space 3");
        h.click_target("obs:card:worker");
        h.dispatch_key_tokens(", y");
        assert!(h.clipboard_text().unwrap().contains("worker"));
        let restarts = |h: &mut ShellTestHarness<DemoApp>| {
            h.read_app(|a| {
                let card = a.service_cards.iter().find(|c| c.id == "worker");
                card.unwrap().restarts
            })
        };
        let before = restarts(&mut h);
        h.click_target("obs:restart:worker");
        assert_eq!(restarts(&mut h), before + 1);
    }

    #[test]
    fn skipping_reaches_the_last_pull_request() {
        let mut h = wide();
        h.dispatch_key_tokens("space 4");
        let last = h.read_app(|a| a.triage_items.len() - 1);
        for _ in 0..last {
            h.dispatch_key_tokens("s");
        }
        h.read_app(|a| assert_eq!(a.review_idx, last));
    }

    #[test]
    fn saving_a_review_note_closes_its_pane() {
        let mut h = wide();
        h.dispatch_key_tokens("space 4 n");
        assert!(h.observe().bottom_split_visible);
        h.dispatch_key_tokens("o k escape escape");
        assert!(!h.observe().bottom_split_visible);
    }

    #[test]
    fn a_restart_names_the_service_on_its_card() {
        let mut h = wide();
        h.dispatch_key_tokens("space 3");
        h.click_target("obs:restart:postgres");
        assert_eq!(h.observe().status_msg, "Restarting ledger-db (rolling)");
    }

    #[test]
    fn the_diff_pane_asks_for_a_choice() {
        let mut h = wide();
        h.click_target("triage:chip:review");
        h.dispatch_key_tokens("space w s");
        assert!(h.screen_text().matches("Choose a PR first").count() >= 2);
    }

    #[test]
    fn focus_leaves_the_inspector_with_the_last_row() {
        for keys in [": f i l t e r space z z z enter", "/ z z z escape"] {
            let mut h = wide();
            h.click_target("triage:insp:checks");
            h.dispatch_key_tokens(keys);
            h.assert_invariants(keys);
        }
        let mut h = wide();
        h.click_target("triage:chip:failing");
        h.assert_invariants("no chosen row");
        assert!(!h.has_target("triage:insp:checks"));
    }

    #[test]
    fn commands_refuse_a_variable_that_scrolled_away() {
        for (w, height) in [(640., 360.), (400., 520.), (320., 360.)] {
            for (key, status) in [("d", "delete"), ("y", "copy")] {
                let mut h = ShellTestHarness::with_viewport(DemoApp::default(), w, height);
                h.dispatch_key_tokens("space 2 / m a x _ enter");
                h.dispatch_key_tokens(key);
                h.scroll_at(w / 2., height / 2., 0., 2000.);
                h.dispatch_key_tokens(key);
                let state = h.observe();
                assert_eq!(
                    state.status_msg,
                    format!("Press again to {status} · Focus restored"),
                    "{w}"
                );
                assert_eq!(state.focused_id, "form:env:MAX_CONCURRENCY", "{w} {key}");
                assert!(h.has_target("form:env:MAX_CONCURRENCY"));
                h.assert_target_visible("form:env:MAX_CONCURRENCY");
            }
        }
    }

    #[test]
    fn deploying_the_marks_in_view_keeps_the_hidden_ones() {
        let mut h = wide();
        h.click_target("triage:row:PR-425");
        h.dispatch_key_tokens("x");
        h.click_target("triage:chip:review");
        h.click_target("triage:row:PR-421");
        h.dispatch_key_tokens("x , d l enter");
        assert!(h.observe().status_msg.starts_with("Deployed PR-421 "));
        assert_eq!(h.observe().selection_counts["triage"], 1);
    }

    #[test]
    fn going_back_in_rapid_review_shows_the_saved_rating_and_note() {
        for (key, rating) in [
            ("a", "Approved"),
            ("r", "Changes requested"),
            ("s", "Skipped"),
        ] {
            let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 320., 360.);
            h.dispatch_key_tokens("space 4 s");
            assert!(h.screen_text().contains("Not rated yet"));
            h.dispatch_key_tokens("n c h e c k enter enter");
            h.dispatch_key_tokens(key);
            assert!(h.screen_text().contains("Not rated yet"), "{key}");
            assert!(!h.screen_text().contains("Note: check"), "{key}");
            h.dispatch_key_tokens("backspace");
            let text = h.screen_text();
            assert!(text.contains(&format!("{rating} · Note: check")), "{text}");
        }
    }

    #[test]
    fn delete_on_a_column_header_asks_for_a_row() {
        let mut h = wide();
        h.click_target("triage:row:PR-421");
        h.dispatch_key_tokens("g g k");
        assert!(!h.observe().focused_id.starts_with("triage:row:"));
        h.dispatch_key_tokens("d d");
        assert_eq!(h.observe().status_msg, "Focus a row first");
    }

    #[test]
    fn holding_a_rating_key_rates_one_pull_request() {
        let mut h = ShellTestHarness::new(DemoApp::default());
        h.dispatch_key_tokens("space 4");
        assert_eq!(h.observe().mode_kind, "Capture");
        h.dispatch_key_tokens("a");
        let one = h.observe().app;
        for _ in 0..4 {
            h.repeat_key("a");
        }
        assert_eq!(h.observe().app, one);
        h.dispatch_key_tokens("a");
        assert_ne!(h.observe().app, one);
    }

    #[test]
    fn deleting_the_last_variable_keeps_focus_in_the_list() {
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 1440., 840.);
        h.dispatch_key_tokens("space 2");
        h.click_target("form:env:MAX_CONCURRENCY");
        h.dispatch_key_tokens("d d");
        assert_eq!(h.observe().focused_id, "form:env:UPSTREAM_ENDPOINT");
    }

    #[test]
    fn editing_a_title_does_not_move_the_table() {
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 1440., 840.);
        h.dispatch_key_tokens("j w w");
        let next = h.target_bounds("triage:row:PR-421");
        h.dispatch_key_tokens("e");
        assert_eq!(h.observe().mode_badge, "CELL·VIM");
        assert_eq!(h.target_bounds("triage:row:PR-421"), next);
        h.dispatch_key_tokens("escape");
        assert_eq!(h.target_bounds("triage:row:PR-421"), next);
    }

    #[test]
    fn a_retyped_title_repeats_on_the_next_pull_request_only() {
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 1440., 840.);
        let titles = |h: &mut ShellTestHarness<DemoApp>| -> Vec<String> {
            h.read_app(|a| a.triage_items.iter().map(|i| i.title.clone()).collect())
        };
        let mut expected = titles(&mut h);
        h.dispatch_key_tokens("w w c c shift-f i x enter j .");
        expected[0] = "Fix".into();
        expected[1] = "Fix".into();
        assert_eq!(titles(&mut h), expected);
    }

    #[test]
    fn growing_the_lower_pane_leaves_the_focused_row_readable() {
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 900., 630.);
        h.dispatch_key_tokens("space w s space w r k k k k k k");
        assert!(h.observe().status_msg.contains("half"));
        h.assert_target_visible("triage:row:PR-418");
        h.assert_invariants("lower pane at its limit");
        h.dispatch_key_tokens("j");
        assert!(h.observe().status_msg.contains("RESIZE"));
    }

    #[test]
    fn a_missing_palette_command_never_offers_an_unrelated_change() {
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 900., 630.);
        h.dispatch_key_tokens("x j x space space r e s enter");
        assert_eq!(h.observe().overlay_stack.len(), 1);
        assert_eq!(h.observe().selection_counts["triage"], 2);
    }

    #[test]
    fn resizing_a_split_reflows_the_same_table_in_place() {
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 1240., 800.);
        h.assert_target_visible("triage:col:age");
        h.dispatch_key_tokens("space w r l l");
        assert_eq!(h.observe().mode_kind, "Resize");
        assert!(
            !h.observe()
                .visible_targets
                .iter()
                .any(|id| id == "triage:col:age")
        );
        h.assert_target_visible("triage:col:title");
        h.assert_target_visible("triage:col:status");
        h.dispatch_key_tokens("= escape");
        h.assert_target_visible("triage:col:age");
        assert_eq!(h.observe().focused_id, "triage:row:PR-418");
        h.assert_invariants("pane width");
    }

    #[test]
    fn resize_tracks_the_remaining_split_and_exits_when_none_remain() {
        let mut h = ShellTestHarness::new(DemoApp::default());
        h.dispatch_key_tokens("space w r");
        let initial = h.observe().splits;
        h.resize(980., 660.);
        h.dispatch_key_tokens("l");
        assert!(h.observe().splits.sidebar.size_px > initial.sidebar.size_px);
        assert_eq!(h.observe().splits.aside.size_px, initial.aside.size_px);
        h.resize(400., 360.);
        assert_eq!(h.observe().mode_kind, "UiNormal");
        h.assert_invariants("no panes left to resize");
    }

    #[test]
    fn scrolling_settings_does_not_move_the_service_grid() {
        let mut h = ShellTestHarness::with_viewport(DemoApp::default(), 400., 360.);
        h.dispatch_key_tokens("space 2");
        h.scroll_at(100., 200., 0., -700.);
        assert!(h.observe().content_scroll["settings"].offset_px > 200.);
        h.dispatch_key_tokens("space 3");
        assert_eq!(h.observe().content_scroll["services"].offset_px, 0.);
        h.assert_target_visible("obs:card:gateway");
        h.assert_invariants("independent service grid");
    }

    #[test]
    fn rating_starts_from_any_screen_and_the_tab_counts_what_is_left() {
        for screen in ["1", "2", "3"] {
            let mut h = ShellTestHarness::new(DemoApp::default());
            h.dispatch_key_tokens(&format!("space {screen} space r"));
            assert_eq!(h.observe().mode_kind, "Capture", "from screen {screen}");
        }
        let mut h = ShellTestHarness::new(DemoApp::default());
        let count = |h: &mut ShellTestHarness<DemoApp>| -> usize {
            h.region_text("count:triage").parse().unwrap()
        };
        let before = count(&mut h);
        h.dispatch_key_tokens("d d");
        assert_eq!(count(&mut h), before - 1);
    }

    #[test]
    fn demo_app_passes_sable_laws() {
        sable::testkit::verify_app_laws::<DemoApp>();
        sable::testkit::verify_local_commands::<DemoApp>(320., 360.);
        sable::testkit::verify_local_commands::<DemoApp>(1440., 840.);
    }

    #[test]
    fn a_batch_is_counted_the_same_by_every_command() {
        for (key, receipt) in [
            (", a", "Approved 2 PRs"),
            (", r", "Re-running CI for 2 PRs"),
            ("d d", "Archived 2 PRs (u to undo)"),
        ] {
            let mut h = wide();
            for id in ["PR-425", "PR-421"] {
                h.click_target(&format!("triage:row:{id}"));
                h.dispatch_key_tokens("x");
            }
            h.dispatch_key_tokens(key);
            assert_eq!(h.observe().status_msg, receipt);
        }
    }

    #[test]
    fn undo_takes_back_the_latest_archive_and_counts_its_pull_requests() {
        let mut h = wide();
        h.dispatch_app_msg(crate::DemoMsg::ArchiveKeys(vec!["PR-425".into()]));
        h.dispatch_app_msg(crate::DemoMsg::ArchiveKeys(vec![
            "PR-421".into(),
            "PR-419".into(),
            "PR-418".into(),
        ]));
        h.dispatch_key_tokens("u");
        assert_eq!(h.observe().status_msg, "Restored 3 archived PR(s)");
        assert!(h.has_target("triage:row:PR-421") && h.has_target("triage:row:PR-419"));
        assert!(!h.has_target("triage:row:PR-425"));
        h.dispatch_key_tokens("u");
        assert_eq!(h.observe().status_msg, "Restored 1 archived PR(s)");
        assert!(h.has_target("triage:row:PR-425"));
    }

    #[test]
    fn the_deploy_receipt_repeats_the_options_in_the_dialog() {
        let mut h = wide();
        h.click_target("triage:row:PR-425");
        h.dispatch_key_tokens(", d");
        h.click_target("auto_rollback");
        h.click_target("confirm:accept");
        assert_eq!(
            h.observe().status_msg,
            "Deployed PR-425 (canary=25%, rollback=false)"
        );
    }

    #[test]
    fn a_drawer_shows_each_value_beside_its_name() {
        let app = DemoApp::default();
        let item = &app.triage_items[1];
        let drawer = app.build_pr_drawer(&item.id).unwrap();
        let fields: Vec<_> = drawer
            .fields
            .iter()
            .map(|f| (f.key.as_str(), f.value.as_str()))
            .collect();
        assert_ne!(item.service, item.cluster);
        assert_eq!(
            fields,
            [
                ("PR", item.id.as_str()),
                ("Service", item.service.as_str()),
                ("Cluster", item.cluster.as_str()),
                ("Gate", item.status),
            ]
        );
    }

    #[test]
    fn a_variable_stops_at_the_end_of_the_list() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2");
        let keys = h.observe().app["env_keys"].clone();
        let last = h.read_app(|a| a.env_vars.last().unwrap().key.clone());
        h.click_target(&format!("form:env:{last}"));
        h.dispatch_key_tokens("shift-j");
        assert_eq!(h.observe().app["env_keys"], keys);
    }

    #[test]
    fn the_applied_and_copied_release_match_the_form() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2 , s");
        let (strategy, traffic) = h.read_app(|a| (a.form_strategy.clone(), a.form_traffic.clone()));
        assert_ne!(strategy, traffic);
        let status = h.observe().status_msg;
        assert!(status.ends_with(&format!("({strategy})")), "{status}");
        h.dispatch_key_tokens(", y");
        let toml = h.clipboard_text().unwrap();
        assert!(toml.contains(&format!(
            "strategy = \"{strategy}\"\ntraffic = \"{traffic}\""
        )));
    }

    #[test]
    fn deleting_a_variable_moves_to_the_one_that_took_its_place() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2");
        let keys: Vec<String> = h.read_app(|a| a.env_vars.iter().map(|e| e.key.clone()).collect());
        assert!(keys.len() > 2);
        h.click_target(&format!("form:env:{}", keys[0]));
        h.dispatch_key_tokens("d d");
        assert_eq!(h.observe().focused_id, format!("form:env:{}", keys[1]));
    }

    #[test]
    fn copied_telemetry_keeps_each_number_under_its_own_name() {
        let mut h = wide();
        h.dispatch_key_tokens("space 3 , y");
        let copied: serde_json::Value = serde_json::from_str(&h.clipboard_text().unwrap()).unwrap();
        h.read_app(|a| {
            let card = &a.service_cards[0];
            assert_eq!(copied["replicas"], card.replicas);
            assert_eq!(copied["restarts"], card.restarts);
        });
    }

    #[test]
    fn a_rating_is_stored_and_reported_for_the_pull_request_that_was_shown() {
        let mut h = wide();
        h.dispatch_key_tokens("space 4");
        let ids: Vec<String> =
            h.read_app(|a| a.triage_items[..3].iter().map(|i| i.id.clone()).collect());
        for (id, verdict) in ids.iter().zip(["approve", "changes", "skip"]) {
            h.click_target(&format!("review:{verdict}"));
            assert_eq!(h.observe().status_msg, format!("Rated {id} -> {verdict}"));
            h.read_app(|a| assert_eq!(a.review_ratings.last(), Some(&(id.clone(), verdict))));
        }
    }

    #[test]
    fn a_verdict_in_rapid_review_and_an_approval_in_triage_agree() {
        let mut h = wide();
        let ids: Vec<String> =
            h.read_app(|a| a.triage_items[..2].iter().map(|i| i.id.clone()).collect());
        let approved = |h: &mut ShellTestHarness<DemoApp>, id: &str| {
            h.read_app(|a| a.triage_items.iter().any(|i| i.id == id && i.approved))
        };
        assert!(approved(&mut h, &ids[0]) && !approved(&mut h, &ids[1]));
        h.dispatch_key_tokens("space 4");
        assert!(h.screen_text().contains("Approved"), "{}", h.screen_text());
        h.click_target("review:skip");
        assert!(approved(&mut h, &ids[0]));
        h.click_target("review:approve");
        assert!(approved(&mut h, &ids[1]));
        h.dispatch_key_tokens("backspace");
        h.click_target("review:changes");
        assert!(!approved(&mut h, &ids[1]));
    }

    #[test]
    fn undo_says_when_nothing_is_left_to_restore() {
        let mut h = wide();
        h.click_target("triage:row:PR-425");
        h.dispatch_key_tokens("d d u");
        assert_eq!(h.observe().status_msg, "Restored 1 archived PR(s)");
        h.dispatch_key_tokens("u");
        assert_eq!(h.observe().status_msg, "Nothing to undo");
    }

    #[test]
    fn undo_keeps_a_variable_that_was_added_again() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2");
        let old = h.read_app(|a| a.env_vars[0].clone());
        h.click_target(&format!("form:env:{}", old.key));
        h.dispatch_key_tokens("d d");
        h.dispatch_app_msg(crate::DemoMsg::SetEnvKey(old.key.clone()));
        h.dispatch_app_msg(crate::DemoMsg::SetEnvVal("512".into()));
        h.dispatch_app_msg(crate::DemoMsg::AddEnvVar);
        h.dispatch_key_tokens("u");
        h.read_app(|a| {
            let kept: Vec<_> = a.env_vars.iter().filter(|e| e.key == old.key).collect();
            assert_eq!(kept.len(), 1);
            assert_eq!(kept[0].value, "512");
        });
        assert!(h.observe().status_msg.ends_with("kept its new value"));
    }

    #[test]
    fn undo_restores_the_latest_removal_first() {
        let keys = |h: &mut ShellTestHarness<DemoApp>| {
            h.read_app(|a| a.env_vars.iter().map(|e| e.key.clone()).collect::<Vec<_>>())
        };
        let mut h = wide();
        h.click_target("triage:row:PR-425");
        h.dispatch_key_tokens("d d space 2");
        let before = keys(&mut h);
        h.click_target(&format!("form:env:{}", before[0]));
        h.dispatch_key_tokens("d d");
        assert_eq!(keys(&mut h), before[1..]);
        h.dispatch_key_tokens("u");
        assert_eq!(keys(&mut h), before);
        assert_eq!(
            h.observe().status_msg,
            format!("Restored env var {}", before[0])
        );
        assert_eq!(h.observe().focused_id, format!("form:env:{}", before[0]));
        h.read_app(|a| assert!(a.triage_items.iter().all(|i| i.id != "PR-425")));
        h.dispatch_key_tokens("u");
        h.read_app(|a| assert!(a.triage_items.iter().any(|i| i.id == "PR-425")));
        h.dispatch_key_tokens("ctrl-r");
        h.read_app(|a| assert!(a.triage_items.iter().all(|i| i.id != "PR-425")));
        h.dispatch_key_tokens("ctrl-r");
        h.read_app(|a| assert!(a.env_vars.iter().all(|v| v.key != before[0])));
        h.dispatch_key_tokens("ctrl-r");
        assert_eq!(h.observe().status_msg, "Nothing to redo");
    }

    #[test]
    fn a_rerun_restarts_every_marked_pull_request() {
        let mut h = wide();
        let ids = ["PR-425", "PR-421"];
        for id in ids {
            h.click_target(&format!("triage:row:{id}"));
            h.dispatch_key_tokens("x");
        }
        h.dispatch_key_tokens(", r");
        h.read_app(|a| {
            for item in a
                .triage_items
                .iter()
                .filter(|i| ids.contains(&i.id.as_str()))
            {
                assert_eq!(item.status, "Running", "{}", item.id);
            }
        });
    }

    #[test]
    fn approving_twice_from_the_list_stays_approved() {
        let mut h = wide();
        h.click_target("triage:row:PR-419");
        for _ in 0..2 {
            h.dispatch_key_tokens(", a");
            let approved = h.observe().app["approved_ids"].clone();
            assert!(approved.as_array().unwrap().contains(&"PR-419".into()));
        }
    }

    #[test]
    fn a_loaded_variable_brings_its_own_value() {
        let mut h = wide();
        h.dispatch_key_tokens("space 2");
        h.click_target("form:env:RUST_LOG");
        h.dispatch_key_tokens("enter");
        h.read_app(|a| {
            let var = a.env_vars.iter().find(|e| e.key == "RUST_LOG").unwrap();
            assert_eq!(a.env_staging_key, var.key);
            assert_eq!(a.env_staging_val, var.value);
        });
    }

    #[test]
    fn reset_restores_the_rollout_strategy() {
        let mut h = wide();
        h.dispatch_app_msg(crate::DemoMsg::SetStrategy("canary".into()));
        h.dispatch_key_tokens("space 2 , r");
        h.read_app(|a| assert_eq!(a.form_strategy, DemoApp::default().form_strategy));
    }

    #[test]
    fn a_log_entry_opens_with_its_own_level() {
        let app = DemoApp::default();
        for row in &app.obs_logs {
            let fields = crate::log_drawer(row).fields;
            let level = fields.iter().find(|f| f.key == "Level").unwrap();
            assert_eq!(level.value, row.cell_value(1));
            assert!(["ERROR", "WARN", "INFO", "DEBUG"].contains(&level.value.as_str()));
        }
    }

    #[test]
    fn headers_and_counts_describe_what_is_listed() {
        let mut app = DemoApp::default();
        let total = app.triage_items.len();
        let first = &app.triage_items[0];
        assert_eq!(
            app.review_title(first),
            format!("RAPID REVIEW · 1/{total} · {}", first.id)
        );
        for (key, _, count) in app.queue_counts() {
            app.triage_filter = key.into();
            assert_eq!(app.filtered_triage().len(), count, "{key}");
        }
        assert_eq!(
            app.queue_counts().map(|(key, label, _)| (key, label)),
            [
                ("all", "All Open"),
                ("review", "Needs Review"),
                ("failing", "Failing CI"),
                ("ready", "Ready"),
            ]
        );
        app.obs_errors_only = true;
        let shown = app.filtered_obs_logs();
        assert!(shown.len() < app.obs_logs.len());
        assert_eq!(
            app.log_title(),
            format!("CLUSTER EVENT STREAM ({} shown)", shown.len())
        );
    }

    #[test]
    fn hints_name_only_the_marks_a_button_will_use() {
        assert_eq!(crate::marks_hint(2, 3), "Buttons act on 2 marked");
        assert_eq!(crate::marks_hint(0, 3), "3 marked, out of view");
        let app = DemoApp::default();
        for item in &app.triage_items {
            let expected = if item.approved { "Approved" } else { "Pending" };
            assert_eq!(crate::approval(item), expected);
        }
    }
}
