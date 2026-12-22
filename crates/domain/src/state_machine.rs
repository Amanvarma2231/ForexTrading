use chrono::Utc;
use rust_decimal::Decimal;

use crate::error::DomainError;
use crate::types::{Order, OrderStatus};

impl OrderStatus {
    /// Strict state transition matrix for OMS order lifecycle.
    pub fn can_transition_to(self, next: Self) -> bool {
        if self == next {
            // PartiallyFilled can receive additional partial fill updates.
            return matches!(self, Self::PartiallyFilled);
        }
        match self {
            Self::Created => matches!(next, Self::Sent | Self::Rejected | Self::Cancelled),
            Self::Sent => matches!(
                next,
                Self::Accepted
                    | Self::PartiallyFilled
                    | Self::Filled
                    | Self::Rejected
                    | Self::Cancelled
                    | Self::Unknown
            ),
            Self::Unknown => matches!(
                next,
                Self::Accepted
                    | Self::PartiallyFilled
                    | Self::Filled
                    | Self::Rejected
                    | Self::Cancelled
            ),
            Self::Accepted => matches!(
                next,
                Self::PartiallyFilled
                    | Self::Filled
                    | Self::Rejected
                    | Self::Cancelled
                    | Self::Unknown
            ),
            Self::PartiallyFilled => matches!(
                next,
                Self::PartiallyFilled
                    | Self::Filled
                    | Self::Cancelled
                    | Self::Rejected
                    | Self::Unknown
            ),
            Self::Filled | Self::Rejected | Self::Cancelled => false,
        }
    }
}

impl Order {
    pub fn transition_to(&mut self, next: OrderStatus) -> Result<(), DomainError> {
        if !self.status.can_transition_to(next) {
            return Err(DomainError::InvalidStateTransition {
                from: self.status.to_string(),
                to: next.to_string(),
            });
        }
        self.status = next;
        self.updated_at = Utc::now();
        Ok(())
    }

    pub fn apply_fill(
        &mut self,
        fill_qty: Decimal,
        fill_price: Decimal,
    ) -> Result<(), DomainError> {
        if fill_qty <= Decimal::ZERO {
            return Err(DomainError::NonPositiveVolume(fill_qty.to_string()));
        }
        if fill_price <= Decimal::ZERO {
            return Err(DomainError::NonPositivePrice(fill_price.to_string()));
        }

        let prev_notional = self
            .avg_fill_price
            .unwrap_or(Decimal::ZERO)
            .checked_mul(self.filled_volume)
            .ok_or(DomainError::ArithmeticOverflow)?;
        let delta_notional = fill_price
            .checked_mul(fill_qty)
            .ok_or(DomainError::ArithmeticOverflow)?;
        let new_filled = self
            .filled_volume
            .checked_add(fill_qty)
            .ok_or(DomainError::ArithmeticOverflow)?;

        let new_avg = prev_notional
            .checked_add(delta_notional)
            .ok_or(DomainError::ArithmeticOverflow)?
            .checked_div(new_filled)
            .ok_or(DomainError::ArithmeticOverflow)?;

        self.filled_volume = new_filled;
        self.remaining_volume = (self.volume - new_filled).max(Decimal::ZERO);
        self.avg_fill_price = Some(new_avg.round_dp(6));

        let next_status = if self.remaining_volume.is_zero() {
            OrderStatus::Filled
        } else {
            OrderStatus::PartiallyFilled
        };

        self.transition_to(next_status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{OrderType, Side, Symbol, TimeInForce};
    use rust_decimal_macros::dec;

    fn sample_order() -> Order {
        let now = Utc::now();
        Order {
            order_id: "ord_1".into(),
            account_id: "acc_1".into(),
            user_id: "usr_1".into(),
            client_order_id: "cli_1".into(),
            idempotency_key: "idem_1".into(),
            symbol: Symbol::new("EURUSD").unwrap_or_else(|_| unreachable!()),
            side: Side::Buy,
            order_type: OrderType::Market,
            time_in_force: TimeInForce::Gtc,
            volume: dec!(1.00),
            filled_volume: Decimal::ZERO,
            remaining_volume: dec!(1.00),
            limit_price: None,
            stop_price: None,
            max_slippage_points: Some(10),
            stop_loss: None,
            take_profit: None,
            avg_fill_price: None,
            status: OrderStatus::Created,
            lp_id: None,
            reject_reason: None,
            created_at: now,
            updated_at: now,
        }
    }

    #[test]
    fn partial_then_full_fill_updates_vwap() -> Result<(), DomainError> {
        let mut order = sample_order();
        order.transition_to(OrderStatus::Sent)?;
        order.transition_to(OrderStatus::Accepted)?;
        order.apply_fill(dec!(0.40), dec!(1.08000))?;
        assert_eq!(order.status, OrderStatus::PartiallyFilled);
        assert_eq!(order.remaining_volume, dec!(0.60));

        order.apply_fill(dec!(0.60), dec!(1.09000))?;
        assert_eq!(order.status, OrderStatus::Filled);
        assert_eq!(order.remaining_volume, dec!(0.00));
        assert_eq!(order.avg_fill_price, Some(dec!(1.086000)));
        Ok(())
    }

    #[test]
    fn terminal_state_rejects_further_transitions() -> Result<(), DomainError> {
        let mut order = sample_order();
        order.transition_to(OrderStatus::Sent)?;
        order.transition_to(OrderStatus::Rejected)?;
        let res = order.transition_to(OrderStatus::Filled);
        assert!(matches!(
            res,
            Err(DomainError::InvalidStateTransition { .. })
        ));
        Ok(())
    }

    #[test]
    fn timeout_unknown_can_resolve_to_filled() -> Result<(), DomainError> {
        let mut order = sample_order();
        order.transition_to(OrderStatus::Sent)?;
        order.transition_to(OrderStatus::Unknown)?;
        order.apply_fill(dec!(1.00), dec!(1.08500))?;
        assert_eq!(order.status, OrderStatus::Filled);
        Ok(())
    }
}
