//! Static type system and exact Vulkan `std430` memory layout calculator for `.spesh`.

use std::collections::BTreeMap;
use std::fmt;

/// Scalar element type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scalar {
    Bool,
    I32,
    U32,
    F32,
}

impl Scalar {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::I32 => "i32",
            Self::U32 => "u32",
            Self::F32 => "f32",
        }
    }

    pub const fn is_numeric(self) -> bool {
        !matches!(self, Self::Bool)
    }

    pub const fn is_int(self) -> bool {
        matches!(self, Self::I32 | Self::U32)
    }
}

/// Resolved static type in the typed IR.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ty {
    Void,
    Scalar(Scalar),
    Vec { scalar: Scalar, len: u8 },
    /// Column-major square float matrix (`mat2`, `mat3`, `mat4`).
    Mat { cols: u8, rows: u8 },
    Array { elem: Box<Ty>, len: u32 },
    /// Unsized trailing array inside a `#[buffer]` struct.
    RuntimeArray { elem: Box<Ty> },
    /// Plain value struct by index into `IrModule::structs`.
    Struct(u32),
    /// 64-bit GPU buffer device address pointer (`#[buffer]`) by index into `IrModule::buffers`.
    BufferPtr(u32),
    /// `sampler2d` (single texture/sampler handle).
    Sampler2d,
    /// `sampler2d_array_shadow` (comparison shadow cascade array).
    Sampler2dArrayShadow,
    /// Bindless runtime array `[sampler2d]`.
    Sampler2dArray,
}

impl Ty {
    pub fn vec(scalar: Scalar, len: u8) -> Self {
        debug_assert!((2..=4).contains(&len));
        Self::Vec { scalar, len }
    }

    pub fn mat(n: u8) -> Self {
        debug_assert!((2..=4).contains(&n));
        Self::Mat { cols: n, rows: n }
    }

    pub fn scalar_of(&self) -> Option<Scalar> {
        match *self {
            Self::Scalar(s) | Self::Vec { scalar: s, .. } => Some(s),
            Self::Mat { .. } => Some(Scalar::F32),
            _ => None,
        }
    }

    pub fn vec_len(&self) -> Option<u8> {
        match *self {
            Self::Scalar(_) => Some(1),
            Self::Vec { len, .. } => Some(len),
            _ => None,
        }
    }

    pub fn is_float_or_fvec(&self) -> bool {
        matches!(self, Self::Scalar(Scalar::F32) | Self::Vec { scalar: Scalar::F32, .. })
    }

    pub fn is_numeric_scalar_or_vec(&self) -> bool {
        matches!(
            self,
            Self::Scalar(s) | Self::Vec { scalar: s, .. } if s.is_numeric()
        )
    }

    pub fn is_int_scalar_or_vec(&self) -> bool {
        matches!(
            self,
            Self::Scalar(s) | Self::Vec { scalar: s, .. } if s.is_int()
        )
    }

    pub fn is_bool_scalar_or_vec(&self) -> bool {
        matches!(
            self,
            Self::Scalar(Scalar::Bool) | Self::Vec { scalar: Scalar::Bool, .. }
        )
    }

    pub fn with_scalar(&self, scalar: Scalar) -> Self {
        match *self {
            Self::Scalar(_) => Self::Scalar(scalar),
            Self::Vec { len, .. } => Self::Vec { scalar, len },
            _ => Self::Scalar(scalar),
        }
    }

    /// Parses a builtin type name (`f32`, `vec3`, `uvec4`, `mat4`, `sampler2d`, etc.).
    pub fn from_builtin_name(name: &str) -> Option<Self> {
        Some(match name {
            "void" => Self::Void,
            "bool" => Self::Scalar(Scalar::Bool),
            "i32" => Self::Scalar(Scalar::I32),
            "u32" => Self::Scalar(Scalar::U32),
            "f32" => Self::Scalar(Scalar::F32),
            "bvec2" => Self::vec(Scalar::Bool, 2),
            "bvec3" => Self::vec(Scalar::Bool, 3),
            "bvec4" => Self::vec(Scalar::Bool, 4),
            "ivec2" => Self::vec(Scalar::I32, 2),
            "ivec3" => Self::vec(Scalar::I32, 3),
            "ivec4" => Self::vec(Scalar::I32, 4),
            "uvec2" => Self::vec(Scalar::U32, 2),
            "uvec3" => Self::vec(Scalar::U32, 3),
            "uvec4" => Self::vec(Scalar::U32, 4),
            "vec2" => Self::vec(Scalar::F32, 2),
            "vec3" => Self::vec(Scalar::F32, 3),
            "vec4" => Self::vec(Scalar::F32, 4),
            "mat2" => Self::mat(2),
            "mat3" => Self::mat(3),
            "mat4" => Self::mat(4),
            "sampler2d" => Self::Sampler2d,
            "sampler2d_array_shadow" => Self::Sampler2dArrayShadow,
            _ => return None,
        })
    }

    pub fn display_with(&self, struct_names: &[String], buffer_names: &[String]) -> String {
        match self {
            Self::Void => "()".into(),
            Self::Scalar(s) => s.as_str().into(),
            Self::Vec { scalar, len } => {
                let p = match scalar {
                    Scalar::Bool => "b",
                    Scalar::I32 => "i",
                    Scalar::U32 => "u",
                    Scalar::F32 => "",
                };
                format!("{p}vec{len}")
            }
            Self::Mat { cols, rows } if cols == rows => format!("mat{cols}"),
            Self::Mat { cols, rows } => format!("mat{cols}x{rows}"),
            Self::Array { elem, len } => format!("[{}; {len}]", elem.display_with(struct_names, buffer_names)),
            Self::RuntimeArray { elem } => format!("[{}]", elem.display_with(struct_names, buffer_names)),
            Self::Struct(id) => struct_names.get(*id as usize).cloned().unwrap_or_else(|| format!("struct#{id}")),
            Self::BufferPtr(id) => buffer_names.get(*id as usize).cloned().unwrap_or_else(|| format!("buffer#{id}")),
            Self::Sampler2d => "sampler2d".into(),
            Self::Sampler2dArrayShadow => "sampler2d_array_shadow".into(),
            Self::Sampler2dArray => "[sampler2d]".into(),
        }
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display_with(&[], &[]))
    }
}

/// Exact `std430` layout metrics for a type or struct field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutInfo {
    /// Byte size (`0` for unsized runtime arrays).
    pub size: u32,
    /// Required byte alignment in `std430`.
    pub align: u32,
    /// Array element stride (`0` for non-arrays).
    pub stride: u32,
    /// Matrix column stride (`0` for non-matrices).
    pub matrix_stride: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructLayout {
    pub size: u32,
    pub align: u32,
    pub field_offsets: Vec<u32>,
    pub has_runtime_array: bool,
}

pub const fn checked_align_up(offset: u32, align: u32) -> Option<u32> {
    if align <= 1 {
        Some(offset)
    } else {
        match offset.checked_add(align - 1) {
            Some(v) => Some(v & !(align - 1)),
            None => None,
        }
    }
}

pub const fn align_up(offset: u32, align: u32) -> u32 {
    match checked_align_up(offset, align) {
        Some(v) => v,
        None => !(align - 1),
    }
}

/// Computes `std430` layout for `ty` given already-laid-out structs.
pub fn std430_ty_layout(ty: &Ty, structs: &BTreeMap<u32, StructLayout>) -> Result<LayoutInfo, String> {
    Ok(match ty {
        Ty::Scalar(Scalar::I32 | Scalar::U32 | Scalar::F32) => LayoutInfo { size: 4, align: 4, stride: 0, matrix_stride: 0 },
        Ty::Scalar(Scalar::Bool) => return Err("`bool` is not host-shareable in std430 buffers/push blocks; use `u32`".into()),
        Ty::Vec { scalar: Scalar::Bool, .. } => return Err("boolean vectors are not host-shareable in std430 buffers/push blocks".into()),
        Ty::Vec { len: 2, .. } => LayoutInfo { size: 8, align: 8, stride: 0, matrix_stride: 0 },
        Ty::Vec { len: 3, .. } => LayoutInfo { size: 12, align: 16, stride: 0, matrix_stride: 0 },
        Ty::Vec { len: 4, .. } => LayoutInfo { size: 16, align: 16, stride: 0, matrix_stride: 0 },
        Ty::Mat { cols, rows } => {
            let col_align = if *rows == 2 { 8 } else { 16 };
            let col_stride = col_align;
            LayoutInfo {
                size: col_stride * u32::from(*cols),
                align: col_align,
                stride: 0,
                matrix_stride: col_stride,
            }
        }
        Ty::BufferPtr(_) => LayoutInfo { size: 8, align: 8, stride: 0, matrix_stride: 0 },
        Ty::Array { elem, len } => {
            let inner = std430_ty_layout(elem, structs)?;
            if inner.size == 0 {
                return Err("nested runtime array is invalid in std430".into());
            }
            let stride = checked_align_up(inner.size, inner.align)
                .ok_or_else(|| "std430 array stride overflow".to_owned())?;
            let size = stride
                .checked_mul(*len)
                .ok_or_else(|| "std430 array byte size overflow".to_owned())?;
            LayoutInfo { size, align: inner.align, stride, matrix_stride: 0 }
        }
        Ty::RuntimeArray { elem } => {
            let inner = std430_ty_layout(elem, structs)?;
            if inner.size == 0 {
                return Err("runtime array of unsized element is invalid".into());
            }
            let stride = checked_align_up(inner.size, inner.align)
                .ok_or_else(|| "std430 runtime array stride overflow".to_owned())?;
            LayoutInfo { size: 0, align: inner.align, stride, matrix_stride: 0 }
        }
        Ty::Struct(id) => {
            let sl = structs.get(id).ok_or_else(|| format!("struct #{id} has no std430 layout"))?;
            if sl.has_runtime_array {
                return Err("struct containing a runtime array cannot be nested".into());
            }
            LayoutInfo { size: sl.size, align: sl.align, stride: 0, matrix_stride: 0 }
        }
        _ => return Err(format!("type `{ty}` cannot appear in a std430 buffer or push block")),
    })
}

/// Computes `std430` field offsets and total size/alignment for a struct or buffer block.
pub fn std430_struct_layout(fields: &[Ty], structs: &BTreeMap<u32, StructLayout>, allow_runtime_tail: bool) -> Result<StructLayout, String> {
    let mut offset = 0u32;
    let mut max_align = 1u32;
    let mut field_offsets = Vec::with_capacity(fields.len());
    let mut has_runtime_array = false;
    for (idx, fty) in fields.iter().enumerate() {
        let is_runtime = matches!(fty, Ty::RuntimeArray { .. });
        if is_runtime {
            if !allow_runtime_tail {
                return Err("runtime array `[T]` is only allowed as the final field of a `#[buffer]` struct".into());
            }
            if idx + 1 != fields.len() {
                return Err("runtime array `[T]` must be the last field of its `#[buffer]` struct".into());
            }
            has_runtime_array = true;
        }
        let info = std430_ty_layout(fty, structs)?;
        offset = checked_align_up(offset, info.align)
            .ok_or_else(|| "std430 struct field offset overflow".to_owned())?;
        field_offsets.push(offset);
        max_align = max_align.max(info.align);
        offset = offset
            .checked_add(info.size)
            .ok_or_else(|| "std430 struct byte size overflow".to_owned())?;
    }
    let size = if has_runtime_array {
        offset
    } else {
        checked_align_up(offset, max_align)
            .ok_or_else(|| "std430 struct aligned size overflow".to_owned())?
    };
    Ok(StructLayout { size, align: max_align, field_offsets, has_runtime_array })
}

/// Parses a GLSL/Rust vector swizzle string (`.xyzw` or `.rgba`, 1..=4 components) for a vector of length `vec_len`.
/// Returns component indices `0..vec_len` and whether all indices are distinct (valid as write target).
pub fn parse_swizzle(name: &str, vec_len: u8) -> Result<(Vec<u8>, bool), String> {
    if name.is_empty() || name.len() > 4 {
        return Err(format!("invalid swizzle `.{name}`"));
    }
    let mut set_xyzw = false;
    let mut set_rgba = false;
    let mut indices = Vec::with_capacity(name.len());
    let mut seen = [false; 4];
    let mut unique = true;
    for ch in name.chars() {
        let idx = match ch {
            'x' => { set_xyzw = true; 0u8 }
            'y' => { set_xyzw = true; 1u8 }
            'z' => { set_xyzw = true; 2u8 }
            'w' => { set_xyzw = true; 3u8 }
            'r' => { set_rgba = true; 0u8 }
            'g' => { set_rgba = true; 1u8 }
            'b' => { set_rgba = true; 2u8 }
            'a' => { set_rgba = true; 3u8 }
            _ => return Err(format!("invalid swizzle component '{ch}' in `.{name}`")),
        };
        if idx >= vec_len {
            return Err(format!("swizzle `.{name}` component '{ch}' out of range for {vec_len}-component vector"));
        }
        if seen[idx as usize] {
            unique = false;
        }
        seen[idx as usize] = true;
        indices.push(idx);
    }
    if set_xyzw && set_rgba {
        return Err(format!("swizzle `.{name}` mixes xyzw and rgba component sets"));
    }
    Ok((indices, unique))
}
