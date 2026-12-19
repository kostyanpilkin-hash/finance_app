//! Pure domain logic for Finance (no I/O). Shared by desktop, LAN host and the future server.

pub mod fx;
pub mod money;
pub mod periods;
pub mod zone;

pub use money::{Currency, Money, MoneyError};
pub use zone::Zone;
