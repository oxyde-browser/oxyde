//! GLSL ES 1.00 and 3.00: from source text to [`crate::vm::Code`].
//!
//! [`preprocess`](pp::preprocess) turns the text into tokens,
//! [`parse`](parser::parse) into a tree, and [`generate`](codegen::generate)
//! checks types and writes the instructions of the shader machine. Every
//! function is expanded at its call sites: GLSL forbids recursion.
//!
//! Shader text comes from web pages, so it is hostile: tree depth, macro
//! expansion, registers and instructions are all bounded.

pub(crate) mod ast;
pub(crate) mod builtins;
pub(crate) mod codegen;
pub(crate) mod optimize;
pub(crate) mod parser;
pub(crate) mod pp;
pub(crate) mod types;

pub(crate) use codegen::{Compiled, UniformDecl};

/// Stage a shader is written for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Vertex,
    Fragment,
}

/// What stops a compilation: the line and what is wrong there.
#[derive(Debug)]
pub(crate) struct Error {
    pub(crate) line: u32,
    pub(crate) message: String,
}

pub(crate) type Result<T> = std::result::Result<T, Error>;

pub(crate) fn error<T>(line: u32, message: impl Into<String>) -> Result<T> {
    Err(Error {
        line,
        message: message.into(),
    })
}

/// Compiles the text of a shader. `version_2` allows `#version 300 es`.
///
/// # Errors
/// The information log that `getShaderInfoLog` gives.
pub(crate) fn compile(
    source: &str,
    stage: Stage,
    version_2: bool,
) -> std::result::Result<Compiled, String> {
    let run = || {
        let (tokens, version) = pp::preprocess(source, version_2)?;
        let unit = parser::parse(tokens, version)?;
        codegen::generate(&unit, stage, version)
    };
    run().map_err(|e: Error| format!("ERROR: 0:{}: {}\n", e.line, e.message))
}
