pub mod config;
pub mod delete;
pub mod pattern;
pub mod plan;
pub mod rules;
pub mod safety;

pub use config::{CleanConfig, CleanCustomRule, CleanLanguageRule};
pub use delete::{cleanup_plan_errors, execute_cleanup, CleanReport, TargetReport, TargetStatus};
pub use pattern::CleanPattern;
pub use plan::{
    display_path, plan_cleanup, CleanOptions, CleanPlan, EcosystemDetection, PlanIssue,
    PlannedProject, PlannedTarget, SkippedCandidate,
};
pub use rules::{
    builtin_alias_list, builtin_by_canonical, builtin_canonical, builtin_display_names,
    BuiltinEcosystem, ResolvedEcosystem, ResolvedRules, BUILTIN_ECOSYSTEMS,
};
pub use safety::{protected_reason, ProtectionConfig};
