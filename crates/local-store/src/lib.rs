//! Local SQLite authority for one device. This crate has NO network access.
//! The Agent owns the sole writer; UI uses IPC rather than opening this file.
//! Writes are atomic: records, revisions, provenance, checkpoints and outbox.

mod error;
mod repository;
pub mod schema;

pub use error::{Result, StoreError};
pub use repository::PricingPreferences;
pub use repository::{
    read_dashboard_snapshot, read_session_analysis, AntigravityActivity,
    AntigravityActivitySummary, AntigravityQuota, ApplyReport, BudgetUsageTotals, CodexQuota,
    DailyUsage, DashboardObservations, DashboardQuery, DashboardSnapshot, LocalIdentity,
    LocalStore, ModelActivityBreakdown, ModelPriceCatalogState, ModelPriceEntry,
    ModelPriceInstallReport, OutboxEntry, ProjectName, ReconcileReport, RemoteDailyUsage,
    RemoteDeviceUsage, RemoteUsageBreakdown, RemoteUsageChange, RemoteUsageTotals,
    SessionAnalysisOptions, SessionAnalysisPage, SessionFilterOption, SessionFilterOptions,
    SessionUsage, SessionUsagePage, SourceCheckpoint, SourceHealth, SyncOutboxStatus,
    ToolUsageOverview, UsageBreakdown, UsageOverview, UsageTotals, WebDavLocalSyncStats,
};
pub const MODULE_ID: &str = "local-store";
