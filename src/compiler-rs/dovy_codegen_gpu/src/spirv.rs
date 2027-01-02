// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A kernel as SPIR-V for Vulkan: its WGSL ([`crate::wgsl`]) translated
//! by naga, the wgpu project's shader translator, which validates it on
//! the way. So the kernel means on Vulkan what it means on WebGPU, with
//! the same model of memory and of integers, and the same parameters, in
//! the descriptor set 0 at bindings 0 (the device's buffer), 1 (the
//! arguments) and 2 (the failed thread).
//!
//! WGSL's override constant for the block's size has no SPIR-V form
//! naga writes, so the module is written for blocks of [`BLOCK`] threads
//! and a launch writes its own size over the `LocalSize` of the entry
//! point ([`set_block_size`]) before it makes the shader module.

/// The block's size the module is written for.
pub const BLOCK: u32 = 64;

/// The SPIR-V words of the kernel `name` from its WGSL, or why naga
/// refused it (a bug of the WGSL writer).
pub fn from_wgsl(wgsl: &str, name: &str) -> Result<Vec<u32>, String> {
    let text =
        wgsl.replace("override dovy_block_size: u32 = 256u;", &format!("const dovy_block_size: u32 = {BLOCK}u;"));
    let module =
        naga::front::wgsl::parse_str(&text).map_err(|e| format!("kernel `{name}`: {}", e.emit_to_string(&text)))?;
    // A kernel for Vulkan alone may compute over a subgroup (`gpu.vulkan`).
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::SUBGROUP)
        .subgroup_stages(naga::valid::ShaderStages::COMPUTE)
        .subgroup_operations(naga::valid::SubgroupOperationSet::all())
        .validate(&module)
        .map_err(|e| format!("kernel `{name}`: {}", e.emit_to_string(&text)))?;
    let mut options = naga::back::spv::Options { lang_version: (1, 3), ..Default::default() };
    // naga adds the names of everything when it is itself a debug build: a
    // kernel is the same whichever `dovy` compiled it.
    options.flags.remove(naga::back::spv::WriterFlags::DEBUG);
    let pipeline =
        naga::back::spv::PipelineOptions { shader_stage: naga::ShaderStage::Compute, entry_point: name.to_string() };
    naga::back::spv::write_vec(&module, &info, &options, Some(&pipeline))
        .map(|words| without_shared_strides(&words))
        .map_err(|e| format!("kernel `{name}`: {e}"))
}

/// The module without the `ArrayStride` of the arrays a block shares:
/// naga lays every array out, and Vulkan allows no layout in the
/// `Workgroup` storage class (VUID-StandaloneSpirv-None-10684). A buffer's
/// array has no fixed size, so it is never the type of a shared one.
/// `dovyc` does the same to what naga's tool writes
/// (src/compiler/src/gpucode/embed.dovy).
fn without_shared_strides(words: &[u32]) -> Vec<u32> {
    let mut shared = Vec::new();
    for i in instructions(words) {
        // OpTypePointer %result Workgroup %type
        if i[0] & 0xffff == 32 && i.len() == 4 && i[2] == 4 {
            shared.push(i[3]);
        }
    }
    let mut out = words[..words.len().min(5)].to_vec();
    for i in instructions(words) {
        // OpDecorate %type ArrayStride n
        if !(i[0] & 0xffff == 71 && i.len() == 4 && i[2] == 6 && shared.contains(&i[1])) {
            out.extend_from_slice(i);
        }
    }
    out
}

/// The instructions after the header of 5 words: each starts with its word
/// count (high half) and its opcode (low half).
fn instructions(words: &[u32]) -> impl Iterator<Item = &[u32]> {
    let mut rest = words.get(5..).unwrap_or_default();
    std::iter::from_fn(move || {
        let count = (*rest.first()? >> 16) as usize;
        let (one, after) = rest.split_at_checked(count.max(1))?;
        rest = after;
        Some(one)
    })
}

/// The kernel as the program embeds it for the `gpu` package's Vulkan
/// launch: the SPIR-V's bytes in base64, or `!` and why there is none.
pub fn embedded(spirv: &Result<Vec<u32>, String>) -> String {
    match spirv {
        Ok(words) => crate::amdgpu::base64(&bytes(words)),
        Err(why) => format!("!{why}"),
    }
}

/// The words as bytes, little-endian, as a `.spv` file holds them.
pub fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// Write `size` threads per block over the `LocalSize` execution mode of
/// the module; false when it has none. What a launcher does to the words
/// before it makes the shader module (the `gpu` package does the same).
pub fn set_block_size(words: &mut [u32], size: u32) -> bool {
    // After the header of 5 words, each instruction starts with its word
    // count (high half) and its opcode (low half).
    let mut at = 5;
    while at < words.len() {
        let count = (words[at] >> 16) as usize;
        let opcode = words[at] & 0xffff;
        // OpExecutionMode %entry LocalSize x y z
        if opcode == 16 && count == 6 && words[at + 2] == 17 {
            words[at + 3] = size;
            return true;
        }
        if count == 0 {
            return false;
        }
        at += count;
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_shared_array_has_no_stride_and_a_buffers_keeps_it() {
        let header = [0x0723_0203, 0x0001_0300, 0, 10, 0];
        // OpDecorate %5 ArrayStride 4, and of %6; then OpTypePointer %7
        // Workgroup %5 and %8 StorageBuffer %6.
        let (shared, buffer) = ([(4 << 16) | 71, 5, 6, 4], [(4 << 16) | 71, 6, 6, 4]);
        let types = [(4 << 16) | 32, 7, 4, 5, (4 << 16) | 32, 8, 12, 6];
        let all = [&header[..], &shared, &buffer, &types].concat();
        assert_eq!(super::without_shared_strides(&all), [&header[..], &buffer, &types].concat());
    }

    #[test]
    fn the_block_size_is_written_over_local_size() {
        // A header, then OpExecutionMode %4 LocalSize 64 1 1.
        let mut words = vec![0x0723_0203, 0x0001_0300, 0, 10, 0, (6 << 16) | 16, 4, 17, 64, 1, 1];
        assert!(super::set_block_size(&mut words, 3));
        assert_eq!(&words[8..], &[3, 1, 1]);
        assert!(!super::set_block_size(&mut words[..5].to_vec(), 3));
    }
}
