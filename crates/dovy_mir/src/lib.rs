//! MIR: the mid-level representation both backends consume.
//!
//! MIR makes control flow and, later, ownership explicit (chapter 21.4).
//! Everything observable is decided here, before code generation, so that
//! the Cranelift and LLVM backends cannot disagree.
//!
//! This first version carries what the Phase 0 milestone needs: functions
//! made of basic blocks, calls to other functions and to the runtime, and
//! constant data. It grows with the type checker in Phase 1.

pub mod lower;

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FuncId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DataId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockId(pub u32);

/// A whole program, ready for a backend.
#[derive(Debug, Default)]
pub struct Program {
    pub functions: Vec<Function>,
    /// Constant bytes, such as the text of string literals.
    pub data: Vec<Vec<u8>>,
    /// The function `fun main` lowers to; the backend emits `dovy_entry`,
    /// which the runtime calls, as a call to it.
    pub entry: Option<FuncId>,
}

impl Program {
    pub fn function(&self, id: FuncId) -> &Function {
        &self.functions[id.0 as usize]
    }

    pub fn add_data(&mut self, bytes: Vec<u8>) -> DataId {
        if let Some(i) = self.data.iter().position(|d| *d == bytes) {
            return DataId(i as u32);
        }
        self.data.push(bytes);
        DataId(self.data.len() as u32 - 1)
    }
}

#[derive(Debug)]
pub struct Function {
    /// The Dovy name, for diagnostics and debug information.
    pub name: String,
    /// The linker symbol.
    pub symbol: String,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Default)]
pub struct Block {
    pub insts: Vec<Inst>,
    pub terminator: Terminator,
}

#[derive(Debug)]
pub enum Inst {
    Call { callee: Callee, args: Vec<Operand> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Callee {
    Func(FuncId),
    Runtime(RuntimeFn),
}

/// Functions the runtime library provides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeFn {
    /// `print(text)`: (pointer, length) of UTF-8 text.
    Print,
}

impl RuntimeFn {
    pub fn symbol(self) -> &'static str {
        match self {
            RuntimeFn::Print => "dovy_rt_print",
        }
    }

    /// The scalar parameters, in order.
    pub fn params(self) -> &'static [Scalar] {
        match self {
            RuntimeFn::Print => &[Scalar::Ptr, Scalar::Size],
        }
    }
}

/// Machine-level scalar kinds passed to and from the runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scalar {
    /// A pointer: 64-bit on native targets, 32-bit on WebAssembly.
    Ptr,
    /// `c.Size`: pointer-sized.
    Size,
}

#[derive(Debug, Clone, Copy)]
pub enum Operand {
    /// The address of constant data.
    DataAddr(DataId),
    /// A pointer-sized constant.
    Size(u64),
}

#[derive(Debug, Default)]
pub enum Terminator {
    #[default]
    Return,
}

/// A linker symbol for a Dovy function: `_DV`, then each component of the
/// package path and the name, each preceded by its length in bytes.
pub fn mangle(package: &[&str], name: &str) -> String {
    let mut out = String::from("_DV");
    for part in package.iter().copied().chain([name]) {
        out.push_str(&part.len().to_string());
        out.push_str(part);
    }
    out
}

impl fmt::Display for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, d) in self.data.iter().enumerate() {
            writeln!(f, "data d{i} = {:?}", String::from_utf8_lossy(d))?;
        }
        for (i, func) in self.functions.iter().enumerate() {
            let entry = if self.entry == Some(FuncId(i as u32)) { " (entry)" } else { "" };
            writeln!(f, "fn f{i} {} [{}]{entry} {{", func.name, func.symbol)?;
            for (b, block) in func.blocks.iter().enumerate() {
                writeln!(f, "  b{b}:")?;
                for inst in &block.insts {
                    match inst {
                        Inst::Call { callee, args } => {
                            let callee = match callee {
                                Callee::Func(id) => format!("f{}", id.0),
                                Callee::Runtime(rt) => rt.symbol().to_string(),
                            };
                            let args: Vec<String> = args
                                .iter()
                                .map(|a| match a {
                                    Operand::DataAddr(d) => format!("&d{}", d.0),
                                    Operand::Size(n) => n.to_string(),
                                })
                                .collect();
                            writeln!(f, "    call {callee}({})", args.join(", "))?;
                        }
                    }
                }
                match block.terminator {
                    Terminator::Return => writeln!(f, "    return")?,
                }
            }
            writeln!(f, "}}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mangling() {
        assert_eq!(super::mangle(&["hello"], "main"), "_DV5hello4main");
        assert_eq!(super::mangle(&["a", "bc"], "θ"), "_DV1a2bc2θ");
    }
}
