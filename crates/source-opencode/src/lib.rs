//! Reserved placeholder for the future OpenCode source adapter; source SQLite must remain read-only.
//!
//! Not yet implemented or wired into `tokenscope-agent --scan-all`.
//! Exposes no parser, persistence, or sync functions until its fixture-verified contract is built.

/// Build-time module identifier for bootstrap inspection only.
pub const MODULE_ID: &str = "source-opencode";

#[cfg(test)]
mod tests {
    use super::MODULE_ID;

    #[test]
    fn reports_module_id() {
        assert_eq!(MODULE_ID, "source-opencode");
    }
}
