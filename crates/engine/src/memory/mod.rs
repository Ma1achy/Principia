//! Memory: what a configuration costs ([`estimate`]), what the device lets it hold ([`budget`]) and how full that is
//! ([`pressure`]). One count serves the host's slots and the device's buffers.

pub mod budget;
pub mod estimate;
pub mod pressure;

#[cfg(test)]
mod tests;
