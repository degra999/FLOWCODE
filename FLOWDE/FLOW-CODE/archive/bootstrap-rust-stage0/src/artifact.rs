use std::error::Error;
use std::fmt;

use crate::ir::{CapabilitySet, Span};
use crate::parser::{BinaryOperator, OptionResultOperation, UnaryOperator};

pub const MAGIC: &[u8; 4] = b"FLWC";
pub const FORMAT_VERSION: u16 = 1;
pub const FORMAT_VERSION_V2: u16 = 2;
pub const ABI_VERSION: u16 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactError {
    pub message: String,
}

impl ArtifactError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ArtifactError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for ArtifactError {}

#[derive(Debug, Clone, PartialEq)]
pub enum ConstValue {
    Unit,
    Int(i64),
    Float(f64),
    Bool(bool),
    String(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructMeta {
    pub name: String,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumVariantMeta {
    pub name: String,
    pub field_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumMeta {
    pub name: String,
    pub variants: Vec<EnumVariantMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallTarget {
    User(u32),
    StructCtor(u32),
    EnumCtor { enum_id: u32, variant_idx: u32 },
    Std { module: u32, member: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatSegment {
    Text(u32),
    Local(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opcode {
    Const(u32),
    LoadLocal(u32),
    StoreLocal(u32),
    FormatString(Vec<FormatSegment>),
    MakeList(u32),
    MakeMap(Vec<u32>),
    GetField {
        struct_id: u32,
        field_id: u32,
    },
    Unary(UnaryOperator),
    Binary(BinaryOperator),
    Call {
        target: CallTarget,
        argc: u32,
    },
    Jump(u32),
    JumpIfFalse(u32),
    JumpIfTrue(u32),
    Pop,
    Dup,
    Return,
    ReturnUnit,
    LoopCountInit {
        end_ip: u32,
    },
    LoopCountNext {
        start_ip: u32,
    },
    LoopEachInit {
        item_slot: u32,
        end_ip: u32,
    },
    LoopEachNext {
        item_slot: u32,
        start_ip: u32,
    },
    LoopPop,
    IsSuccess,
    IsOk,
    UnwrapSuccess,
    UnwrapError,
    WrapSome,
    WrapOk,
    WrapErr,
    MakeNone,
    Propagate,
    FallbackCall {
        target: CallTarget,
        argc: u32,
    },
    OptionResultCall {
        operation: OptionResultOperation,
        target: CallTarget,
        argc: u32,
    },
    FilterCall {
        target: CallTarget,
        argc: u32,
    },
    FilterMapCall {
        target: CallTarget,
        argc: u32,
    },
    ForEachCall {
        target: CallTarget,
        argc: u32,
    },
    FoldCall {
        target: CallTarget,
        argc: u32,
    },
    BindError(u32),
    MakeEnum {
        enum_id: u32,
        variant_idx: u32,
        argc: u32,
    },
    GetEnumTag,
    GetEnumField(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionCode {
    pub name: String,
    pub param_count: u32,
    pub local_count: u32,
    pub local_names: Vec<String>,
    pub instructions: Vec<Opcode>,
    pub spans: Vec<Span>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BytecodeProgram {
    pub format_version: u16,
    pub abi_version: u16,
    pub capabilities: CapabilitySet,
    pub entry: u32,
    pub strings: Vec<String>,
    pub constants: Vec<ConstValue>,
    pub structs: Vec<StructMeta>,
    pub enums: Vec<EnumMeta>,
    pub functions: Vec<FunctionCode>,
}

/// Deterministic FNV-1a 64-bit checksum for accidental-corruption detection.
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

struct Encoder {
    buf: Vec<u8>,
}

impl Encoder {
    fn new() -> Self {
        Self { buf: Vec::new() }
    }
    fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_bits().to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.buf.extend_from_slice(s.as_bytes());
    }
    fn span(&mut self, s: Span) {
        self.u32(s.source_id as u32);
        self.u32(s.line as u32);
        self.u32(s.column as u32);
    }
    fn target(&mut self, t: &CallTarget) {
        match t {
            CallTarget::User(id) => {
                self.u8(0);
                self.u32(*id);
            }
            CallTarget::StructCtor(id) => {
                self.u8(1);
                self.u32(*id);
            }
            CallTarget::EnumCtor {
                enum_id,
                variant_idx,
            } => {
                self.u8(3);
                self.u32(*enum_id);
                self.u32(*variant_idx);
            }
            CallTarget::Std { module, member } => {
                self.u8(2);
                self.u32(*module);
                self.u32(*member);
            }
        }
    }
    fn opcode(&mut self, op: &Opcode) {
        match op {
            Opcode::Const(id) => {
                self.u8(1);
                self.u32(*id);
            }
            Opcode::LoadLocal(id) => {
                self.u8(2);
                self.u32(*id);
            }
            Opcode::StoreLocal(id) => {
                self.u8(3);
                self.u32(*id);
            }
            Opcode::FormatString(segs) => {
                self.u8(4);
                self.u32(segs.len() as u32);
                for seg in segs {
                    match seg {
                        FormatSegment::Text(id) => {
                            self.u8(0);
                            self.u32(*id);
                        }
                        FormatSegment::Local(id) => {
                            self.u8(1);
                            self.u32(*id);
                        }
                    }
                }
            }
            Opcode::MakeList(n) => {
                self.u8(5);
                self.u32(*n);
            }
            Opcode::MakeMap(keys) => {
                self.u8(6);
                self.u32(keys.len() as u32);
                for k in keys {
                    self.u32(*k);
                }
            }
            Opcode::GetField {
                struct_id,
                field_id,
            } => {
                self.u8(7);
                self.u32(*struct_id);
                self.u32(*field_id);
            }
            Opcode::Unary(op) => {
                self.u8(8);
                self.u8(match op {
                    UnaryOperator::Negate => 0,
                    UnaryOperator::Not => 1,
                });
            }
            Opcode::Binary(op) => {
                self.u8(9);
                self.u8(encode_binary(*op));
            }
            Opcode::Call { target, argc } => {
                self.u8(10);
                self.target(target);
                self.u32(*argc);
            }
            Opcode::Jump(ip) => {
                self.u8(11);
                self.u32(*ip);
            }
            Opcode::JumpIfFalse(ip) => {
                self.u8(12);
                self.u32(*ip);
            }
            Opcode::JumpIfTrue(ip) => {
                self.u8(13);
                self.u32(*ip);
            }
            Opcode::Pop => self.u8(14),
            Opcode::Dup => self.u8(15),
            Opcode::Return => self.u8(16),
            Opcode::ReturnUnit => self.u8(17),
            Opcode::LoopCountInit { end_ip } => {
                self.u8(18);
                self.u32(*end_ip);
            }
            Opcode::LoopCountNext { start_ip } => {
                self.u8(19);
                self.u32(*start_ip);
            }
            Opcode::LoopEachInit { item_slot, end_ip } => {
                self.u8(20);
                self.u32(*item_slot);
                self.u32(*end_ip);
            }
            Opcode::LoopEachNext {
                item_slot,
                start_ip,
            } => {
                self.u8(21);
                self.u32(*item_slot);
                self.u32(*start_ip);
            }
            Opcode::LoopPop => self.u8(22),
            Opcode::IsSuccess => self.u8(23),
            Opcode::IsOk => self.u8(24),
            Opcode::UnwrapSuccess => self.u8(25),
            Opcode::UnwrapError => self.u8(26),
            Opcode::WrapSome => self.u8(27),
            Opcode::WrapOk => self.u8(28),
            Opcode::WrapErr => self.u8(29),
            Opcode::MakeNone => self.u8(30),
            Opcode::Propagate => self.u8(31),
            Opcode::FallbackCall { target, argc } => {
                self.u8(32);
                self.target(target);
                self.u32(*argc);
            }
            Opcode::OptionResultCall {
                operation,
                target,
                argc,
            } => {
                self.u8(33);
                self.u8(match operation {
                    OptionResultOperation::Map => 0,
                    OptionResultOperation::MapError => 1,
                    OptionResultOperation::AndThen => 2,
                });
                self.target(target);
                self.u32(*argc);
            }
            Opcode::FilterCall { target, argc } => {
                self.u8(34);
                self.target(target);
                self.u32(*argc);
            }
            Opcode::FilterMapCall { target, argc } => {
                self.u8(35);
                self.target(target);
                self.u32(*argc);
            }
            Opcode::ForEachCall { target, argc } => {
                self.u8(36);
                self.target(target);
                self.u32(*argc);
            }
            Opcode::FoldCall { target, argc } => {
                self.u8(37);
                self.target(target);
                self.u32(*argc);
            }
            Opcode::BindError(slot) => {
                self.u8(38);
                self.u32(*slot);
            }
            Opcode::MakeEnum {
                enum_id,
                variant_idx,
                argc,
            } => {
                self.u8(39);
                self.u32(*enum_id);
                self.u32(*variant_idx);
                self.u32(*argc);
            }
            Opcode::GetEnumTag => {
                self.u8(40);
            }
            Opcode::GetEnumField(field_idx) => {
                self.u8(41);
                self.u32(*field_idx);
            }
        }
    }
}

fn encode_binary(op: BinaryOperator) -> u8 {
    match op {
        BinaryOperator::Add => 0,
        BinaryOperator::Subtract => 1,
        BinaryOperator::Multiply => 2,
        BinaryOperator::Divide => 3,
        BinaryOperator::Remainder => 4,
        BinaryOperator::Equal => 5,
        BinaryOperator::NotEqual => 6,
        BinaryOperator::Less => 7,
        BinaryOperator::LessEqual => 8,
        BinaryOperator::Greater => 9,
        BinaryOperator::GreaterEqual => 10,
        BinaryOperator::And => 11,
        BinaryOperator::Or => 12,
    }
}

fn decode_binary(tag: u8) -> Result<BinaryOperator, ArtifactError> {
    Ok(match tag {
        0 => BinaryOperator::Add,
        1 => BinaryOperator::Subtract,
        2 => BinaryOperator::Multiply,
        3 => BinaryOperator::Divide,
        4 => BinaryOperator::Remainder,
        5 => BinaryOperator::Equal,
        6 => BinaryOperator::NotEqual,
        7 => BinaryOperator::Less,
        8 => BinaryOperator::LessEqual,
        9 => BinaryOperator::Greater,
        10 => BinaryOperator::GreaterEqual,
        11 => BinaryOperator::And,
        12 => BinaryOperator::Or,
        _ => {
            return Err(ArtifactError::new(format!(
                "invalid binary opcode tag {tag}"
            )));
        }
    })
}

/// Strips local variable debug symbol names from a compiled `BytecodeProgram`.
/// Source spans are retained so runtime diagnostics remain positioned accurately.
pub fn strip_debug_info(program: &mut BytecodeProgram) {
    for func in &mut program.functions {
        func.local_names.clear();
    }
}

/// Decodes a `.flowc` artifact, strips debug symbol names, and re-encodes it deterministically.
pub fn strip_debug_bytes(bytes: &[u8]) -> Result<Vec<u8>, ArtifactError> {
    let mut program = decode(bytes)?;
    strip_debug_info(&mut program);
    Ok(encode(&program))
}

/// Encodes a `BytecodeProgram` into deterministic, versioned `.flowc` bytes.
/// No timestamps, host environment variables, or absolute build paths are embedded.
pub fn encode(program: &BytecodeProgram) -> Vec<u8> {
    let wire_version = if program.enums.is_empty() {
        FORMAT_VERSION
    } else {
        FORMAT_VERSION_V2
    };
    let mut enc = Encoder::new();
    enc.buf.extend_from_slice(MAGIC);
    enc.u16(wire_version);
    enc.u16(ABI_VERSION);
    enc.u32(program.capabilities.to_bits());
    enc.u32(program.entry);

    enc.u32(program.strings.len() as u32);
    for s in &program.strings {
        enc.str(s);
    }

    enc.u32(program.constants.len() as u32);
    for c in &program.constants {
        match c {
            ConstValue::Unit => enc.u8(0),
            ConstValue::Int(v) => {
                enc.u8(1);
                enc.i64(*v);
            }
            ConstValue::Float(v) => {
                enc.u8(2);
                enc.f64(*v);
            }
            ConstValue::Bool(v) => {
                enc.u8(3);
                enc.u8(u8::from(*v));
            }
            ConstValue::String(s) => {
                enc.u8(4);
                enc.str(s);
            }
        }
    }

    enc.u32(program.structs.len() as u32);
    for st in &program.structs {
        enc.str(&st.name);
        enc.u32(st.fields.len() as u32);
        for f in &st.fields {
            enc.str(f);
        }
    }

    if wire_version == FORMAT_VERSION_V2 {
        enc.u32(program.enums.len() as u32);
        for en in &program.enums {
            enc.str(&en.name);
            enc.u32(en.variants.len() as u32);
            for v in &en.variants {
                enc.str(&v.name);
                enc.u32(v.field_count);
            }
        }
    }

    enc.u32(program.functions.len() as u32);
    for func in &program.functions {
        enc.str(&func.name);
        enc.u32(func.param_count);
        enc.u32(func.local_count);
        enc.u32(func.local_names.len() as u32);
        for name in &func.local_names {
            enc.str(name);
        }
        enc.u32(func.instructions.len() as u32);
        for op in &func.instructions {
            enc.opcode(op);
        }
        enc.u32(func.spans.len() as u32);
        for span in &func.spans {
            enc.span(*span);
        }
    }

    // Integrity trailer over the full payload (excluding the 8-byte checksum itself).
    let checksum = fnv1a64(&enc.buf);
    enc.u64(checksum);
    enc.buf
}

struct Decoder<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Decoder<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], ArtifactError> {
        let end = self
            .offset
            .checked_add(n)
            .ok_or_else(|| ArtifactError::new("artifact offset overflow"))?;
        if end > self.bytes.len() {
            return Err(ArtifactError::new("unexpected end of artifact"));
        }
        let slice = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(slice)
    }
    fn u8(&mut self) -> Result<u8, ArtifactError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, ArtifactError> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Result<u32, ArtifactError> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn i64(&mut self) -> Result<i64, ArtifactError> {
        let s = self.take(8)?;
        Ok(i64::from_le_bytes(s.try_into().expect("8 bytes")))
    }
    fn f64(&mut self) -> Result<f64, ArtifactError> {
        let s = self.take(8)?;
        let bits = u64::from_le_bytes(s.try_into().expect("8 bytes"));
        Ok(f64::from_bits(bits))
    }
    fn str(&mut self) -> Result<String, ArtifactError> {
        let len = self.u32()? as usize;
        let bytes = self.take(len)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| ArtifactError::new("invalid UTF-8 in artifact string"))
    }
    fn span(&mut self) -> Result<Span, ArtifactError> {
        Ok(Span {
            source_id: self.u32()? as usize,
            line: self.u32()? as usize,
            column: self.u32()? as usize,
        })
    }
    fn target(&mut self) -> Result<CallTarget, ArtifactError> {
        match self.u8()? {
            0 => Ok(CallTarget::User(self.u32()?)),
            1 => Ok(CallTarget::StructCtor(self.u32()?)),
            3 => Ok(CallTarget::EnumCtor {
                enum_id: self.u32()?,
                variant_idx: self.u32()?,
            }),
            2 => Ok(CallTarget::Std {
                module: self.u32()?,
                member: self.u32()?,
            }),
            tag => Err(ArtifactError::new(format!("invalid call target tag {tag}"))),
        }
    }
    fn opcode(&mut self) -> Result<Opcode, ArtifactError> {
        Ok(match self.u8()? {
            1 => Opcode::Const(self.u32()?),
            2 => Opcode::LoadLocal(self.u32()?),
            3 => Opcode::StoreLocal(self.u32()?),
            4 => {
                let n = self.u32()? as usize;
                let mut segs = Vec::new();
                for _ in 0..n {
                    segs.push(match self.u8()? {
                        0 => FormatSegment::Text(self.u32()?),
                        1 => FormatSegment::Local(self.u32()?),
                        tag => {
                            return Err(ArtifactError::new(format!(
                                "invalid format segment tag {tag}"
                            )));
                        }
                    });
                }
                Opcode::FormatString(segs)
            }
            5 => Opcode::MakeList(self.u32()?),
            6 => {
                let n = self.u32()? as usize;
                let mut keys = Vec::new();
                for _ in 0..n {
                    keys.push(self.u32()?);
                }
                Opcode::MakeMap(keys)
            }
            7 => Opcode::GetField {
                struct_id: self.u32()?,
                field_id: self.u32()?,
            },
            8 => Opcode::Unary(match self.u8()? {
                0 => UnaryOperator::Negate,
                1 => UnaryOperator::Not,
                tag => {
                    return Err(ArtifactError::new(format!(
                        "invalid unary opcode tag {tag}"
                    )));
                }
            }),
            9 => Opcode::Binary(decode_binary(self.u8()?)?),
            10 => Opcode::Call {
                target: self.target()?,
                argc: self.u32()?,
            },
            11 => Opcode::Jump(self.u32()?),
            12 => Opcode::JumpIfFalse(self.u32()?),
            13 => Opcode::JumpIfTrue(self.u32()?),
            14 => Opcode::Pop,
            15 => Opcode::Dup,
            16 => Opcode::Return,
            17 => Opcode::ReturnUnit,
            18 => Opcode::LoopCountInit {
                end_ip: self.u32()?,
            },
            19 => Opcode::LoopCountNext {
                start_ip: self.u32()?,
            },
            20 => Opcode::LoopEachInit {
                item_slot: self.u32()?,
                end_ip: self.u32()?,
            },
            21 => Opcode::LoopEachNext {
                item_slot: self.u32()?,
                start_ip: self.u32()?,
            },
            22 => Opcode::LoopPop,
            23 => Opcode::IsSuccess,
            24 => Opcode::IsOk,
            25 => Opcode::UnwrapSuccess,
            26 => Opcode::UnwrapError,
            27 => Opcode::WrapSome,
            28 => Opcode::WrapOk,
            29 => Opcode::WrapErr,
            30 => Opcode::MakeNone,
            31 => Opcode::Propagate,
            32 => Opcode::FallbackCall {
                target: self.target()?,
                argc: self.u32()?,
            },
            33 => {
                let operation = match self.u8()? {
                    0 => OptionResultOperation::Map,
                    1 => OptionResultOperation::MapError,
                    2 => OptionResultOperation::AndThen,
                    tag => {
                        return Err(ArtifactError::new(format!(
                            "invalid option/result op tag {tag}"
                        )));
                    }
                };
                Opcode::OptionResultCall {
                    operation,
                    target: self.target()?,
                    argc: self.u32()?,
                }
            }
            34 => Opcode::FilterCall {
                target: self.target()?,
                argc: self.u32()?,
            },
            35 => Opcode::FilterMapCall {
                target: self.target()?,
                argc: self.u32()?,
            },
            36 => Opcode::ForEachCall {
                target: self.target()?,
                argc: self.u32()?,
            },
            37 => Opcode::FoldCall {
                target: self.target()?,
                argc: self.u32()?,
            },
            38 => Opcode::BindError(self.u32()?),
            39 => Opcode::MakeEnum {
                enum_id: self.u32()?,
                variant_idx: self.u32()?,
                argc: self.u32()?,
            },
            40 => Opcode::GetEnumTag,
            41 => Opcode::GetEnumField(self.u32()?),
            tag => return Err(ArtifactError::new(format!("unknown opcode tag {tag}"))),
        })
    }
}

/// Decodes and validates a `.flowc` artifact, rejecting invalid magic, unsupported
/// versions, corrupted checksums, or truncated/out-of-bounds payloads without panicking.
pub fn decode(bytes: &[u8]) -> Result<BytecodeProgram, ArtifactError> {
    if bytes.len() < 4 + 2 + 2 + 4 + 4 + 8 {
        return Err(ArtifactError::new("artifact is too short"));
    }
    let payload_len = bytes.len() - 8;
    let payload = &bytes[..payload_len];
    let expected_checksum = u64::from_le_bytes(bytes[payload_len..].try_into().expect("8 bytes"));
    let actual_checksum = fnv1a64(payload);
    if expected_checksum != actual_checksum {
        return Err(ArtifactError::new("artifact checksum mismatch"));
    }

    let mut dec = Decoder::new(payload);
    let magic = dec.take(4)?;
    if magic != MAGIC {
        return Err(ArtifactError::new("invalid artifact magic header"));
    }
    let format_version = dec.u16()?;
    if format_version != FORMAT_VERSION && format_version != FORMAT_VERSION_V2 {
        return Err(ArtifactError::new(format!(
            "unsupported artifact format version {format_version} (expected {FORMAT_VERSION} or {FORMAT_VERSION_V2})"
        )));
    }
    let abi_version = dec.u16()?;
    if abi_version != ABI_VERSION {
        return Err(ArtifactError::new(format!(
            "unsupported runtime ABI version {abi_version} (expected {ABI_VERSION})"
        )));
    }
    let capability_bits = dec.u32()?;
    let known_capabilities = (1 << 7) - 1;
    if capability_bits & !known_capabilities != 0 {
        return Err(ArtifactError::new("artifact has unknown capability flags"));
    }
    let capabilities = CapabilitySet::from_bits(capability_bits);
    let entry = dec.u32()?;

    let str_count = dec.u32()? as usize;
    let mut strings = Vec::new();
    for _ in 0..str_count {
        strings.push(dec.str()?);
    }

    let const_count = dec.u32()? as usize;
    let mut constants = Vec::new();
    for _ in 0..const_count {
        constants.push(match dec.u8()? {
            0 => ConstValue::Unit,
            1 => ConstValue::Int(dec.i64()?),
            2 => ConstValue::Float(dec.f64()?),
            3 => ConstValue::Bool(match dec.u8()? {
                0 => false,
                1 => true,
                v => return Err(ArtifactError::new(format!("invalid bool byte {v}"))),
            }),
            4 => ConstValue::String(dec.str()?),
            tag => return Err(ArtifactError::new(format!("invalid constant tag {tag}"))),
        });
    }

    let struct_count = dec.u32()? as usize;
    let mut structs = Vec::new();
    for _ in 0..struct_count {
        let name = dec.str()?;
        let field_count = dec.u32()? as usize;
        let mut fields = Vec::new();
        for _ in 0..field_count {
            fields.push(dec.str()?);
        }
        structs.push(StructMeta { name, fields });
    }

    let mut enums = Vec::new();
    if format_version == FORMAT_VERSION_V2 {
        let enum_count = dec.u32()? as usize;
        for _ in 0..enum_count {
            let name = dec.str()?;
            let variant_count = dec.u32()? as usize;
            let mut variants = Vec::new();
            for _ in 0..variant_count {
                let vname = dec.str()?;
                let field_count = dec.u32()?;
                variants.push(EnumVariantMeta {
                    name: vname,
                    field_count,
                });
            }
            enums.push(EnumMeta { name, variants });
        }
    }

    let fn_count = dec.u32()? as usize;
    let mut functions = Vec::new();
    for _ in 0..fn_count {
        let name = dec.str()?;
        let param_count = dec.u32()?;
        let local_count = dec.u32()?;
        let local_name_count = dec.u32()? as usize;
        let mut local_names = Vec::new();
        for _ in 0..local_name_count {
            local_names.push(dec.str()?);
        }
        let op_count = dec.u32()? as usize;
        let mut instructions = Vec::new();
        for _ in 0..op_count {
            instructions.push(dec.opcode()?);
        }
        let span_count = dec.u32()? as usize;
        if span_count != op_count {
            return Err(ArtifactError::new(
                "artifact span table length does not match instruction count",
            ));
        }
        let mut spans = Vec::new();
        for _ in 0..span_count {
            spans.push(dec.span()?);
        }
        functions.push(FunctionCode {
            name,
            param_count,
            local_count,
            local_names,
            instructions,
            spans,
        });
    }

    if dec.offset != payload.len() {
        return Err(ArtifactError::new("trailing bytes in artifact payload"));
    }
    if (entry as usize) >= functions.len() {
        return Err(ArtifactError::new("artifact entry function out of bounds"));
    }

    let program = BytecodeProgram {
        format_version,
        abi_version,
        capabilities,
        entry,
        strings,
        constants,
        structs,
        enums,
        functions,
    };
    validate_program(&program)?;
    Ok(program)
}

pub fn validate_program(program: &BytecodeProgram) -> Result<(), ArtifactError> {
    if program.format_version != FORMAT_VERSION && program.format_version != FORMAT_VERSION_V2 {
        return Err(ArtifactError::new("unsupported artifact format version"));
    }
    if program.format_version == FORMAT_VERSION && !program.enums.is_empty() {
        return Err(ArtifactError::new(
            "format v1 artifacts cannot contain enum metadata",
        ));
    }
    if program.abi_version != ABI_VERSION {
        return Err(ArtifactError::new("unsupported runtime ABI version"));
    }
    if program.capabilities.to_bits() & !((1 << 7) - 1) != 0 {
        return Err(ArtifactError::new("artifact has unknown capability flags"));
    }
    let entry = program.entry as usize;
    if entry >= program.functions.len() {
        return Err(ArtifactError::new("artifact entry function out of bounds"));
    }

    let check_target = |target: &CallTarget| -> Result<(), ArtifactError> {
        match target {
            CallTarget::User(id) if (*id as usize) >= program.functions.len() => {
                Err(ArtifactError::new("artifact function target out of bounds"))
            }
            CallTarget::StructCtor(id) if (*id as usize) >= program.structs.len() => {
                Err(ArtifactError::new("artifact struct target out of bounds"))
            }
            CallTarget::EnumCtor {
                enum_id,
                variant_idx,
            } => {
                let Some(en) = program.enums.get(*enum_id as usize) else {
                    return Err(ArtifactError::new("artifact enum target out of bounds"));
                };
                if (*variant_idx as usize) >= en.variants.len() {
                    return Err(ArtifactError::new("artifact enum variant out of bounds"));
                }
                Ok(())
            }
            CallTarget::Std { module, member }
                if (*module as usize) >= program.strings.len()
                    || (*member as usize) >= program.strings.len() =>
            {
                Err(ArtifactError::new(
                    "artifact standard-library name out of bounds",
                ))
            }
            _ => Ok(()),
        }
    };

    for (function_index, function) in program.functions.iter().enumerate() {
        if function.param_count > function.local_count
            || (!function.local_names.is_empty()
                && function.local_names.len() != function.local_count as usize)
        {
            return Err(ArtifactError::new(format!(
                "invalid local table in function {function_index}"
            )));
        }
        if function.instructions.len() != function.spans.len() {
            return Err(ArtifactError::new(format!(
                "artifact span table length does not match instruction count in function {function_index}"
            )));
        }

        let check_local = |slot: u32| -> Result<(), ArtifactError> {
            if slot >= function.local_count {
                Err(ArtifactError::new("artifact local slot out of bounds"))
            } else {
                Ok(())
            }
        };
        let check_jump = |target: u32| -> Result<(), ArtifactError> {
            if target as usize > function.instructions.len() {
                Err(ArtifactError::new("artifact jump target out of bounds"))
            } else {
                Ok(())
            }
        };

        for opcode in &function.instructions {
            match opcode {
                Opcode::Const(id) if (*id as usize) >= program.constants.len() => {
                    return Err(ArtifactError::new("artifact constant index out of bounds"));
                }
                Opcode::MakeEnum {
                    enum_id,
                    variant_idx,
                    argc,
                } => {
                    let Some(en) = program.enums.get(*enum_id as usize) else {
                        return Err(ArtifactError::new(
                            "artifact MakeEnum enum_id out of bounds",
                        ));
                    };
                    let Some(variant) = en.variants.get(*variant_idx as usize) else {
                        return Err(ArtifactError::new(
                            "artifact MakeEnum variant_idx out of bounds",
                        ));
                    };
                    if *argc != variant.field_count {
                        return Err(ArtifactError::new("artifact MakeEnum argc mismatch"));
                    }
                }
                Opcode::GetEnumTag | Opcode::GetEnumField(_) => {}
                Opcode::LoadLocal(slot) | Opcode::StoreLocal(slot) | Opcode::BindError(slot) => {
                    check_local(*slot)?;
                }
                Opcode::FormatString(segments) => {
                    for segment in segments {
                        match segment {
                            FormatSegment::Text(id) if (*id as usize) >= program.strings.len() => {
                                return Err(ArtifactError::new(
                                    "artifact format string index out of bounds",
                                ));
                            }
                            FormatSegment::Local(slot) => check_local(*slot)?,
                            _ => {}
                        }
                    }
                }
                Opcode::MakeMap(keys) => {
                    if keys
                        .iter()
                        .any(|id| (*id as usize) >= program.strings.len())
                    {
                        return Err(ArtifactError::new("artifact map key index out of bounds"));
                    }
                }
                Opcode::GetField {
                    struct_id,
                    field_id,
                } => {
                    let structure = program
                        .structs
                        .get(*struct_id as usize)
                        .ok_or_else(|| ArtifactError::new("artifact struct index out of bounds"))?;
                    if *field_id as usize >= structure.fields.len() {
                        return Err(ArtifactError::new("artifact field index out of bounds"));
                    }
                }
                Opcode::Call { target, .. }
                | Opcode::FallbackCall { target, .. }
                | Opcode::OptionResultCall { target, .. }
                | Opcode::FilterCall { target, .. }
                | Opcode::FilterMapCall { target, .. }
                | Opcode::ForEachCall { target, .. }
                | Opcode::FoldCall { target, .. } => check_target(target)?,
                Opcode::Jump(target) | Opcode::JumpIfFalse(target) | Opcode::JumpIfTrue(target) => {
                    check_jump(*target)?
                }
                Opcode::LoopCountInit { end_ip } | Opcode::LoopEachInit { end_ip, .. } => {
                    check_jump(*end_ip)?;
                    if let Opcode::LoopEachInit { item_slot, .. } = opcode {
                        check_local(*item_slot)?;
                    }
                }
                Opcode::LoopCountNext { start_ip } | Opcode::LoopEachNext { start_ip, .. } => {
                    check_jump(*start_ip)?;
                    if let Opcode::LoopEachNext { item_slot, .. } = opcode {
                        check_local(*item_slot)?;
                    }
                }
                _ => {}
            }
        }
    }

    if program.functions[entry].param_count != 0 {
        return Err(ArtifactError::new(
            "artifact entry function must not have parameters",
        ));
    }
    Ok(())
}
