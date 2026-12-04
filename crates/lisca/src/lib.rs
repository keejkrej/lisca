//! Shared domain logic and persisted kernel types for LiSCA workspaces.

pub mod aligner;
pub mod analysis;
#[cfg(feature = "app")]
use font_kit as _;
pub mod config;
pub mod domain;
pub mod image_source;
pub mod inference;
pub mod migrations;
#[cfg(feature = "smart")]
mod onnx;
pub mod roi;
#[cfg(feature = "smart")]
pub mod smart;
mod tiff_io;
