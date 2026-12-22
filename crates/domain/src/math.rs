use rust_decimal::Decimal;
use rust_decimal_macros::dec;

use crate::error::DomainError;
use crate::types::{Instrument, Side};

/// Validates lot volume against instrument min, max, and step increments.
pub fn validate_lot_size(volume: Decimal, instrument: &Instrument) -> Result<(), DomainError> {
    if volume <= Decimal::ZERO {
        return Err(DomainError::NonPositiveVolume(volume.to_string()));
    }
    if volume < instrument.min_lot || volume > instrument.max_lot {
        return Err(DomainError::LotBoundsExceeded {
            volume: volume.to_string(),
            min: instrument.min_lot.to_string(),
            max: instrument.max_lot.to_string(),
        });
    }
    if instrument.lot_step > Decimal::ZERO {
        let remainder = volume % instrument.lot_step;
        if !remainder.is_zero() {
            return Err(DomainError::InvalidLotStep {
                volume: volume.to_string(),
                step: instrument.lot_step.to_string(),
            });
        }
    }
    Ok(())
}

/// Validates optional SL/TP levels relative to side and reference execution price.
pub fn validate_sl_tp(
    side: Side,
    ref_price: Decimal,
    stop_loss: Option<Decimal>,
    take_profit: Option<Decimal>,
) -> Result<(), DomainError> {
    if ref_price <= Decimal::ZERO {
        return Err(DomainError::NonPositivePrice(ref_price.to_string()));
    }
    if let Some(sl) = stop_loss {
        if sl <= Decimal::ZERO {
            return Err(DomainError::NonPositivePrice(sl.to_string()));
        }
        let valid = match side {
            Side::Buy => sl < ref_price,
            Side::Sell => sl > ref_price,
        };
        if !valid {
            return Err(DomainError::InvalidSlTp {
                side: side.to_string(),
                ref_price: ref_price.to_string(),
                sl: sl.to_string(),
                tp: take_profit.map(|v| v.to_string()).unwrap_or_default(),
            });
        }
    }
    if let Some(tp) = take_profit {
        if tp <= Decimal::ZERO {
            return Err(DomainError::NonPositivePrice(tp.to_string()));
        }
        let valid = match side {
            Side::Buy => tp > ref_price,
            Side::Sell => tp < ref_price,
        };
        if !valid {
            return Err(DomainError::InvalidSlTp {
                side: side.to_string(),
                ref_price: ref_price.to_string(),
                sl: stop_loss.map(|v| v.to_string()).unwrap_or_default(),
                tp: tp.to_string(),
            });
        }
    }
    Ok(())
}

/// Calculates required initial margin in account currency (USD).
/// notional_quote = volume * contract_size * price
/// margin = notional_quote * margin_rate * quote_to_account_rate
pub fn calculate_required_margin(
    volume: Decimal,
    price: Decimal,
    contract_size: Decimal,
    margin_rate: Decimal,
    quote_to_account_rate: Decimal,
) -> Result<Decimal, DomainError> {
    if volume <= Decimal::ZERO {
        return Err(DomainError::NonPositiveVolume(volume.to_string()));
    }
    if price <= Decimal::ZERO || quote_to_account_rate <= Decimal::ZERO {
        return Err(DomainError::NonPositivePrice(price.to_string()));
    }
    let notional = volume
        .checked_mul(contract_size)
        .and_then(|v| v.checked_mul(price))
        .ok_or(DomainError::ArithmeticOverflow)?;
    let margin = notional
        .checked_mul(margin_rate)
        .and_then(|v| v.checked_mul(quote_to_account_rate))
        .ok_or(DomainError::ArithmeticOverflow)?;
    Ok(margin.round_dp(2))
}

/// Calculates realized or unrealized PnL in account currency (USD).
pub fn calculate_pnl(
    side: Side,
    volume: Decimal,
    open_price: Decimal,
    close_or_mark_price: Decimal,
    contract_size: Decimal,
    quote_to_account_rate: Decimal,
) -> Result<Decimal, DomainError> {
    if volume < Decimal::ZERO {
        return Err(DomainError::NonPositiveVolume(volume.to_string()));
    }
    let price_diff = match side {
        Side::Buy => close_or_mark_price - open_price,
        Side::Sell => open_price - close_or_mark_price,
    };
    let pnl = price_diff
        .checked_mul(volume)
        .and_then(|v| v.checked_mul(contract_size))
        .and_then(|v| v.checked_mul(quote_to_account_rate))
        .ok_or(DomainError::ArithmeticOverflow)?;
    Ok(pnl.round_dp(2))
}

/// Calculates spread in pips using exact decimal division.
pub fn calculate_spread_pips(bid: Decimal, ask: Decimal, pip_size: Decimal) -> Decimal {
    if pip_size <= Decimal::ZERO || ask < bid {
        return Decimal::ZERO;
    }
    ((ask - bid) / pip_size).round_dp(2)
}

/// Applies symmetric half-markup on bid/ask while preserving exact decimal precision.
pub fn apply_markup(
    raw_bid: Decimal,
    raw_ask: Decimal,
    markup_pips: Decimal,
    pip_size: Decimal,
    digits: u32,
) -> (Decimal, Decimal) {
    if markup_pips <= Decimal::ZERO || pip_size <= Decimal::ZERO {
        return (raw_bid.round_dp(digits), raw_ask.round_dp(digits));
    }
    let half_markup = (markup_pips * pip_size) / dec!(2);
    let bid = (raw_bid - half_markup).round_dp(digits);
    let ask = (raw_ask + half_markup).round_dp(digits);
    (bid, ask)
}

/// Computes quote-to-USD conversion rate from symbol & current mid price.
pub fn quote_to_usd_rate(symbol: &str, current_mid: Decimal) -> Decimal {
    if symbol.ends_with("USD") {
        Decimal::ONE
    } else if symbol.starts_with("USD") && current_mid > Decimal::ZERO {
        Decimal::ONE / current_mid
    } else {
        match symbol {
            "EURGBP" => dec!(1.27),
            "EURJPY" | "GBPJPY" => dec!(1) / dec!(152.40),
            "EURINR" => dec!(1) / dec!(84.90),
            _ => Decimal::ONE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Symbol;

    fn eurusd_instrument() -> Instrument {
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
            trading_hours: "24/5 Sun 22:00 - Fri 22:00 UTC".into(),
            enabled: true,
        }
    }

    #[test]
    fn margin_calculation_uses_exact_decimals() -> Result<(), DomainError> {
        // 0.10 lot EURUSD at 1.08500, 100k contract, 3.33% margin => 361.305 -> 361.30 (banker's rounding)
        let margin = calculate_required_margin(
            dec!(0.10),
            dec!(1.08500),
            dec!(100000),
            dec!(0.0333),
            dec!(1),
        )?;
        assert_eq!(margin, dec!(361.30));
        Ok(())
    }

    #[test]
    fn buy_and_sell_pnl_calculations() -> Result<(), DomainError> {
        let buy_pnl = calculate_pnl(
            Side::Buy,
            dec!(0.10),
            dec!(1.08000),
            dec!(1.08500),
            dec!(100000),
            dec!(1),
        )?;
        assert_eq!(buy_pnl, dec!(50.00));

        let sell_pnl = calculate_pnl(
            Side::Sell,
            dec!(0.20),
            dec!(152.500),
            dec!(152.000),
            dec!(100000),
            dec!(1) / dec!(152.000),
        )?;
        assert_eq!(sell_pnl, dec!(65.79));
        Ok(())
    }

    #[test]
    fn markup_widens_bid_ask_symmetrically() {
        let (bid, ask) = apply_markup(dec!(1.08500), dec!(1.08504), dec!(0.4), dec!(0.0001), 5);
        assert_eq!(bid, dec!(1.08498));
        assert_eq!(ask, dec!(1.08506));
        assert_eq!(calculate_spread_pips(bid, ask, dec!(0.0001)), dec!(0.80));
    }

    #[test]
    fn lot_validation_enforces_step_and_bounds() {
        let inst = eurusd_instrument();
        assert!(validate_lot_size(dec!(0.10), &inst).is_ok());
        assert!(validate_lot_size(dec!(0.005), &inst).is_err());
        assert!(validate_lot_size(dec!(0.015), &inst).is_err());
        assert!(validate_lot_size(dec!(60.00), &inst).is_err());
    }
}
