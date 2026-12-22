use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DomainError {
    #[error("invalid symbol '{0}': must be 6-10 uppercase alphanumeric characters")]
    InvalidSymbol(String),

    #[error("invalid volume {0}: must be positive")]
    NonPositiveVolume(String),

    #[error("volume {volume} outside allowed bounds [{min}, {max}]")]
    LotBoundsExceeded {
        volume: String,
        min: String,
        max: String,
    },

    #[error("volume {volume} is not a multiple of step {step}")]
    InvalidLotStep { volume: String, step: String },

    #[error("invalid price {0}: must be strictly positive")]
    NonPositivePrice(String),

    #[error("invalid order state transition from {from} to {to}")]
    InvalidStateTransition { from: String, to: String },

    #[error("missing required price for order type {0}")]
    MissingOrderPrice(String),

    #[error("invalid stop-loss {sl} / take-profit {tp} relative to reference price {ref_price} for {side}")]
    InvalidSlTp {
        side: String,
        ref_price: String,
        sl: String,
        tp: String,
    },

    #[error("arithmetic overflow during financial calculation")]
    ArithmeticOverflow,
}
