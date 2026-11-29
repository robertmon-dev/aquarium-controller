pub use aquarium_core::protocol::xkc_y25::{FilterConfig, Polarity};

#[cfg(target_os = "espidf")]
pub type Xkc25Adapter<'d> =
    aquarium_core::protocol::mcp23017::LevelPins<super::i2c::mcp23017::Mcp23017Registers<'d>>;
