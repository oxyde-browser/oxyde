//! Shaders, programs and their uniforms.

use std::sync::Arc;

use super::{Context, Object, Parameter, ProgramObject, Shader, UNITS};
use crate::gl;
use crate::glsl::types::{Base, Type};
use crate::glsl::{self, Stage};
use crate::program::{MAX_ATTRIBUTES, Program, type_enum};

/// Name and type of an attribute, a uniform or a captured value.
#[derive(Clone, Debug)]
#[expect(missing_docs, reason = "fields of WebGLActiveInfo")]
pub struct ActiveInfo {
    pub name: String,
    pub size: u32,
    pub ty: u32,
}

/// Values given to a uniform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UniformData {
    /// `uniform1f`…: number of components.
    Float(u8),
    /// `uniform1i`…
    Int(u8),
    /// `uniform1ui`…
    Uint(u8),
    /// `uniformMatrix2fv`…: columns, rows, transposed.
    Matrix(u8, u8, bool),
}

impl Context {
    /// `createShader`.
    pub fn create_shader(&mut self, kind: u32) -> u32 {
        if !matches!(kind, gl::VERTEX_SHADER | gl::FRAGMENT_SHADER) {
            self.fail(gl::INVALID_ENUM);
            return 0;
        }
        // Counted as the others.
        let id = self.create(Object::Sync);
        if self.syncs.remove(&id).is_none() {
            return 0;
        }
        let shader = Shader {
            kind,
            source: String::new(),
            compiled: None,
            log: String::new(),
            deleted: false,
        };
        self.shaders.insert(id, shader);
        id
    }

    /// `shaderSource`.
    pub fn shader_source(&mut self, id: u32, source: String) {
        match self.shaders.get_mut(&id) {
            Some(shader) => shader.source = source,
            None => self.fail(gl::INVALID_VALUE),
        }
    }

    /// `getShaderSource`.
    #[must_use]
    pub fn get_shader_source(&self, id: u32) -> Option<&str> {
        self.shaders.get(&id).map(|s| &*s.source)
    }

    /// `compileShader`.
    pub fn compile_shader(&mut self, id: u32) {
        let version_2 = self.options.version_2;
        let Some(shader) = self.shaders.get_mut(&id) else {
            return self.fail(gl::INVALID_VALUE);
        };
        let stage = if shader.kind == gl::VERTEX_SHADER {
            Stage::Vertex
        } else {
            Stage::Fragment
        };
        (shader.compiled, shader.log) = match glsl::compile(&shader.source, stage, version_2) {
            Ok(compiled) => (Some(Arc::new(compiled)), String::new()),
            Err(log) => (None, log),
        };
    }

    /// `getShaderInfoLog`.
    #[must_use]
    pub fn shader_log(&self, id: u32) -> Option<&str> {
        self.shaders.get(&id).map(|s| &*s.log)
    }

    /// `getShaderParameter`.
    pub fn shader_parameter(&mut self, id: u32, name: u32) -> Parameter {
        let Some(shader) = self.shaders.get(&id) else {
            self.fail(gl::INVALID_VALUE);
            return Parameter::Null;
        };
        match name {
            gl::COMPILE_STATUS => Parameter::Bool(shader.compiled.is_some()),
            gl::DELETE_STATUS => Parameter::Bool(shader.deleted),
            gl::SHADER_TYPE => Parameter::Number(f64::from(shader.kind)),
            _ => {
                self.fail(gl::INVALID_ENUM);
                Parameter::Null
            }
        }
    }

    fn program_mut(&mut self, id: u32) -> Option<&mut ProgramObject> {
        if !self.programs.contains_key(&id) {
            self.fail(gl::INVALID_VALUE);
        }
        self.programs.get_mut(&id)
    }

    /// `attachShader`.
    pub fn attach_shader(&mut self, program: u32, shader: u32) {
        let Some(kind) = self.shaders.get(&shader).map(|s| s.kind) else {
            return self.fail(gl::INVALID_VALUE);
        };
        let Some(program) = self.program_mut(program) else {
            return;
        };
        let place = &mut program.shaders[usize::from(kind == gl::FRAGMENT_SHADER)];
        if *place == 0 {
            *place = shader;
        } else {
            self.fail(gl::INVALID_OPERATION);
        }
    }

    /// `detachShader`.
    pub fn detach_shader(&mut self, program: u32, shader: u32) {
        let Some(program) = self.program_mut(program) else {
            return;
        };
        match program
            .shaders
            .iter_mut()
            .find(|s| **s == shader && shader != 0)
        {
            Some(place) => *place = 0,
            None => return self.fail(gl::INVALID_OPERATION),
        }
        self.sweep();
    }

    /// `getAttachedShaders`.
    pub fn attached_shaders(&mut self, program: u32) -> Option<Vec<u32>> {
        let program = self.program_mut(program)?;
        Some(
            program
                .shaders
                .iter()
                .copied()
                .filter(|s| *s != 0)
                .collect(),
        )
    }

    /// `bindAttribLocation`.
    pub fn bind_attribute_location(&mut self, program: u32, location: u32, name: &str) {
        if location as usize >= MAX_ATTRIBUTES {
            return self.fail(gl::INVALID_VALUE);
        }
        if name.starts_with("gl_") {
            return self.fail(gl::INVALID_OPERATION);
        }
        if let Some(program) = self.program_mut(program)
            && program.bound.len() < 4096
        {
            program.bound.insert(name.to_owned(), location);
        }
    }

    /// `transformFeedbackVaryings`.
    pub fn feedback_varyings(&mut self, program: u32, names: Vec<String>, mode: u32) {
        if !matches!(mode, gl::INTERLEAVED_ATTRIBS | gl::SEPARATE_ATTRIBS) {
            return self.fail(gl::INVALID_ENUM);
        }
        let separate = mode == gl::SEPARATE_ATTRIBS;
        if separate && names.len() > super::FEEDBACK_BINDINGS {
            return self.fail(gl::INVALID_VALUE);
        }
        if let Some(program) = self.program_mut(program) {
            program.varyings = names;
            program.separate = separate;
        }
    }

    /// `linkProgram`.
    pub fn link_program(&mut self, id: u32) {
        let feeding = self
            .feedbacks
            .values()
            .any(|f| f.active.is_some() && f.program == id);
        if feeding {
            return self.fail(gl::INVALID_OPERATION);
        }
        let Some(program) = self.programs.get_mut(&id) else {
            return self.fail(gl::INVALID_VALUE);
        };
        let [vertex, fragment] = program
            .shaders
            .map(|s| self.shaders.get(&s).and_then(|s| s.compiled.clone()));
        program.links = program.links.wrapping_add(1);
        let linked = match (vertex, fragment) {
            (Some(vertex), Some(fragment)) => Program::link(
                &vertex,
                &fragment,
                &program.bound,
                &program.varyings,
                program.separate,
            ),
            _ => Err("a vertex shader and a fragment shader must be compiled".to_owned()),
        };
        (program.linked, program.log) = match linked {
            Ok(linked) => (Some(Box::new(linked)), String::new()),
            Err(log) => (None, log),
        };
    }

    /// `getProgramInfoLog`.
    #[must_use]
    pub fn program_log(&self, id: u32) -> Option<&str> {
        self.programs.get(&id).map(|p| &*p.log)
    }

    /// `validateProgram`: nothing that linking does not check.
    pub fn validate_program(&mut self, id: u32) {
        self.program_mut(id);
    }

    /// `getProgramParameter`.
    pub fn program_parameter(&mut self, id: u32, name: u32) -> Parameter {
        let new = self.options.version_2;
        let Some(program) = self.program_mut(id) else {
            return Parameter::Null;
        };
        let linked = program.linked.as_deref();
        let count = |f: fn(&Program) -> usize| {
            #[expect(clippy::cast_precision_loss, reason = "small number")]
            Parameter::Number(linked.map_or(0, f) as f64)
        };
        match name {
            gl::DELETE_STATUS => Parameter::Bool(program.deleted),
            gl::LINK_STATUS | gl::VALIDATE_STATUS => Parameter::Bool(linked.is_some()),
            gl::ATTACHED_SHADERS => {
                let count = program.shaders.iter().filter(|s| **s != 0).count();
                #[expect(clippy::cast_precision_loss, reason = "2 at most")]
                Parameter::Number(count as f64)
            }
            gl::ACTIVE_ATTRIBUTES => count(|p| p.attributes.len()),
            gl::ACTIVE_UNIFORMS => count(|p| p.uniforms.len()),
            gl::ACTIVE_UNIFORM_BLOCKS if new => count(|p| p.blocks.len()),
            gl::TRANSFORM_FEEDBACK_VARYINGS if new => count(|p| p.captured.len()),
            gl::TRANSFORM_FEEDBACK_BUFFER_MODE if new => {
                let separate = program.separate;
                Parameter::Number(f64::from(if separate {
                    gl::SEPARATE_ATTRIBS
                } else {
                    gl::INTERLEAVED_ATTRIBS
                }))
            }
            _ => {
                self.fail(gl::INVALID_ENUM);
                Parameter::Null
            }
        }
    }

    /// `useProgram`.
    pub fn use_program(&mut self, id: u32) {
        let feeding = self
            .feedbacks
            .get(&self.feedback)
            .is_some_and(|f| f.active.is_some() && !f.paused);
        let ready = id == 0 || self.programs.get(&id).is_some_and(|p| p.linked.is_some());
        if feeding || !ready {
            return self.fail(gl::INVALID_OPERATION);
        }
        let old = std::mem::replace(&mut self.program, id);
        if old != id && self.programs.get(&old).is_some_and(|p| p.deleted) {
            self.sweep();
        }
    }

    /// A linked program, or an error.
    fn linked(&mut self, id: u32) -> Option<&Program> {
        let error = match self.programs.get(&id) {
            None => gl::INVALID_VALUE,
            Some(p) if p.linked.is_none() => gl::INVALID_OPERATION,
            Some(_) => return self.programs.get(&id)?.linked.as_deref(),
        };
        self.fail(error);
        None
    }

    /// `getActiveAttrib`.
    pub fn active_attribute(&mut self, program: u32, index: u32) -> Option<ActiveInfo> {
        let found = self
            .linked(program)?
            .attributes
            .get(index as usize)
            .map(|a| ActiveInfo {
                name: a.name.clone(),
                size: 1,
                ty: type_enum(&a.ty),
            });
        if found.is_none() {
            self.fail(gl::INVALID_VALUE);
        }
        found
    }

    /// `getActiveUniform`.
    pub fn active_uniform(&mut self, program: u32, index: u32) -> Option<ActiveInfo> {
        let found = self
            .linked(program)?
            .uniforms
            .get(index as usize)
            .map(|u| ActiveInfo {
                name: match u.array {
                    Some(_) => format!("{}[0]", u.name),
                    None => u.name.clone(),
                },
                size: u.array.unwrap_or(1),
                ty: type_enum(&u.ty),
            });
        if found.is_none() {
            self.fail(gl::INVALID_VALUE);
        }
        found
    }

    /// `getTransformFeedbackVarying`.
    pub fn feedback_varying(&mut self, program: u32, index: u32) -> Option<ActiveInfo> {
        let found = self.linked(program)?.captured.get(index as usize).map(|c| {
            let (ty, size) = match &c.ty {
                Type::Array(of, n) => (&**of, *n),
                ty => (ty, 1),
            };
            ActiveInfo {
                name: c.name.clone(),
                size,
                ty: type_enum(ty),
            }
        });
        if found.is_none() {
            self.fail(gl::INVALID_VALUE);
        }
        found
    }

    /// `getAttribLocation`.
    pub fn attribute_location(&mut self, program: u32, name: &str) -> i32 {
        let Some(program) = self.linked(program) else {
            return -1;
        };
        program
            .attributes
            .iter()
            .find(|a| a.name == name)
            .and_then(|a| i32::try_from(a.location?).ok())
            .unwrap_or(-1)
    }

    /// `getFragDataLocation`.
    pub fn output_location(&mut self, program: u32, name: &str) -> i32 {
        let Some(program) = self.linked(program) else {
            return -1;
        };
        let root = name.strip_suffix("[0]").unwrap_or(name);
        program
            .fragment
            .outputs
            .iter()
            .find(|o| o.name == root)
            .map_or(-1, |o| i32::try_from(o.location.unwrap_or(0)).unwrap_or(-1))
    }

    /// `getUniformLocation`: the location and the number of the link it
    /// belongs to.
    pub fn uniform_location(&mut self, program: u32, name: &str) -> Option<(u32, u32)> {
        let location = self.linked(program)?.location(name)?;
        Some((location, self.programs.get(&program)?.links))
    }

    /// Sets uniforms of the current program from `location` on. `words`
    /// holds the bits of the values.
    pub fn uniform(
        &mut self,
        (program, link, location): (u32, u32, u32),
        data: UniformData,
        words: &[u32],
    ) {
        let current = self.program;
        let object = self.programs.get_mut(&current);
        let Some(target) = object.filter(|p| program == current && p.links == link) else {
            return self.fail(gl::INVALID_OPERATION);
        };
        let Some(target) = target.linked.as_deref_mut() else {
            return self.fail(gl::INVALID_OPERATION);
        };
        let Some((rank, _)) = target.locations.get(location as usize) else {
            return self.fail(gl::INVALID_OPERATION);
        };
        let uniform = &target.uniforms[*rank];
        let size = match data {
            UniformData::Float(n) | UniformData::Int(n) | UniformData::Uint(n) => usize::from(n),
            UniformData::Matrix(c, r, _) => usize::from(c) * usize::from(r),
        };
        if size == 0 || words.is_empty() || !words.len().is_multiple_of(size) {
            return self.fail(gl::INVALID_VALUE);
        }
        let fits = match (&uniform.ty, data) {
            (Type::Vec(Base::Float, n), UniformData::Float(m))
            | (Type::Vec(Base::Int, n), UniformData::Int(m))
            | (Type::Vec(Base::Uint, n), UniformData::Uint(m))
            | (
                Type::Vec(Base::Bool, n),
                UniformData::Float(m) | UniformData::Int(m) | UniformData::Uint(m),
            ) => *n == m,
            (Type::Sampler(_), UniformData::Int(1)) => true,
            (Type::Mat(c, r), UniformData::Matrix(a, b, _)) => (*c, *r) == (a, b),
            _ => false,
        };
        if !fits || (words.len() > size && uniform.array.is_none()) {
            return self.fail(gl::INVALID_OPERATION);
        }
        match (&uniform.ty, data) {
            (Type::Sampler(_), _) if words.iter().any(|w| *w as usize >= UNITS) => {
                self.fail(gl::INVALID_VALUE);
            }
            (Type::Vec(Base::Bool, _), _) => {
                let float = matches!(data, UniformData::Float(_));
                let truth = |w: &u32| {
                    let zero = *w == 0 || (float && f32::from_bits(*w) == 0.0);
                    if zero { 0 } else { u32::MAX }
                };
                let words: Vec<u32> = words.iter().map(truth).collect();
                target.set(location, &words);
            }
            (_, UniformData::Matrix(columns, rows, true)) => {
                let (columns, rows) = (usize::from(columns), usize::from(rows));
                let words: Vec<u32> = words
                    .chunks_exact(size)
                    .flat_map(|m| (0..size).map(|i| m[(i % rows) * columns + i / rows]))
                    .collect();
                target.set(location, &words);
            }
            _ => target.set(location, words),
        }
    }

    /// `getUniform`.
    pub fn get_uniform(&mut self, (id, link, location): (u32, u32, u32)) -> Parameter {
        if self.programs.get(&id).is_none_or(|p| p.links != link) {
            self.fail(gl::INVALID_OPERATION);
            return Parameter::Null;
        }
        let Some((ty, words)) = self.linked(id).and_then(|p| p.get(location)) else {
            return Parameter::Null;
        };
        let (base, single) = match ty {
            Type::Vec(base, n) => (*base, *n == 1),
            Type::Sampler(_) => (Base::Int, true),
            _ => (Base::Float, false),
        };
        match (base, single) {
            (Base::Float, true) => Parameter::Number(f64::from(f32::from_bits(words[0]))),
            (Base::Float, _) => {
                Parameter::Floats(words.iter().map(|w| f32::from_bits(*w)).collect())
            }
            (Base::Int, true) => Parameter::Number(f64::from(words[0].cast_signed())),
            (Base::Int, _) => Parameter::Ints(words.iter().map(|w| w.cast_signed()).collect()),
            (Base::Uint, true) => Parameter::Number(f64::from(words[0])),
            (Base::Uint, _) => Parameter::Uints(words.to_vec()),
            (Base::Bool, true) => Parameter::Bool(words[0] != 0),
            (Base::Bool, _) => Parameter::Bools(words.iter().map(|w| *w != 0).collect()),
        }
    }

    // ---- Uniform blocks ----------------------------------------------------

    /// `getUniformIndices`.
    pub fn uniform_indices(&mut self, program: u32, names: &[String]) -> Option<Vec<u32>> {
        let program = self.linked(program)?;
        let find = |name: &String| {
            let root = name.strip_suffix("[0]").unwrap_or(name);
            let found = program
                .uniforms
                .iter()
                .position(|u| u.name == *name || (u.array.is_some() && u.name == root));
            found
                .and_then(|i| u32::try_from(i).ok())
                .unwrap_or(gl::INVALID_INDEX)
        };
        Some(names.iter().map(find).collect())
    }

    /// `getActiveUniforms`.
    pub fn active_uniforms(&mut self, program: u32, list: &[u32], name: u32) -> Option<Vec<i32>> {
        if !(gl::UNIFORM_TYPE..=gl::UNIFORM_IS_ROW_MAJOR).contains(&name) || name == 0x8A39 {
            self.fail(gl::INVALID_ENUM);
            return None;
        }
        let program = self.linked(program)?;
        let value = |index: &u32| -> Option<i32> {
            let uniform = program.uniforms.get(*index as usize)?;
            // The elements of an array of blocks share their members.
            let member = uniform.block.and_then(|(block, at)| {
                let name = &program.blocks[block].name;
                let root = name.split('[').next().unwrap_or(name);
                let blocks = program.vertex.blocks.iter().chain(&program.fragment.blocks);
                blocks.into_iter().find(|b| b.name == root)?.members.get(at)
            });
            let number = |f: fn(&crate::glsl::codegen::Member) -> u32| {
                member.map_or(-1, |m| f(m).cast_signed())
            };
            Some(match name {
                gl::UNIFORM_TYPE => type_enum(&uniform.ty).cast_signed(),
                gl::UNIFORM_SIZE => uniform.array.unwrap_or(1).cast_signed(),
                gl::UNIFORM_BLOCK_INDEX => uniform
                    .block
                    .map_or(-1, |(b, _)| i32::try_from(b).unwrap_or(-1)),
                gl::UNIFORM_OFFSET => number(|m| m.offset),
                gl::UNIFORM_ARRAY_STRIDE => number(|m| m.array_stride),
                gl::UNIFORM_MATRIX_STRIDE => number(|m| m.matrix_stride),
                _ => i32::from(member.is_some_and(|m| m.row_major)),
            })
        };
        let values = list.iter().map(value).collect::<Option<Vec<_>>>();
        if values.is_none() {
            self.fail(gl::INVALID_VALUE);
        }
        values
    }

    /// `getUniformBlockIndex`.
    pub fn block_index(&mut self, program: u32, name: &str) -> u32 {
        let Some(program) = self.linked(program) else {
            return gl::INVALID_INDEX;
        };
        let first = format!("{name}[0]");
        program
            .blocks
            .iter()
            .position(|b| b.name == name || b.name == first)
            .and_then(|i| u32::try_from(i).ok())
            .unwrap_or(gl::INVALID_INDEX)
    }

    /// `getActiveUniformBlockName`.
    pub fn block_name(&mut self, program: u32, index: u32) -> Option<String> {
        let name = self
            .linked(program)?
            .blocks
            .get(index as usize)
            .map(|b| b.name.clone());
        if name.is_none() {
            self.fail(gl::INVALID_VALUE);
        }
        name
    }

    /// `uniformBlockBinding`.
    pub fn bind_block(&mut self, program: u32, index: u32, binding: u32) {
        if self.linked(program).is_none() {
            return;
        }
        let block = self
            .programs
            .get_mut(&program)
            .and_then(|p| p.linked.as_mut())
            .and_then(|p| p.blocks.get_mut(index as usize));
        match block {
            Some(block) if (binding as usize) < super::UNIFORM_BINDINGS => block.binding = binding,
            _ => self.fail(gl::INVALID_VALUE),
        }
    }

    /// `getActiveUniformBlockParameter`.
    pub fn block_parameter(&mut self, program: u32, index: u32, name: u32) -> Parameter {
        let Some(program) = self.linked(program) else {
            return Parameter::Null;
        };
        let Some(block) = program.blocks.get(index as usize) else {
            self.fail(gl::INVALID_VALUE);
            return Parameter::Null;
        };
        let root = block.name.split('[').next().unwrap_or("");
        let members = || {
            let shared = program
                .blocks
                .iter()
                .position(|b| b.name.split('[').next() == Some(root));
            program
                .uniforms
                .iter()
                .enumerate()
                .filter(|(_, u)| u.block.map(|b| b.0) == shared)
                .filter_map(|(i, _)| u32::try_from(i).ok())
                .collect::<Vec<u32>>()
        };
        match name {
            gl::UNIFORM_BLOCK_BINDING => Parameter::Number(f64::from(block.binding)),
            gl::UNIFORM_BLOCK_DATA_SIZE => Parameter::Number(f64::from(block.size)),
            #[expect(clippy::cast_precision_loss, reason = "small number")]
            gl::UNIFORM_BLOCK_ACTIVE_UNIFORMS => Parameter::Number(members().len() as f64),
            gl::UNIFORM_BLOCK_ACTIVE_UNIFORM_INDICES => Parameter::Uints(members()),
            gl::UNIFORM_BLOCK_REFERENCED_BY_VERTEX_SHADER => {
                Parameter::Bool(block.ranks[0].is_some())
            }
            gl::UNIFORM_BLOCK_REFERENCED_BY_FRAGMENT_SHADER => {
                Parameter::Bool(block.ranks[1].is_some())
            }
            _ => {
                self.fail(gl::INVALID_ENUM);
                Parameter::Null
            }
        }
    }
}
