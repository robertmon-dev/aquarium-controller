#[cfg(target_os = "espidf")]
pub type FloatAdapter<'d> = aquarium_core::protocol::mcp23017::ExpanderFloatPins<
    super::i2c::mcp23017::Mcp23017Registers<'d>,
>;
