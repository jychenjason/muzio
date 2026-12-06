//! Core of muzio, the SystemVerilog debugger: the Design Database, Waveform Files, and the Binding between them.
pub mod active;
pub mod alias;
pub mod binding;
pub mod design;
pub mod search;
pub mod session;
pub mod trace;
pub mod value;
pub mod wave;

pub use binding::{Binding, ScopeBindingRule};
pub use design::DesignDb;
pub use session::Session;
pub use wave::Waveform;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("design database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("waveform: {0}")]
    Wave(#[from] wellen::WellenError),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
