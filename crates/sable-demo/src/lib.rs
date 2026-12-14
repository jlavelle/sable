use std::cmp::Ordering;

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
    ArchiveKeys(Vec<String>),
    UndoArchive,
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
    MoveEnvVar(usize, isize),
    DeleteEnvVar(usize),
    LoadEnvVar(usize),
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
    ReviewSetNote(String),
    Noop,
}

pub struct DemoApp {
    pub triage_items: Vec<TriageItem>,
    archived_stack: Vec<Vec<TriageItem>>,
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
    review_note: String,
}

impl Default for DemoApp {
    fn default() -> Self {
        Self {
            triage_items: initial_triage_items(),
            archived_stack: Vec::new(),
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
            review_note: String::new(),
        }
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

    fn filtered_triage(&self) -> Vec<TriageItem> {
        let f = self.triage_filter.as_str();
        self.triage_items
            .iter()
            .filter(|item| Self::matches_triage_filter(item, f))
            .cloned()
            .collect()
    }

    fn focused_triage_item<'a>(&'a self, focused_id: &str) -> Option<&'a TriageItem> {
        if let Some(pr_id) = focused_id.strip_prefix("triage:row:")
            && let Some(item) = self.triage_items.iter().find(|i| i.id == pr_id)
        {
            return Some(item);
        }
        let f = self.triage_filter.as_str();
        self.triage_items
            .iter()
            .find(|i| Self::matches_triage_filter(i, f))
            .or_else(|| self.triage_items.first())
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

    fn target_triage_ids(&self, ctx: &ShellCtx<AppScreen, DemoMsg>) -> Vec<String> {
        let sel = ctx.selected_keys("triage");
        if !sel.is_empty() {
            return sel.to_vec();
        }
        if let Some(id) = ctx.focused_id().strip_prefix("triage:row:") {
            return vec![id.to_owned()];
        }
        self.filtered_triage()
            .first()
            .map(|i| vec![i.id.clone()])
            .unwrap_or_default()
    }

    fn build_confirm_spec(&self, count: usize) -> ConfirmSpec<DemoMsg> {
        let noun = if count == 1 { "PR" } else { "PRs" };
        ConfirmSpec::new(
            "Confirm Production Deploy",
            format!("Roll out {count} selected {noun} to production cluster."),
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
                    "Approved ✓".into()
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
                let _ = km.bind('a', "Approve selected PRs", DemoMsg::ApproveSelected);
                let _ = km.bind('r', "Re-run CI checks", DemoMsg::RerunSelected);
                let _ = km.bind('d', "Deploy selected PRs", DemoMsg::OpenConfirmDeploy);
                let _ = km.bind('u', "Undo archive", DemoMsg::UndoArchive);
            }
            AppScreen::Configurator => {
                let _ = km.bind('s', "Apply release config", DemoMsg::ApplyConfig);
                let _ = km.bind('y', "Yank release TOML", DemoMsg::YankManifest);
                let _ = km.bind('n', "Stage env var", DemoMsg::AddEnvVar);
                let _ = km.bind('r', "Reset release config", DemoMsg::ResetConfig);
                let _ = km.bind('g', "Pick target region", DemoMsg::OpenRegionPicker);
            }
            AppScreen::Observability => {
                let _ = km.bind('f', "Toggle warn/error logs", DemoMsg::ToggleObsErrors);
                let _ = km.bind('y', "Yank telemetry JSON", DemoMsg::YankTelemetry);
            }
            AppScreen::Review => {
                let _ = km.bind('n', "Edit review note", DemoMsg::ReviewOpenNote);
            }
        }
        km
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
        Some(DemoMsg::UndoArchive)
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
                let ids = self.target_triage_ids(ctx);
                for id in &ids {
                    if let Some(item) = self.triage_items.iter_mut().find(|i| &i.id == id) {
                        item.approved = true;
                    }
                }
                ctx.set_status(format!("Approved {} PR(s)", ids.len()));
            }
            DemoMsg::RerunSelected => {
                let ids = self.target_triage_ids(ctx);
                for id in &ids {
                    if let Some(item) = self.triage_items.iter_mut().find(|i| &i.id == id) {
                        item.status = "Running";
                    }
                }
                ctx.set_status(format!("Re-running CI for {} PR(s)", ids.len()));
            }
            DemoMsg::ArchiveSelected => {
                let ids = self.target_triage_ids(ctx);
                if !ids.is_empty() {
                    let mut removed = Vec::new();
                    self.triage_items.retain(|i| {
                        if ids.contains(&i.id) {
                            removed.push(i.clone());
                            false
                        } else {
                            true
                        }
                    });
                    if !removed.is_empty() {
                        ctx.set_status(format!("Archived {} PR(s) (u to undo)", removed.len()));
                        self.archived_stack.push(removed);
                        ctx.clear_selection("triage");
                    }
                }
            }
            DemoMsg::ArchiveKeys(ids) => {
                let mut removed = Vec::new();
                self.triage_items.retain(|i| {
                    if ids.contains(&i.id) {
                        removed.push(i.clone());
                        false
                    } else {
                        true
                    }
                });
                if !removed.is_empty() {
                    ctx.set_status(format!("Archived {} PR(s) (u to undo)", removed.len()));
                    self.archived_stack.push(removed);
                }
            }
            DemoMsg::UndoArchive => {
                if let Some(batch) = self.archived_stack.pop() {
                    let n = batch.len();
                    for item in batch.into_iter().rev() {
                        self.triage_items.insert(0, item);
                    }
                    ctx.set_status(format!("Restored {n} archived PR(s)"));
                }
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
                let count = self.target_triage_ids(ctx).len().max(1);
                let spec = self.build_confirm_spec(count);
                ctx.push_overlay(OverlayId::new("confirm:deploy"), OverlaySpec::Confirm(spec));
            }
            DemoMsg::ToggleDialogRollback => {
                self.dialog_auto_rollback = !self.dialog_auto_rollback;
                let count = self.target_triage_ids(ctx).len().max(1);
                let spec = self.build_confirm_spec(count);
                ctx.replace_overlay(OverlayId::new("confirm:deploy"), OverlaySpec::Confirm(spec));
            }
            DemoMsg::SetDialogCanary(next) => {
                if let Some(&canon) = CANARY_STEPS.iter().find(|s| **s == next) {
                    self.dialog_canary_pct = canon;
                }
                let count = self.target_triage_ids(ctx).len().max(1);
                let spec = self.build_confirm_spec(count);
                ctx.replace_overlay(OverlayId::new("confirm:deploy"), OverlaySpec::Confirm(spec));
            }
            DemoMsg::CommitDeploy => {
                let count = self.target_triage_ids(ctx).len().max(1);
                self.dialog_deploy_count += 1;
                ctx.clear_selection("triage");
                ctx.set_status(format!(
                    "Deployed {count} PR(s) (canary={}, rollback={})",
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
            DemoMsg::MoveEnvVar(idx, delta) => {
                let target = idx as isize + delta;
                if target >= 0 && (target as usize) < self.env_vars.len() {
                    self.env_vars.swap(idx, target as usize);
                    ctx.set_status("Reordered environment variable");
                }
            }
            DemoMsg::DeleteEnvVar(idx) => {
                if idx < self.env_vars.len() {
                    let removed = self.env_vars.remove(idx);
                    ctx.set_status(format!("Deleted env var {}", removed.key));
                }
            }
            DemoMsg::LoadEnvVar(idx) => {
                if let Some(ev) = self.env_vars.get(idx) {
                    self.env_staging_key = ev.key.clone();
                    self.env_staging_val = ev.value.clone();
                    ctx.set_status(format!("Loaded {} into staging editor", ev.key));
                }
            }
            DemoMsg::ApplyConfig => {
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
                self.env_vars = fresh.env_vars;
                ctx.set_status("Reset service configurator to defaults");
            }
            DemoMsg::FocusServiceCard(svc) => {
                self.focused_service = svc;
                ctx.set_status(format!("Inspecting service topology: {svc}"));
            }
            DemoMsg::RestartService(svc) => {
                self.focused_service = svc;
                if let Some(c) = self.service_cards.iter_mut().find(|c| c.id == svc) {
                    c.restarts += 1;
                }
                ctx.set_status(format!("Triggered rolling restart on {svc}"));
            }
            DemoMsg::ToggleObsErrors => {
                self.obs_errors_only = !self.obs_errors_only;
                ctx.set_status(format!("Warn/Error logs only -> {}", self.obs_errors_only));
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
                    let spec = DrawerSpec {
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
                    };
                    ctx.push_overlay(OverlayId::new("drawer:log"), OverlaySpec::Drawer(spec));
                }
            }
            DemoMsg::ReviewRate(verdict) => {
                if let Some(item) = self.triage_items.get(self.review_idx) {
                    let id = item.id.clone();
                    self.review_ratings.retain(|(k, _)| k != &id);
                    self.review_ratings.push((id.clone(), verdict));
                    if self.review_idx + 1 < self.triage_items.len() {
                        self.review_idx += 1;
                    }
                    ctx.set_status(format!("Rated {id} -> {verdict}"));
                }
            }
            DemoMsg::ReviewPrev => {
                if self.review_idx > 0 {
                    self.review_idx -= 1;
                    ctx.set_status("Moved to previous review item");
                }
            }
            DemoMsg::ReviewOpenNote => {
                ctx.set_bottom_visible(true);
                ctx.enter_vim_field("review:note");
            }
            DemoMsg::ReviewSetNote(val) => {
                self.review_note = val;
                ctx.set_bottom_visible(false);
                ctx.set_status("Saved review note");
            }
            DemoMsg::Noop => {}
        }
    }

    fn view(&self, screen: Self::Screen, ui: &mut UiFrame<'_, Self::Msg>) -> SableElement {
        match screen {
            AppScreen::Triage => {
                let rows = self.filtered_triage();
                let sel_n = ui.selected_count("triage");
                let count_tag = |base: &str, key: &str| {
                    if sel_n > 0 {
                        format!("{base} ({sel_n}) ({key})")
                    } else {
                        format!("{base} ({key})")
                    }
                };
                let all_lbl = format!("All ({})", self.triage_items.len());
                let fail_lbl = format!("Failing ({})", self.count_matching("failing"));
                let rev_lbl = format!("Review ({})", self.count_matching("review"));
                let rdy_lbl = format!("Ready ({})", self.count_matching("ready"));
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
                let header = SableElement::spread(
                    chips,
                    SableElement::muted_text("c + e: inline Vim cell edit · K: drawer"),
                );

                let spec = TableSpec::new(
                    "triage",
                    vec![
                        TableColumn::new("pr", "PR", pr_id_cell)
                            .width(76.0)
                            .sortable(cmp_pr_id),
                        TableColumn::new("title", "Change & Branch", pr_title_cell)
                            .sortable(cmp_pr_title)
                            .editable(pr_title_cell, commit_pr_title)
                            .render(pr_title_render),
                        TableColumn::new("service", "Service", pr_service_cell)
                            .width(126.0)
                            .sortable(cmp_pr_service)
                            .render(pr_service_render),
                        TableColumn::new("status", "Gate", pr_status_cell)
                            .width(128.0)
                            .sortable(cmp_pr_status)
                            .render(pr_status_render),
                        TableColumn::new("age", "Age", pr_age_cell)
                            .width(52.0)
                            .sortable(cmp_pr_age),
                    ],
                );
                let table = ui.table(&spec, &rows, |item| DemoMsg::InspectPr(item.id.clone()));

                let footer_actions = SableElement::row(vec![
                    ui.styled_action_button(
                        "triage:act:approve",
                        count_tag("✓ Approve", ",a"),
                        ButtonStyle::Primary,
                        None,
                        DemoMsg::ApproveSelected,
                    ),
                    ui.action_button(
                        "triage:act:rerun",
                        count_tag("↻ Re-run CI", ",r"),
                        None,
                        DemoMsg::RerunSelected,
                    ),
                    ui.styled_action_button(
                        "triage:act:deploy",
                        count_tag("▷ Deploy", ",d"),
                        ButtonStyle::Secondary,
                        None,
                        DemoMsg::OpenConfirmDeploy,
                    ),
                    ui.styled_action_button(
                        "triage:act:archive",
                        count_tag("Archive", "dd"),
                        ButtonStyle::Danger,
                        None,
                        DemoMsg::ArchiveSelected,
                    ),
                    ui.action_button("triage:act:undo", "Undo (u)", None, DemoMsg::UndoArchive),
                ]);

                SableElement::padded_fill(SableElement::fill_stack(vec![
                    ui.section_header(
                        format!("PULL REQUESTS ({} shown)", rows.len()),
                        "V+RET select · c cell · C-d/u zz/zt/zb · :filter",
                    ),
                    SableElement::panel_card(Some(header), table, Some(footer_actions)),
                ]))
            }
            AppScreen::Configurator => {
                let region_lbl = self.region_label();
                let env_rows: Vec<SableElement> = self
                    .env_vars
                    .iter()
                    .enumerate()
                    .map(|(idx, ev)| {
                        ui.editable_list_row(
                            format!("form:env:{idx}"),
                            format!("{} = {}", ev.key, ev.value),
                            YankPayload::inline(format!("{}={}", ev.key, ev.value)),
                            EditableRowActions {
                                on_activate: DemoMsg::LoadEnvVar(idx),
                                on_move_up: DemoMsg::MoveEnvVar(idx, -1),
                                on_move_down: DemoMsg::MoveEnvVar(idx, 1),
                                on_delete: DemoMsg::DeleteEnvVar(idx),
                            },
                        )
                    })
                    .collect();

                let spec_body = SableElement::stack(vec![
                    SableElement::field_row(
                        "Service slug",
                        ui.vim_field(
                            "form:slug",
                            "Service slug",
                            &self.form_slug,
                            false,
                            DemoMsg::SetSlug,
                        ),
                        None,
                    ),
                    SableElement::field_row(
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
                    SableElement::field_row(
                        "Target region",
                        ui.picker_trigger(
                            "form:region",
                            region_lbl,
                            YankPayload::inline(self.form_region_id.clone()),
                            DemoMsg::OpenRegionPicker,
                        ),
                        Some("Press RET or ,g to open searchable region picker"),
                    ),
                    SableElement::field_row(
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
                    SableElement::field_row(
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
                    SableElement::field_row(
                        "Policies",
                        SableElement::row(vec![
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
                    SableElement::field_row(
                        "Environment",
                        SableElement::stack(vec![
                            SableElement::stack(env_rows),
                            SableElement::row(vec![
                                ui.vim_field(
                                    "form:env-key",
                                    "Env Key",
                                    &self.env_staging_key,
                                    false,
                                    DemoMsg::SetEnvKey,
                                ),
                                ui.vim_field(
                                    "form:env-val",
                                    "Env Value",
                                    &self.env_staging_val,
                                    false,
                                    DemoMsg::SetEnvVal,
                                ),
                                ui.action_button(
                                    "form:env-add",
                                    "+ Stage (,n)",
                                    None,
                                    DemoMsg::AddEnvVar,
                                ),
                            ]),
                        ]),
                        Some("J/K reorder · dd delete · RET loads row into staging inputs"),
                    ),
                    SableElement::field_row(
                        "Rollout notes",
                        ui.vim_field(
                            "form:notes",
                            "Rollout notes",
                            &self.form_notes,
                            true,
                            DemoMsg::SetNotes,
                        ),
                        Some(
                            "Embedded vim-engine-rs buffer: i/a/A insert · e/RET vim-normal · yy yank",
                        ),
                    ),
                ]);

                let footer = SableElement::row(vec![
                    ui.styled_action_button(
                        "form:apply",
                        "✓ Apply Release (,s)",
                        ButtonStyle::Primary,
                        None,
                        DemoMsg::ApplyConfig,
                    ),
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
                        "RELEASE CONFIGURATOR (VIM-ENGINE-RS + NATIVE CONTROLS)",
                        "i/a/A edit · ,g region · ,s apply · ,y yank TOML",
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
                                        "Inspect",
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

                SableElement::padded_fill(SableElement::fill_stack(vec![
                    ui.section_header(
                        "SERVICE TOPOLOGY (2D GRID)",
                        "h/j/k/l 2D cards · C-j bottom split · SPC w r resize · ,f errors",
                    ),
                    SableElement::grid(3, cards),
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
                        (
                            format!(
                                "RAPID REVIEW · {}/{} · {}",
                                self.review_idx + 1,
                                self.triage_items.len(),
                                pr.id
                            ),
                            pr.title.clone(),
                            lines.join("\n"),
                        )
                    }
                    None => ("RAPID REVIEW".into(), "Queue empty".into(), String::new()),
                };
                let actions = SableElement::row(vec![
                    ui.styled_action_button(
                        "review:approve",
                        "Approve (a)",
                        ButtonStyle::Primary,
                        None,
                        DemoMsg::ReviewRate("approve"),
                    ),
                    ui.action_button(
                        "review:changes",
                        "Request changes (r)",
                        None,
                        DemoMsg::ReviewRate("changes"),
                    ),
                    ui.action_button("review:skip", "Skip (s)", None, DemoMsg::ReviewRate("skip")),
                ]);
                let scroll_body = ui.scroll_content(
                    "review-code",
                    SableElement::stack(vec![
                        SableElement::text(title),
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
                    ui.section_header(hdr, "CAPTURE: a/r/s rate · n note · J/K C-d/u scroll"),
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
        match (screen, pane) {
            (AppScreen::Triage, PaneId::Sidebar) => {
                let mut items = vec![
                    ui.section_header("FILTERS", "za/RET fold · RET filter"),
                    ui.tree_branch(
                        "tree:queues",
                        "Queues",
                        self.tree_queues_open,
                        DemoMsg::ToggleTreeBranch("queues"),
                    ),
                ];
                if self.tree_queues_open {
                    for (fid, lbl, cnt) in [
                        ("all", "All Open", self.triage_items.len()),
                        ("review", "Needs Review", self.count_matching("review")),
                        ("failing", "Failing CI", self.count_matching("failing")),
                        ("ready", "Ready", self.count_matching("ready")),
                    ] {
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
                let pr = self.focused_triage_item(ui.focused_id());
                let (hdr, patch) = match pr {
                    Some(p) => (
                        format!("UNIFIED DIFF · {} ({})", p.id, p.branch),
                        p.diff.clone(),
                    ),
                    None => ("UNIFIED DIFF".into(), String::new()),
                };
                Some(SableElement::padded_fill(SableElement::fill_stack(vec![
                    ui.section_header(hdr, "SPC w r + j/k resize height · SPC w s close"),
                    SableElement::diff(&patch),
                ])))
            }
            (AppScreen::Triage, PaneId::Inspector) => {
                let pr = self.focused_triage_item(ui.focused_id());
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
                let tabs = SableElement::row(vec![
                    tab_btn(ui, "diff", "Diff", self.inspector_tab == "diff"),
                    tab_btn(ui, "json", "JSON Spec", self.inspector_tab == "json"),
                    tab_btn(ui, "checks", "Checks", self.inspector_tab == "checks"),
                ]);
                let content = match pr {
                    Some(p) => {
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
                                SableElement::kv_row(
                                    "Review",
                                    if p.approved { "Approved" } else { "Pending" },
                                ),
                            ]),
                            _ => SableElement::diff(&p.diff),
                        };
                        SableElement::stack(vec![
                            SableElement::spread(tabs, yank_btn),
                            body,
                            ui.action_button(
                                "triage:aside:inspect",
                                "Open Full Drawer (K)",
                                None,
                                DemoMsg::InspectPr(p.id.clone()),
                            ),
                        ])
                    }
                    None => SableElement::muted_text("No matching PRs"),
                };
                Some(SableElement::padded(SableElement::stack(vec![
                    ui.section_header("INSPECTOR", "K/RET drawer · SPC w r resize"),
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
                        SableElement::muted_text(reg_text),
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
                        format!("CLUSTER EVENT STREAM ({} shown)", rows.len()),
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
                    ui.section_header("NODE TELEMETRY", "SPC w r + </> width · SPC w v hide"),
                    detail,
                ])))
            }
            (AppScreen::Review, PaneId::Bottom) => {
                Some(SableElement::padded(SableElement::stack(vec![
                    ui.section_header("REVIEW NOTE", "RET commit · Esc exit back to capture"),
                    ui.vim_field(
                        "review:note",
                        "Review note",
                        &self.review_note,
                        false,
                        DemoMsg::ReviewSetNote,
                    ),
                ])))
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
            "review_note": self.review_note,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::DemoApp;

    #[test]
    fn demo_app_passes_sable_laws() {
        sable::testkit::verify_app_laws::<DemoApp>();
    }
}
