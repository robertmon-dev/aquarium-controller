#[cfg(target_os = "espidf")]
pub use hw::Mcp23017Registers;

#[cfg(target_os = "espidf")]
mod hw {
    use aquarium_core::protocol::mcp23017::{BusFault, ExpanderRegisters};

    use super::super::shared::I2cChannel;

    const MAX_WRITE: usize = 2;

    pub struct Mcp23017Registers<'d> {
        i2c: I2cChannel<'d>,
        address: u8,
    }

    impl<'d> Mcp23017Registers<'d> {
        pub fn new(i2c: I2cChannel<'d>, address: u8) -> Self {
            Self { i2c, address }
        }
    }

    impl ExpanderRegisters for Mcp23017Registers<'_> {
        fn write(&mut self, register: u8, bytes: &[u8]) -> Result<(), BusFault> {
            let mut frame = [0_u8; MAX_WRITE + 1];
            let frame = frame.get_mut(..=bytes.len()).ok_or(BusFault)?;
            frame[0] = register;
            frame[1..].copy_from_slice(bytes);
            self.i2c.write(self.address, frame).map_err(|error| {
                tracing::debug!(%error, register, "MCP23017 transaction failed");
                BusFault
            })
        }

        fn read(&mut self, register: u8, buffer: &mut [u8]) -> Result<(), BusFault> {
            self.i2c
                .write_read(self.address, &[register], buffer)
                .map_err(|error| {
                    tracing::debug!(%error, register, "MCP23017 transaction failed");
                    BusFault
                })
        }
    }
}
