use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::time::Duration;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use tokenscope_local_store::{ModelPriceEntry as Entry, PricingPreferences};

use crate::data::{DataMode, ReadOnlySource};
use crate::format::DisplayCurrency;

pub const SIZES: [usize; 5] = [10, 15, 25, 50, 100];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub rate: u64,
    pub timestamp: i64,
    pub stale: bool,
    pub market_closed: bool,
}

impl Quote {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Tick {
            symbol: String,
            mid: f64,
            timestamp: String,
            stale: bool,
            market_state: String,
        }
        let value: Tick = serde_json::from_slice(bytes).map_err(|_| "无法读取在线汇率报价")?;
        let timestamp = DateTime::parse_from_rfc3339(&value.timestamp)
            .map_err(|_| "报价时间无效")?
            .timestamp_millis();
        if value.symbol != "USDCNY" || !(0.000001..=1000.0).contains(&value.mid) || timestamp <= 0 {
            return Err("在线汇率报价无效".into());
        }
        Ok(Self {
            rate: (value.mid * 1_000_000.0).round() as u64,
            timestamp,
            stale: value.stale,
            market_closed: value.market_state == "closed",
        })
    }

    pub fn fetch() -> Result<Self, String> {
        let response = reqwest::blocking::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(6))
            .build()
            .map_err(|_| "无法启动报价请求")?
            .get("https://biquote.io/api/USDCNY")
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .map_err(|_| "在线报价请求失败，请检查网络")?;
        if !response.status().is_success() {
            return Err("汇率服务暂时不可用".to_owned());
        }
        let mut data = Vec::new();
        response
            .take(64 * 1024 + 1)
            .read_to_end(&mut data)
            .map_err(|_| "无法读取在线汇率报价")?;
        if data.len() > 64 * 1024 {
            return Err("报价响应超出大小限制".to_owned());
        }
        Self::parse(&data)
    }

    pub fn label(&self) -> String {
        let name = if self.market_closed {
            "休市"
        } else if self.stale {
            "上次报价"
        } else {
            "biquote"
        };
        let date = DateTime::from_timestamp_millis(self.timestamp)
            .map(|value| {
                value
                    .with_timezone(&Local)
                    .format("%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_default();
        format!("{name} · {date}")
    }
}

pub fn rates(entry: &Entry) -> [Option<i64>; 5] {
    [
        entry.input_rate_nanos,
        entry.output_rate_nanos,
        entry.cache_read_rate_nanos,
        entry.cache_write_rate_nanos,
        entry.reasoning_rate_nanos,
    ]
}

pub fn key(entry: &Entry) -> String {
    format!("{}/{}", entry.provider_id, entry.model_id)
}

pub fn formatted_rate(value: Option<i64>, currency: DisplayCurrency) -> String {
    let Some(value) = value.filter(|rate| *rate >= 0) else {
        return "—".into();
    };
    let nanos = (i128::from(value) * i128::from(currency.rate_millionths) + 500_000) / 1_000_000;
    let whole = nanos / 1_000_000_000;
    let fraction = format!("{:09}", nanos % 1_000_000_000);
    let trailing = fraction.trim_end_matches('0');
    let integer = crate::format::format_number(whole as u64);
    if trailing.is_empty() {
        format!("{}{integer}", currency.symbol())
    } else {
        format!("{}{integer}.{trailing}", currency.symbol())
    }
}

pub fn validate(prices: &PricingPreferences) -> Result<(), String> {
    if prices.manual_entries.len() > 1000 {
        return Err("手动报价不能超过 1000 条".into());
    }
    let mut keys = HashSet::new();
    for entry in &prices.manual_entries {
        if !keys.insert(key(entry)) {
            return Err("存在重复的模型报价".into());
        }
        if !entry.provider_id.bytes().all(|value| {
            value.is_ascii_lowercase() || value.is_ascii_digit() || b"._-".contains(&value)
        }) || !(1..=128).contains(&entry.provider_id.len())
        {
            return Err("厂商标识仅支持英文字母、数字、点、下划线和短横线".into());
        }
        if entry.model_id.trim().is_empty()
            || entry.model_id.len() > 256
            || entry.model_id.chars().any(char::is_control)
        {
            return Err("请填写有效的完整模型名".into());
        }
        if entry.input_rate_nanos.is_none() || entry.output_rate_nanos.is_none() {
            return Err("请输入输入和输出费率".into());
        }
        if rates(entry).iter().flatten().any(|value| *value < 0) {
            return Err("费率必须为非负数".into());
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub entries: Vec<Entry>,
    pub updated: Option<i64>,
    pub preferences: PricingPreferences,
}

#[derive(Clone, Debug)]
pub struct Row<'a> {
    pub entry: &'a Entry,
    pub manual: bool,
}

#[derive(Default)]
pub struct Selection {
    pub provider: String,
    pub search: String,
    pub manual_only: bool,
    pub column: usize,
    pub descending: bool,
}

pub struct List<'a> {
    pub count: usize,
    pub providers: BTreeMap<&'a str, usize>,
    pub rows: Vec<Row<'a>>,
}

impl Selection {
    fn compare(&self, left: &Row<'_>, right: &Row<'_>) -> Ordering {
        if self.column == 0 && !self.descending && left.manual != right.manual {
            return right.manual.cmp(&left.manual);
        }
        let a = left.entry;
        let b = right.entry;
        let model = || a.model_id.cmp(&b.model_id);
        let order = match self.column {
            0 => model(),
            1 => a.provider_id.cmp(&b.provider_id).then_with(model),
            column @ 2..=6 => match (rates(a)[column - 2], rates(b)[column - 2]) {
                (Some(first), Some(second)) => first.cmp(&second),
                (None, None) => return model(),
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
            },
            _ => Ordering::Equal,
        };
        if self.descending {
            order.reverse()
        } else {
            order
        }
    }
}

impl Catalog {
    pub fn load(mode: &DataMode, overrides: Option<PricingPreferences>) -> Result<Self, String> {
        let mut catalog = match mode {
            DataMode::Demo => demo(),
            DataMode::ReadOnly(path) | DataMode::Live(path) => {
                let store = ReadOnlySource::new(path).open()?;
                let (updated, entries) = store
                    .active_model_price_catalog()
                    .map_err(|_| "本地模型价格目录读取失败")?;
                let preferences =
                    PricingPreferences::read(path).map_err(|_| "本机手动报价配置无效")?;
                Self {
                    entries,
                    updated,
                    preferences,
                }
            }
        };
        if let Some(preferences) = overrides {
            validate(&preferences)?;
            catalog.preferences = preferences;
        }
        Ok(catalog)
    }

    pub fn list(&self, filters: &Selection) -> List<'_> {
        let mut providers = BTreeMap::new();
        let mut count = 0;
        let mut rows = Vec::new();
        let manual = &self.preferences.manual_entries;
        let keys: HashSet<_> = manual.iter().map(key).collect();
        let search = filters.search.to_lowercase();
        let terms = search.split_whitespace().collect::<Vec<_>>();
        for (entry, manual) in manual.iter().map(|row| (row, true)).chain(
            self.entries
                .iter()
                .filter(|row| !keys.contains(&key(row)))
                .map(|row| (row, false)),
        ) {
            count += 1;
            *providers.entry(entry.provider_id.as_str()).or_default() += 1;
            if (!filters.provider.is_empty() && entry.provider_id != filters.provider)
                || (filters.manual_only && !manual)
            {
                continue;
            }
            if !terms.is_empty() {
                let text = key(entry).to_lowercase();
                if !terms.iter().all(|term| text.contains(term)) {
                    continue;
                }
            }
            rows.push(Row { entry, manual });
        }
        rows.sort_by(|left, right| filters.compare(left, right));
        List {
            count,
            providers,
            rows,
        }
    }
}

fn demo() -> Catalog {
    let entries = [
        ("anthropic", "claude-haiku-4-5", [1000, 5000, 100, 1250, -1]),
        (
            "anthropic",
            "claude-opus-4-1",
            [15000, 75000, 1500, 18750, -1],
        ),
        (
            "anthropic",
            "claude-sonnet-4-5",
            [3000, 15000, 300, 3750, -1],
        ),
        ("deepseek", "deepseek-chat", [270, 1100, 70, -1, -1]),
        ("deepseek", "deepseek-reasoner", [550, 2190, 140, -1, 2190]),
        ("google", "gemini-3-flash", [300, 2500, 75, -1, 2500]),
        ("google", "gemini-3-pro", [2000, 12000, 200, -1, 12000]),
        ("openai", "gpt-5", [1250, 10000, 125, -1, 10000]),
        ("openai", "gpt-5-mini", [250, 2000, 25, -1, 2000]),
        ("openai", "gpt-5.1", [1250, 10000, 125, -1, 10000]),
        ("custom", "internal-coder-v2", [1200, 4800, 180, 1500, 4800]),
    ];
    let mut prices = entries
        .into_iter()
        .map(|(provider, model, values)| {
            let [input, output, read, write, reasoning] =
                values.map(|value| (value >= 0).then(|| i64::from(value) * 1_000_000));
            Entry {
                provider_id: provider.to_owned(),
                model_id: model.to_owned(),
                input_rate_nanos: input,
                output_rate_nanos: output,
                cache_read_rate_nanos: read,
                cache_write_rate_nanos: write,
                reasoning_rate_nanos: reasoning,
            }
        })
        .collect::<Vec<_>>();
    let manual_entries = prices.pop().into_iter().collect();
    Catalog {
        entries: prices,
        updated: None,
        preferences: PricingPreferences {
            keyword_matching: true,
            manual_entries,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn online_quotes_require_a_matching_symbol_timestamp_and_bounded_rate() {
        let json = r#"{"symbol":"USDCNY","mid":7.145213,"timestamp":"2026-06-23T15:12:00Z","stale":false,"market_state":"closed"}"#;
        let quote = Quote::parse(json.as_bytes()).unwrap();
        assert_eq!(quote.rate, 7_145_213);
        assert!(quote.market_closed);
        for bad in [
            json.replace("USDCNY", "USDJPY"),
            json.replace("7.145213", "0"),
            json.replace("2026-06-23", "bad"),
        ] {
            assert!(Quote::parse(bad.as_bytes()).is_err());
        }
    }

    #[test]
    fn manual_overrides_search_stable_sort_and_rate_rounding_are_consistent() {
        let mut catalog = demo();
        let mut entry = catalog.entries[0].clone();
        entry.input_rate_nanos = Some(0);
        catalog.preferences.manual_entries.push(entry);
        let mut filters = Selection::default();
        let list = catalog.list(&filters);
        assert_eq!((list.count, list.providers.len()), (11, 5));
        assert!(list.rows[0].manual && list.rows[1].manual);
        assert_eq!(list.rows[0].entry.input_rate_nanos, Some(0));
        filters.column = 5;
        filters.descending = true;
        let list = catalog.list(&filters);
        assert!(list
            .rows
            .last()
            .unwrap()
            .entry
            .cache_write_rate_nanos
            .is_none());
        filters.search = "HAIKU  anth".into();
        filters.manual_only = true;
        assert_eq!(catalog.list(&filters).rows.len(), 1);
        assert_eq!(
            formatted_rate(Some(75_000_000), DisplayCurrency::USD),
            "$0.075"
        );
        assert_eq!(formatted_rate(None, DisplayCurrency::USD), "—");
        assert_eq!(formatted_rate(Some(0), DisplayCurrency::USD), "$0");
    }
}
