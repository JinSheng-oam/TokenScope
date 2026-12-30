use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug)]
pub struct CliError {
    pub code: &'static str,
    pub message: String,
    pub exit_code: i32,
    pub details: Option<Value>,
}

impl CliError {
    pub fn runtime(message: impl Into<String>) -> Self {
        Self {
            code: "ERROR",
            message: message.into(),
            exit_code: 1,
            details: None,
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            code: "USAGE_ERROR",
            message: message.into(),
            exit_code: 2,
            details: None,
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            code: "NOT_FOUND",
            message: message.into(),
            exit_code: 1,
            details: None,
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self {
            code: "TARGET_CONFLICT",
            message: message.into(),
            exit_code: 3,
            details: None,
        }
    }

    pub fn confirm_required(message: impl Into<String>) -> Self {
        Self {
            code: "CONFIRMATION_REQUIRED",
            message: message.into(),
            exit_code: 4,
            details: None,
        }
    }

    pub fn with_code(mut self, code: &'static str) -> Self {
        self.code = code;
        self
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }
}

impl From<String> for CliError {
    fn from(message: String) -> Self {
        Self::runtime(message)
    }
}

pub fn print_ok<T: Serialize, F: FnOnce(&T)>(
    json_mode: bool,
    data: &T,
    human: F,
) -> Result<(), CliError> {
    if json_mode {
        let envelope = json!({ "ok": true, "data": data });
        let out = serde_json::to_string_pretty(&envelope)
            .map_err(|e| CliError::runtime(format!("序列化输出失败：{e}")))?;
        println!("{out}");
    } else {
        human(data);
    }
    Ok(())
}

pub fn print_err(json_mode: bool, err: &CliError) {
    if json_mode {
        let mut obj = serde_json::Map::new();
        obj.insert("ok".into(), Value::Bool(false));
        obj.insert("code".into(), Value::String(err.code.into()));
        obj.insert("message".into(), Value::String(err.message.clone()));
        if let Some(details) = &err.details {
            obj.insert("details".into(), details.clone());
        }
        eprintln!(
            "{}",
            serde_json::to_string(&Value::Object(obj)).unwrap_or_else(|_| err.message.clone())
        );
    } else {
        eprintln!("TokenScope: {}", err.message);
    }
}
