//! Programs: two shaders put together (OpenGL ES 3.0 §2.12).

use std::collections::HashMap;
use std::sync::Arc;

use crate::gl;
use crate::glsl::codegen::{BlockDecl, MAX_DRAW_BUFFERS};
use crate::glsl::types::{Base, Dim, Sampler, Type};
use crate::glsl::{Compiled, UniformDecl};

/// Number of attributes of a vertex.
pub(crate) const MAX_ATTRIBUTES: usize = 16;
/// Most blocks a program may use.
pub(crate) const MAX_BLOCKS: usize = 24;

/// A color the fragment shader gives.
#[derive(Clone, Debug)]
pub(crate) struct Output {
    /// Registers of the components; those the shader does not write have none.
    pub(crate) registers: [Option<u32>; 4],
    pub(crate) base: Base,
}

#[derive(Clone, Debug)]
pub(crate) struct Attribute {
    pub(crate) name: String,
    pub(crate) ty: Type,
    /// First location; a matrix takes one per column.
    pub(crate) location: Option<u32>,
    pub(crate) register: Option<u32>,
}

#[derive(Clone, Debug)]
pub(crate) struct Uniform {
    pub(crate) name: String,
    pub(crate) ty: Type,
    pub(crate) array: Option<u32>,
    /// Rank of its first word in each shader.
    pub(crate) ranks: [Option<u32>; 2],
    /// Block it belongs to, and where.
    pub(crate) block: Option<(usize, usize)>,
}

#[derive(Clone, Debug)]
pub(crate) struct UniformBlock {
    pub(crate) name: String,
    pub(crate) size: u32,
    /// Byte offsets of its words.
    pub(crate) words: Arc<[u32]>,
    /// Which of them are booleans.
    pub(crate) truths: Arc<[bool]>,
    /// Rank of its first word in each shader.
    pub(crate) ranks: [Option<u32>; 2],
    pub(crate) binding: u32,
}

/// A value captured by transform feedback.
#[derive(Clone, Debug)]
pub(crate) struct Captured {
    pub(crate) name: String,
    pub(crate) ty: Type,
    pub(crate) registers: Vec<u32>,
}

#[derive(Debug)]
pub(crate) struct Program {
    pub(crate) vertex: Arc<Compiled>,
    pub(crate) fragment: Arc<Compiled>,
    pub(crate) attributes: Vec<Attribute>,
    pub(crate) uniforms: Vec<Uniform>,
    pub(crate) blocks: Vec<UniformBlock>,
    /// Values of the uniforms of each shader.
    pub(crate) values: [Vec<u32>; 2],
    /// Registers of the fragment shader that receive the varyings, the
    /// smooth ones first.
    pub(crate) varyings: Vec<u32>,
    /// Registers of the vertex shader they come from. None: coordinates in a
    /// point.
    pub(crate) sources: Vec<Option<u32>>,
    pub(crate) smooth: usize,
    /// Colors, by rank of draw buffer.
    pub(crate) outputs: Vec<Option<Output>>,
    pub(crate) captured: Vec<Captured>,
    pub(crate) separate: bool,
    /// Uniform and element of each location.
    pub(crate) locations: Vec<(usize, u32)>,
}

/// GL number of a type.
pub(crate) fn type_enum(ty: &Type) -> u32 {
    let vector = |list: [u32; 4], n: u8| list[usize::from(n.clamp(1, 4)) - 1];
    match ty {
        Type::Vec(Base::Float, n) => vector(
            [gl::FLOAT, gl::FLOAT_VEC2, gl::FLOAT_VEC3, gl::FLOAT_VEC4],
            *n,
        ),
        Type::Vec(Base::Int, n) => vector([gl::INT, gl::INT_VEC2, gl::INT_VEC3, gl::INT_VEC4], *n),
        Type::Vec(Base::Bool, n) => {
            vector([gl::BOOL, gl::BOOL_VEC2, gl::BOOL_VEC3, gl::BOOL_VEC4], *n)
        }
        Type::Vec(Base::Uint, n) => vector(
            [
                gl::UNSIGNED_INT,
                gl::UNSIGNED_INT_VEC2,
                gl::UNSIGNED_INT_VEC3,
                gl::UNSIGNED_INT_VEC4,
            ],
            *n,
        ),
        Type::Mat(c, r) => match (c, r) {
            (2, 2) => gl::FLOAT_MAT2,
            (2, 3) => gl::FLOAT_MAT2X3,
            (2, _) => gl::FLOAT_MAT2X4,
            (3, 2) => gl::FLOAT_MAT3X2,
            (3, 3) => gl::FLOAT_MAT3,
            (3, _) => gl::FLOAT_MAT3X4,
            (_, 2) => gl::FLOAT_MAT4X2,
            (_, 3) => gl::FLOAT_MAT4X3,
            _ => gl::FLOAT_MAT4,
        },
        Type::Sampler(Sampler { dim, base, shadow }) => match (base, dim, shadow) {
            (Base::Float, Dim::D2, false) => gl::SAMPLER_2D,
            (Base::Float, Dim::Cube, false) => gl::SAMPLER_CUBE,
            (Base::Float, Dim::D3, _) => gl::SAMPLER_3D,
            (Base::Float, Dim::Array, false) => gl::SAMPLER_2D_ARRAY,
            (Base::Float, Dim::D2, true) => gl::SAMPLER_2D_SHADOW,
            (Base::Float, Dim::Cube, true) => gl::SAMPLER_CUBE_SHADOW,
            (Base::Float, Dim::Array, true) => gl::SAMPLER_2D_ARRAY_SHADOW,
            (Base::Int, Dim::D2, _) => gl::INT_SAMPLER_2D,
            (Base::Int, Dim::Cube, _) => gl::INT_SAMPLER_CUBE,
            (Base::Int, Dim::D3, _) => gl::INT_SAMPLER_3D,
            (Base::Int, Dim::Array, _) => gl::INT_SAMPLER_2D_ARRAY,
            (_, Dim::D2, _) => gl::UNSIGNED_INT_SAMPLER_2D,
            (_, Dim::Cube, _) => gl::UNSIGNED_INT_SAMPLER_CUBE,
            (_, Dim::D3, _) => gl::UNSIGNED_INT_SAMPLER_3D,
            (_, Dim::Array, _) => gl::UNSIGNED_INT_SAMPLER_2D_ARRAY,
        },
        _ => gl::FLOAT,
    }
}

/// Locations that a type takes as an attribute.
pub(crate) fn columns(ty: &Type) -> u32 {
    match ty {
        Type::Mat(c, _) => u32::from(*c),
        _ => 1,
    }
}

fn link_attributes(
    shader: &Compiled,
    bound: &HashMap<String, u32>,
) -> Result<Vec<Attribute>, String> {
    let mut out: Vec<Attribute> = Vec::new();
    let mut taken = [false; MAX_ATTRIBUTES];
    for input in shader.inputs.iter().filter(|i| i.used) {
        if !matches!(input.ty, Type::Vec(..) | Type::Mat(..)) {
            return Err(format!("attribute '{}' : invalid type", input.name));
        }
        let location = input.location.or_else(|| bound.get(&input.name).copied());
        if let Some(first) = location {
            for at in first..first.saturating_add(columns(&input.ty)) {
                match taken.get_mut(at as usize) {
                    Some(taken) if !*taken => *taken = true,
                    _ => {
                        return Err(format!(
                            "attribute '{}' : location not available",
                            input.name
                        ));
                    }
                }
            }
        }
        out.push(Attribute {
            name: input.name.clone(),
            ty: input.ty.clone(),
            location,
            register: Some(input.register),
        });
    }
    // The others take the first free places.
    for attribute in &mut out {
        if attribute.location.is_some() {
            continue;
        }
        let count = columns(&attribute.ty) as usize;
        let Some(first) = (0..=MAX_ATTRIBUTES - count)
            .find(|first| taken[*first..first + count].iter().all(|t| !t))
        else {
            return Err("too many attributes".to_owned());
        };
        taken[first..first + count].fill(true);
        attribute.location = u32::try_from(first).ok();
    }
    for special in [
        (shader.special.vertex_id, "gl_VertexID"),
        (shader.special.instance_id, "gl_InstanceID"),
    ] {
        if let (Some(_), name) = special {
            out.push(Attribute {
                name: name.to_owned(),
                ty: crate::glsl::types::INT,
                location: None,
                register: None,
            });
        }
    }
    Ok(out)
}

fn link_uniforms(shaders: [&Compiled; 2]) -> Result<(Vec<Uniform>, Vec<UniformBlock>), String> {
    let mut uniforms: Vec<Uniform> = Vec::new();
    for (stage, shader) in shaders.iter().enumerate() {
        for declared in &shader.uniforms {
            // A name must mean the same thing on both sides, even unused.
            let other = shaders[1 - stage]
                .uniforms
                .iter()
                .find(|u| u.name == declared.name);
            if let Some(UniformDecl { ty, array, .. }) = other
                && (*ty != declared.ty || *array != declared.array)
                && !matches!((ty, &declared.ty), (Type::Struct(_), Type::Struct(_)))
            {
                return Err(format!(
                    "uniform '{}' differs between shaders",
                    declared.name
                ));
            }
            if !declared.used {
                continue;
            }
            if let Some(known) = uniforms.iter_mut().find(|u| u.name == declared.name) {
                known.ranks[stage] = Some(declared.rank);
                continue;
            }
            let mut ranks = [None; 2];
            ranks[stage] = Some(declared.rank);
            uniforms.push(Uniform {
                name: declared.name.clone(),
                ty: declared.ty.clone(),
                array: declared.array,
                ranks,
                block: None,
            });
        }
    }
    let mut blocks: Vec<UniformBlock> = Vec::new();
    for (stage, shader) in shaders.iter().enumerate() {
        for declared in &shader.blocks {
            let same = |b: &&BlockDecl| {
                b.words == declared.words && b.array == declared.array && b.size == declared.size
            };
            let other = shaders[1 - stage]
                .blocks
                .iter()
                .find(|b| b.name == declared.name);
            if other.is_some_and(|b| !same(&b)) {
                return Err(format!("block '{}' differs between shaders", declared.name));
            }
            let words: Arc<[u32]> = declared.words.clone().into();
            let mut bases = Vec::new();
            for member in &declared.members {
                (0..member.array.unwrap_or(1)).for_each(|_| member.ty.bases(&mut bases));
            }
            let truths: Arc<[bool]> = bases.iter().map(|b| *b == Base::Bool).collect();
            let length = u32::try_from(words.len()).unwrap_or(0);
            for element in 0..declared.array.unwrap_or(1) {
                let name = match declared.array {
                    Some(_) => format!("{}[{element}]", declared.name),
                    None => declared.name.clone(),
                };
                let rank = Some(declared.rank + element * length);
                if let Some(known) = blocks.iter_mut().find(|b| b.name == name) {
                    known.ranks[stage] = rank;
                    continue;
                }
                let mut ranks = [None; 2];
                ranks[stage] = rank;
                if element == 0 {
                    for (at, member) in declared.members.iter().enumerate() {
                        uniforms.push(Uniform {
                            name: member.name.clone(),
                            ty: member.ty.clone(),
                            array: member.array,
                            ranks: [None; 2],
                            block: Some((blocks.len(), at)),
                        });
                    }
                }
                blocks.push(UniformBlock {
                    name,
                    size: declared.size,
                    words: words.clone(),
                    truths: truths.clone(),
                    ranks,
                    binding: 0,
                });
            }
        }
    }
    if blocks.len() > MAX_BLOCKS {
        return Err("too many uniform blocks".to_owned());
    }
    Ok((uniforms, blocks))
}

fn link_outputs(shader: &Compiled) -> Result<Vec<Option<Output>>, String> {
    let mut out: Vec<Option<Output>> = vec![None; MAX_DRAW_BUFFERS];
    let special = shader.special;
    let color = |first: u32| Output {
        registers: std::array::from_fn(|i| Some(first + i as u32)),
        base: Base::Float,
    };
    if let Some(first) = special.frag_color {
        out[0] = Some(color(first));
    }
    if let Some(first) = special.frag_data {
        for (rank, out) in (0u32..).zip(&mut out) {
            *out = Some(color(first + rank * 4));
        }
    }
    let several = shader.outputs.len() > 1;
    for io in &shader.outputs {
        let (element, count) = match &io.ty {
            Type::Array(of, n) => ((**of).clone(), *n),
            ty => (ty.clone(), 1),
        };
        let Type::Vec(base, n) = element else {
            return Err(format!("output '{}' : invalid type", io.name));
        };
        if io.location.is_none() && several {
            return Err(format!("output '{}' needs a location", io.name));
        }
        for i in 0..count {
            let location = io.location.unwrap_or(0).saturating_add(i) as usize;
            let Some(place) = out.get_mut(location).filter(|o| o.is_none()) else {
                return Err(format!("output '{}' : location not available", io.name));
            };
            let first = io.register + i * u32::from(n);
            *place = Some(Output {
                registers: std::array::from_fn(|c| (c < usize::from(n)).then(|| first + c as u32)),
                base,
            });
        }
    }
    Ok(out)
}

/// Value to capture called `name`: a whole variable or an element.
fn find_captured(shader: &Compiled, name: &str) -> Option<Captured> {
    let found = |ty: &Type, register: u32| Captured {
        name: name.to_owned(),
        ty: ty.clone(),
        registers: (register..).take(ty.slots()).collect(),
    };
    match name {
        "gl_Position" => {
            return Some(found(&Type::Vec(Base::Float, 4), shader.special.position?));
        }
        "gl_PointSize" => {
            return Some(found(
                &crate::glsl::types::FLOAT,
                shader.special.point_size?,
            ));
        }
        _ => {}
    }
    let (root, element) = match name.split_once('[') {
        Some((root, rest)) => (root, rest.strip_suffix(']')?.parse::<u32>().ok()),
        None => (name, None),
    };
    let io = shader.outputs.iter().find(|o| o.name == root)?;
    match (&io.ty, element) {
        (ty, None) => Some(found(ty, io.register)),
        (Type::Array(of, n), Some(i)) if i < *n => {
            let size = u32::try_from(of.slots()).ok()?;
            Some(found(of, io.register + i * size))
        }
        _ => None,
    }
}

impl Program {
    /// Links two shaders.
    ///
    /// # Errors
    /// The information log that `getProgramInfoLog` gives.
    pub(crate) fn link(
        vertex: &Arc<Compiled>,
        fragment: &Arc<Compiled>,
        bound: &HashMap<String, u32>,
        captured: &[String],
        separate: bool,
    ) -> Result<Self, String> {
        if vertex.version != fragment.version {
            return Err("the shaders have different versions".to_owned());
        }
        let attributes = link_attributes(vertex, bound)?;
        let (uniforms, blocks) = link_uniforms([vertex, fragment])?;
        let outputs = link_outputs(fragment)?;

        let mut smooth = Vec::new();
        let mut flat = Vec::new();
        for input in &fragment.inputs {
            let Some(source) = vertex.outputs.iter().find(|o| o.name == input.name) else {
                if input.used {
                    return Err(format!(
                        "varying '{}' is not written by the vertex shader",
                        input.name
                    ));
                }
                continue;
            };
            let same = match (&source.ty, &input.ty) {
                // Structures are declared once in each shader.
                (Type::Struct(a), Type::Struct(b)) => a.fields.len() == b.fields.len(),
                (a, b) => a == b,
            };
            if !same || source.flat != input.flat {
                return Err(format!("varying '{}' differs between shaders", input.name));
            }
            if !input.used {
                continue;
            }
            let pairs = (input.register..)
                .zip((source.register..).map(Some))
                .take(input.ty.slots());
            if input.flat {
                flat.extend(pairs);
            } else {
                smooth.extend(pairs);
            }
        }
        if let Some(first) = fragment.special.point_coord {
            smooth.extend([(first, None), (first + 1, None)]);
        }
        let count = smooth.len();
        smooth.append(&mut flat);
        let (varyings, sources) = smooth.into_iter().unzip();

        let mut list = Vec::new();
        for name in captured {
            let Some(found) = find_captured(vertex, name) else {
                return Err(format!("transform feedback varying '{name}' not found"));
            };
            list.push(found);
        }
        let locations = uniforms
            .iter()
            .enumerate()
            .filter(|(_, u)| u.block.is_none())
            .flat_map(|(rank, u)| (0..u.array.unwrap_or(1)).map(move |i| (rank, i)))
            .collect();
        Ok(Self {
            values: [vertex, fragment].map(|s| vec![0; s.uniform_words as usize]),
            vertex: vertex.clone(),
            fragment: fragment.clone(),
            attributes,
            uniforms,
            blocks,
            varyings,
            sources,
            smooth: count,
            outputs,
            captured: list,
            separate,
            locations,
        })
    }

    /// Location of the uniform called `name`, maybe with an index.
    pub(crate) fn location(&self, name: &str) -> Option<u32> {
        let (root, element) = match name.strip_suffix(']').and_then(|n| n.rsplit_once('[')) {
            Some((root, index)) => (root, index.parse::<u32>().ok()),
            None => (name, None),
        };
        let found = self.locations.iter().position(|(rank, i)| {
            let uniform = &self.uniforms[*rank];
            match element {
                Some(element) => uniform.array.is_some() && uniform.name == root && *i == element,
                None => uniform.name == name && *i == 0,
            }
        })?;
        u32::try_from(found).ok()
    }

    /// Writes `words` to the elements from `location` on, each of `size`
    /// words.
    pub(crate) fn set(&mut self, location: u32, words: &[u32]) {
        let Some((rank, element)) = self.locations.get(location as usize) else {
            return;
        };
        let uniform = &self.uniforms[*rank];
        let size = uniform.ty.slots();
        let left = (uniform.array.unwrap_or(1) - element) as usize * size;
        let words = &words[..words.len().min(left)];
        for (values, rank) in self.values.iter_mut().zip(uniform.ranks) {
            let Some(rank) = rank else { continue };
            let at = rank as usize + *element as usize * size;
            if let Some(place) = values.get_mut(at..at + words.len()) {
                place.copy_from_slice(words);
            }
        }
    }

    /// Words of the element at `location`.
    pub(crate) fn get(&self, location: u32) -> Option<(&Type, &[u32])> {
        let (rank, element) = self.locations.get(location as usize)?;
        let uniform = &self.uniforms[*rank];
        let size = uniform.ty.slots();
        self.values
            .iter()
            .zip(uniform.ranks)
            .find_map(|(values, rank)| {
                let at = rank? as usize + *element as usize * size;
                Some((&uniform.ty, values.get(at..at + size)?))
            })
    }

    /// Kind of each sampler in use, with its texture units.
    pub(crate) fn samplers(&self) -> impl Iterator<Item = (Sampler, &[u32])> {
        self.uniforms.iter().filter_map(|u| {
            let Type::Sampler(sampler) = u.ty else {
                return None;
            };
            let count = u.array.unwrap_or(1) as usize;
            self.values.iter().zip(u.ranks).find_map(|(values, rank)| {
                let at = rank? as usize;
                Some((sampler, values.get(at..at + count)?))
            })
        })
    }
}
