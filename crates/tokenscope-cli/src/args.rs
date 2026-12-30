use crate::output::CliError;
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct ParsedArgs {
    pub positionals: Vec<String>,
    pub flags: Vec<String>,
    pub options: BTreeMap<String, Vec<String>>,
}

impl ParsedArgs {
    pub fn parse(
        raw: &[String],
        value_opts: &[&str],
        bool_flags: &[&str],
    ) -> Result<Self, CliError> {
        let mut parsed = Self::default();
        let mut iter = raw.iter().enumerate().peekable();
        let mut after_sep = false;

        while let Some((_, tok)) = iter.next() {
            if after_sep {
                parsed.positionals.push(tok.clone());
                continue;
            }
            if tok == "--" {
                after_sep = true;
                continue;
            }
            if let Some(rest) = tok.strip_prefix("--") {
                if let Some((name, val)) = rest.split_once('=') {
                    if !value_opts.contains(&name) {
                        return Err(CliError::usage(format!("未知或不支持传值的参数：--{name}")));
                    }
                    parsed
                        .options
                        .entry(name.to_owned())
                        .or_default()
                        .push(val.to_owned());
                    continue;
                }
                if value_opts.contains(&rest) {
                    let Some((_, val)) = iter.next() else {
                        return Err(CliError::usage(format!("参数 --{rest} 缺少值")));
                    };
                    parsed
                        .options
                        .entry(rest.to_owned())
                        .or_default()
                        .push(val.clone());
                    continue;
                }
                if bool_flags.contains(&rest) {
                    if !parsed.flags.iter().any(|f| f == rest) {
                        parsed.flags.push(rest.to_owned());
                    }
                    continue;
                }
                return Err(CliError::usage(format!("未知参数：--{rest}")));
            }
            if tok.starts_with('-') && tok.len() > 1 {
                return Err(CliError::usage(format!("未知短参数：{tok}")));
            }
            parsed.positionals.push(tok.clone());
        }

        Ok(parsed)
    }

    pub fn has_flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }

    pub fn opt(&self, name: &str) -> Option<&str> {
        self.options
            .get(name)
            .and_then(|v| v.last())
            .map(String::as_str)
    }

    pub fn opts(&self, name: &str) -> &[String] {
        self.options.get(name).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// Extract global flags (`--json`, `-h`/`--help`, `-V`/`--version`) anywhere before `--`.
pub fn extract_globals(raw: &[String]) -> (bool, bool, bool, Vec<String>) {
    let mut json = false;
    let mut help = false;
    let mut version = false;
    let mut rest = Vec::with_capacity(raw.len());
    let mut after_sep = false;

    let mut tokens = raw.iter();
    while let Some(tok) = tokens.next() {
        if after_sep {
            rest.push(tok.clone());
            continue;
        }
        if tok == "--" {
            after_sep = true;
            rest.push(tok.clone());
            continue;
        }
        match tok.as_str() {
            "--arg" if matches!(rest.as_slice(), [group, sub, ..] if group == "mcp" && sub == "upsert") =>
            {
                rest.push(tok.clone());
                rest.extend(tokens.next().cloned());
            }
            "--json" => json = true,
            "-h" | "--help" => help = true,
            "-V" | "--version" => version = true,
            _ => rest.push(tok.clone()),
        }
    }
    (json, help, version, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_repeated_options_equals_flags_and_separator() {
        let raw = vec![
            "skill-a".to_owned(),
            "--agent".to_owned(),
            "codex".to_owned(),
            "--agent=claude".to_owned(),
            "--dry-run".to_owned(),
            "--".to_owned(),
            "--weird-name".to_owned(),
        ];
        let parsed = ParsedArgs::parse(&raw, &["agent"], &["dry-run"]).unwrap();
        assert_eq!(parsed.positionals, vec!["skill-a", "--weird-name"]);
        assert_eq!(parsed.opts("agent"), vec!["codex", "claude"]);
        assert!(parsed.has_flag("dry-run"));
    }

    #[test]
    fn rejects_unknown_flags_and_missing_values() {
        let raw = vec!["--bogus".to_owned()];
        assert!(ParsedArgs::parse(&raw, &["agent"], &[]).is_err());
        let missing = vec!["--agent".to_owned()];
        assert!(ParsedArgs::parse(&missing, &["agent"], &[]).is_err());
    }
}
