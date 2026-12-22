use forex_domain::{
    calculate_required_margin, quote_to_usd_rate, validate_lot_size, validate_sl_tp, Account,
    AccountMode, AccountStatus, Instrument, OrderType, Position, Quote, Side,
};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskPolicy {
    pub kill_switch_active: bool,
    pub demo_mode_enforced: bool,
    pub max_order_lots: Decimal,
    pub max_net_exposure_lots: Decimal,
    pub max_price_deviation_pips: Decimal,
    pub margin_call_level_pct: Decimal,
    pub stop_out_level_pct: Decimal,
    pub stale_quote_ms: u64,
    pub commission_per_lot_usd: Decimal,
}

impl Default for RiskPolicy {
    fn default() -> Self {
        Self {
            kill_switch_active: false,
            demo_mode_enforced: true,
            max_order_lots: dec!(20.00),
            max_net_exposure_lots: dec!(100.00),
            max_price_deviation_pips: dec!(25.0),
            margin_call_level_pct: dec!(100.0),
            stop_out_level_pct: dec!(50.0),
            stale_quote_ms: 2000,
            commission_per_lot_usd: dec!(3.50),
        }
    }
}

#[derive(Debug, Error)]
pub enum RiskRejection {
    #[error("KILL_SWITCH_ACTIVE: trading is halted by global kill switch")]
    KillSwitchActive,

    #[error(
        "COMPLIANCE_GATE_DEMO_ONLY: real-money live trading is blocked pending RBI/legal clearance"
    )]
    ComplianceDemoOnly,

    #[error("ACCOUNT_RESTRICTED: account status '{0}' does not permit opening orders")]
    AccountRestricted(String),

    #[error("SYMBOL_DISABLED: instrument '{0}' is currently disabled")]
    SymbolDisabled(String),

    #[error("STALE_QUOTE: market quote for '{0}' is stale or unavailable")]
    StaleQuote(String),

    #[error("INVALID_LOT_SIZE: {0}")]
    InvalidLotSize(String),

    #[error("MAX_ORDER_LOTS_EXCEEDED: requested {requested} exceeds limit {limit}")]
    MaxOrderLotsExceeded { requested: String, limit: String },

    #[error("EXPOSURE_LIMIT_EXCEEDED: projected net exposure {projected} exceeds {limit}")]
    ExposureLimitExceeded { projected: String, limit: String },

    #[error(
        "PRICE_DEVIATION: requested price deviates by {deviation_pips} pips (limit {limit_pips})"
    )]
    PriceDeviation {
        deviation_pips: String,
        limit_pips: String,
    },

    #[error("INSUFFICIENT_MARGIN: required {required} USD exceeds free margin {free_margin} USD")]
    InsufficientMargin {
        required: String,
        free_margin: String,
    },

    #[error("INVALID_SL_TP: {0}")]
    InvalidSlTp(String),
}

impl RiskRejection {
    pub fn error_code(&self) -> &'static str {
        match self {
            Self::KillSwitchActive => "KILL_SWITCH_ACTIVE",
            Self::ComplianceDemoOnly => "COMPLIANCE_GATE_DEMO_ONLY",
            Self::AccountRestricted(_) => "ACCOUNT_RESTRICTED",
            Self::SymbolDisabled(_) => "SYMBOL_DISABLED",
            Self::StaleQuote(_) => "STALE_QUOTE",
            Self::InvalidLotSize(_) => "INVALID_LOT_SIZE",
            Self::MaxOrderLotsExceeded { .. } => "MAX_ORDER_LOTS_EXCEEDED",
            Self::ExposureLimitExceeded { .. } => "EXPOSURE_LIMIT_EXCEEDED",
            Self::PriceDeviation { .. } => "PRICE_DEVIATION",
            Self::InsufficientMargin { .. } => "INSUFFICIENT_MARGIN",
            Self::InvalidSlTp(_) => "INVALID_SL_TP",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PreTradeCheckInput<'a> {
    pub policy: &'a RiskPolicy,
    pub account: &'a Account,
    pub instrument: &'a Instrument,
    pub quote: &'a Quote,
    pub quote_is_stale: bool,
    pub open_positions: &'a [Position],
    pub side: Side,
    pub order_type: OrderType,
    pub volume: Decimal,
    pub limit_price: Option<Decimal>,
    pub stop_price: Option<Decimal>,
    pub stop_loss: Option<Decimal>,
    pub take_profit: Option<Decimal>,
}

#[derive(Debug, Clone)]
pub struct PreTradeCheckResult {
    pub reference_price: Decimal,
    pub required_margin: Decimal,
    pub estimated_commission: Decimal,
}

/// Executes all mandatory server-side pre-trade risk & compliance checks.
pub fn check_pre_trade(
    input: PreTradeCheckInput<'_>,
) -> Result<PreTradeCheckResult, RiskRejection> {
    let policy = input.policy;

    if policy.kill_switch_active {
        return Err(RiskRejection::KillSwitchActive);
    }

    if policy.demo_mode_enforced && input.account.mode == AccountMode::Live {
        return Err(RiskRejection::ComplianceDemoOnly);
    }

    if matches!(
        input.account.status,
        AccountStatus::Suspended | AccountStatus::Closed
    ) {
        return Err(RiskRejection::AccountRestricted(format!(
            "{:?}",
            input.account.status
        )));
    }

    if !input.instrument.enabled {
        return Err(RiskRejection::SymbolDisabled(
            input.instrument.symbol.to_string(),
        ));
    }

    if input.quote_is_stale {
        return Err(RiskRejection::StaleQuote(
            input.instrument.symbol.to_string(),
        ));
    }

    validate_lot_size(input.volume, input.instrument)
        .map_err(|e| RiskRejection::InvalidLotSize(e.to_string()))?;

    if input.volume > policy.max_order_lots {
        return Err(RiskRejection::MaxOrderLotsExceeded {
            requested: input.volume.to_string(),
            limit: policy.max_order_lots.to_string(),
        });
    }

    let market_ref = match input.side {
        Side::Buy => input.quote.ask,
        Side::Sell => input.quote.bid,
    };

    let ref_price = match input.order_type {
        OrderType::Market => market_ref,
        OrderType::Limit => input.limit_price.unwrap_or(market_ref),
        OrderType::Stop => input.stop_price.unwrap_or(market_ref),
        OrderType::StopLimit => input.limit_price.or(input.stop_price).unwrap_or(market_ref),
    };

    // Guard against extreme off-market limit/stop orders if price deviation limit is exceeded
    if input.order_type == OrderType::Market {
        if let Some(lp) = input.limit_price {
            let dev_pips = ((lp - market_ref).abs() / input.instrument.pip_size).round_dp(2);
            if dev_pips > policy.max_price_deviation_pips {
                return Err(RiskRejection::PriceDeviation {
                    deviation_pips: dev_pips.to_string(),
                    limit_pips: policy.max_price_deviation_pips.to_string(),
                });
            }
        }
    }

    validate_sl_tp(input.side, ref_price, input.stop_loss, input.take_profit)
        .map_err(|e| RiskRejection::InvalidSlTp(e.to_string()))?;

    // Net exposure check for the target symbol
    let current_net: Decimal = input
        .open_positions
        .iter()
        .filter(|p| p.symbol == input.instrument.symbol)
        .map(|p| match p.side {
            Side::Buy => p.volume,
            Side::Sell => -p.volume,
        })
        .sum();
    let delta = match input.side {
        Side::Buy => input.volume,
        Side::Sell => -input.volume,
    };
    let projected_net = (current_net + delta).abs();
    if projected_net > policy.max_net_exposure_lots {
        return Err(RiskRejection::ExposureLimitExceeded {
            projected: projected_net.to_string(),
            limit: policy.max_net_exposure_lots.to_string(),
        });
    }

    let mid = (input.quote.bid + input.quote.ask) / dec!(2);
    let q2usd = quote_to_usd_rate(input.instrument.symbol.as_str(), mid);
    let required_margin = calculate_required_margin(
        input.volume,
        ref_price,
        input.instrument.contract_size,
        input.instrument.margin_rate,
        q2usd,
    )
    .map_err(|e| RiskRejection::InvalidLotSize(e.to_string()))?;

    if required_margin > input.account.free_margin {
        return Err(RiskRejection::InsufficientMargin {
            required: required_margin.to_string(),
            free_margin: input.account.free_margin.to_string(),
        });
    }

    let estimated_commission = (input.volume * policy.commission_per_lot_usd).round_dp(2);

    Ok(PreTradeCheckResult {
        reference_price: ref_price,
        required_margin,
        estimated_commission,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use forex_domain::Symbol;

    fn test_account(free_margin: Decimal) -> Account {
        Account {
            account_id: "acc_1".into(),
            user_id: "usr_1".into(),
            mode: AccountMode::Demo,
            status: AccountStatus::Active,
            currency: "USD".into(),
            balance: free_margin,
            equity: free_margin,
            margin_used: Decimal::ZERO,
            free_margin,
            margin_level_pct: None,
            unrealized_pnl: Decimal::ZERO,
            realized_pnl_today: Decimal::ZERO,
            leverage: 30,
            margin_call_level_pct: dec!(100),
            stop_out_level_pct: dec!(50),
            updated_at: Utc::now(),
        }
    }

    fn test_inst() -> Instrument {
        Instrument {
            symbol: Symbol::new("EURUSD").unwrap_or_else(|_| unreachable!()),
            description: "Euro vs US Dollar".into(),
            base_currency: "EUR".into(),
            quote_currency: "USD".into(),
            digits: 5,
            pip_size: dec!(0.0001),
            contract_size: dec!(100000),
            min_lot: dec!(0.01),
            max_lot: dec!(50.00),
            lot_step: dec!(0.01),
            margin_rate: dec!(0.0333),
            markup_pips: dec!(0.2),
            swap_long: dec!(-4.5),
            swap_short: dec!(1.8),
            trading_hours: "24/5".into(),
            enabled: true,
        }
    }

    fn test_quote() -> Quote {
        Quote {
            symbol: Symbol::new("EURUSD").unwrap_or_else(|_| unreachable!()),
            bid: dec!(1.08448),
            ask: dec!(1.08456),
            spread_pips: dec!(0.8),
            high_24h: dec!(1.08900),
            low_24h: dec!(1.08000),
            lp_id: "LP-SIM-A".into(),
            timestamp: Utc::now(),
        }
    }

    #[test]
    fn insufficient_margin_rejected() {
        let policy = RiskPolicy::default();
        let acc = test_account(dec!(100.00));
        let inst = test_inst();
        let quote = test_quote();
        let res = check_pre_trade(PreTradeCheckInput {
            policy: &policy,
            account: &acc,
            instrument: &inst,
            quote: &quote,
            quote_is_stale: false,
            open_positions: &[],
            side: Side::Buy,
            order_type: OrderType::Market,
            volume: dec!(1.00),
            limit_price: None,
            stop_price: None,
            stop_loss: None,
            take_profit: None,
        });
        assert!(matches!(res, Err(RiskRejection::InsufficientMargin { .. })));
    }

    #[test]
    fn kill_switch_blocks_all_orders() {
        let policy = RiskPolicy {
            kill_switch_active: true,
            ..Default::default()
        };
        let acc = test_account(dec!(50000.00));
        let inst = test_inst();
        let quote = test_quote();
        let res = check_pre_trade(PreTradeCheckInput {
            policy: &policy,
            account: &acc,
            instrument: &inst,
            quote: &quote,
            quote_is_stale: false,
            open_positions: &[],
            side: Side::Buy,
            order_type: OrderType::Market,
            volume: dec!(0.10),
            limit_price: None,
            stop_price: None,
            stop_loss: None,
            take_profit: None,
        });
        assert!(matches!(res, Err(RiskRejection::KillSwitchActive)));
    }
}
