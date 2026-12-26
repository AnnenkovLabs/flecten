//! What modules exchange with a session.

use fl_proto::modules::{ModuleFrameRequest, ModuleReference};

/// Text of modules for the model with the modules in it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModuleDelivery {
    pub text: String,
    pub references: Vec<ModuleReference>,
}

/// A request from the page of a module.
#[derive(Debug, Clone, PartialEq)]
pub struct ModuleSurfaceInput {
    pub name: String,
    pub surface: String,
    pub revision: String,
    pub request: ModuleFrameRequest,
}
