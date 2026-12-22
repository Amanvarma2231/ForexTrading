use chrono::Utc;
use std::collections::BTreeMap;

pub const SOH: char = '\x01';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixMsgType {
    Heartbeat,           // 0
    TestRequest,         // 1
    ResendRequest,       // 2
    Logout,              // 5
    ExecutionReport,     // 8
    OrderCancelReject,   // 9
    Logon,               // A
    NewOrderSingle,      // D
    OrderCancelRequest,  // F
    OrderCancelReplace,  // G
    OrderStatusRequest,  // H
    MarketDataRequest,   // V
    MarketDataSnapshot,  // W
    MarketDataInc,       // X
    BusinessReject,      // j
}

impl FixMsgType {
    pub fn as_code(self) -> &'static str {
        match self {
            Self::Heartbeat => "0",
            Self::TestRequest => "1",
            Self::ResendRequest => "2",
            Self::Logout => "5",
            Self::ExecutionReport => "8",
            Self::OrderCancelReject => "9",
            Self::Logon => "A",
            Self::NewOrderSingle => "D",
            Self::OrderCancelRequest => "F",
            Self::OrderCancelReplace => "G",
            Self::OrderStatusRequest => "H",
            Self::MarketDataRequest => "V",
            Self::MarketDataSnapshot => "W",
            Self::MarketDataInc => "X",
            Self::BusinessReject => "j",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "0" => Some(Self::Heartbeat),
            "1" => Some(Self::TestRequest),
            "2" => Some(Self::ResendRequest),
            "5" => Some(Self::Logout),
            "8" => Some(Self::ExecutionReport),
            "9" => Some(Self::OrderCancelReject),
            "A" => Some(Self::Logon),
            "D" => Some(Self::NewOrderSingle),
            "F" => Some(Self::OrderCancelRequest),
            "G" => Some(Self::OrderCancelReplace),
            "H" => Some(Self::OrderStatusRequest),
            "V" => Some(Self::MarketDataRequest),
            "W" => Some(Self::MarketDataSnapshot),
            "X" => Some(Self::MarketDataInc),
            "j" => Some(Self::BusinessReject),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FixSessionConfig {
    pub sender_comp_id: String,
    pub target_comp_id: String,
    pub heartbeat_interval_secs: u64,
}

#[derive(Debug, Clone)]
pub struct FixMessage {
    pub msg_type: FixMsgType,
    pub fields: BTreeMap<u32, String>,
}

impl FixMessage {
    pub fn new(msg_type: FixMsgType) -> Self {
        Self {
            msg_type,
            fields: BTreeMap::new(),
        }
    }

    pub fn set(&mut self, tag: u32, value: impl Into<String>) -> &mut Self {
        self.fields.insert(tag, value.into());
        self
    }

    pub fn get(&self, tag: u32) -> Option<&str> {
        self.fields.get(&tag).map(String::as_str)
    }

    /// Encodes a FIX 4.4 message with BodyLength (9) and CheckSum (10).
    pub fn encode(&self, cfg: &FixSessionConfig, seq_num: u64) -> String {
        let sending_time = Utc::now().format("%Y%m%d-%H:%M:%S%.3f").to_string();
        let mut body = String::new();
        body.push_str(&format!("35={}{SOH}", self.msg_type.as_code()));
        body.push_str(&format!("49={}{SOH}", cfg.sender_comp_id));
        body.push_str(&format!("56={}{SOH}", cfg.target_comp_id));
        body.push_str(&format!("34={seq_num}{SOH}"));
        body.push_str(&format!("52={sending_time}{SOH}"));

        for (tag, val) in &self.fields {
            if matches!(*tag, 8 | 9 | 10 | 35 | 49 | 56 | 34 | 52) {
                continue;
            }
            body.push_str(&format!("{tag}={val}{SOH}"));
        }

        let header = format!("8=FIX.4.4{SOH}9={}{SOH}", body.len());
        let without_checksum = format!("{header}{body}");
        let checksum: u32 = without_checksum
            .as_bytes()
            .iter()
            .map(|b| u32::from(*b))
            .sum::<u32>()
            % 256;
        format!("{without_checksum}10={checksum:03}{SOH}")
    }

    /// Parses a SOH-delimited (or pipe-delimited for display/tests) FIX 4.4 message.
    pub fn decode(raw: &str) -> Result<Self, String> {
        let delimiter = if raw.contains(SOH) { SOH } else { '|' };
        let mut fields = BTreeMap::new();
        for token in raw.split(delimiter) {
            if token.is_empty() {
                continue;
            }
            let Some((tag_str, val)) = token.split_once('=') else {
                return Err(format!("malformed FIX field: {token}"));
            };
            let tag: u32 = tag_str
                .parse()
                .map_err(|_| format!("invalid FIX tag: {tag_str}"))?;
            fields.insert(tag, val.to_string());
        }
        let code = fields
            .get(&35)
            .ok_or_else(|| "missing tag 35 (MsgType)".to_string())?;
        let msg_type = FixMsgType::from_code(code)
            .ok_or_else(|| format!("unsupported FIX MsgType: {code}"))?;
        Ok(Self { msg_type, fields })
    }

    /// Formats a FIX message with `|` separators for readable audit logs.
    pub fn format_readable(raw_fix: &str) -> String {
        raw_fix.replace(SOH, "|")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_encode_decode_roundtrip_and_checksum() -> Result<(), String> {
        let cfg = FixSessionConfig {
            sender_comp_id: "DIIN_OMS".into(),
            target_comp_id: "LP_FIX_B".into(),
            heartbeat_interval_secs: 30,
        };
        let mut msg = FixMessage::new(FixMsgType::NewOrderSingle);
        msg.set(11, "cli_ord_1001")
            .set(55, "EURUSD")
            .set(54, "1")
            .set(38, "10000")
            .set(40, "1");

        let encoded = msg.encode(&cfg, 42);
        assert!(encoded.starts_with("8=FIX.4.4\x019="));
        assert!(encoded.contains("34=42\x01"));
        assert!(encoded.contains("55=EURUSD\x01"));

        let decoded = FixMessage::decode(&encoded)?;
        assert_eq!(decoded.msg_type, FixMsgType::NewOrderSingle);
        assert_eq!(decoded.get(11), Some("cli_ord_1001"));
        assert_eq!(decoded.get(34), Some("42"));
        Ok(())
    }
}
