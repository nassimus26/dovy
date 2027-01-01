// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs the WGSL form of the kernels of tests/conformance/run/gpu_kernels.dovy
// and gpu_shared.dovy on WebGPU, in headless Chromium (SwiftShader where
// there is no GPU), with the arguments laid out as the WGSL writer
// (src/compiler-rs/dovy_codegen_gpu/src/wgsl.rs) reads them, and prints what the
// programs print for the same launches. src/compiler-rs/dovy_cli/tests/gpu.rs
// compares it with the CPU fallback of the launchers.
//
//   node run.js <directory of the kernels' .wgsl files>
const fs = require('fs');
const http = require('http');
const path = require('path');
const { chromium } = require('playwright');

const dir = process.argv[2];
const read = (name) => fs.readFileSync(path.join(dir, name + '.wgsl'), 'utf8');

// Each launch: the kernel, its parameters, the number of threads and the
// block's size, as the programs launch them.
const f32s = (v) => ({ slice: 'f32', values: v });
const ints = (v) => ({ slice: 'i64', values: v });
const i32s = (v) => ({ slice: 'i32', values: v });
const launches = [
  { kernel: 'saxpy', params: [{ f32: 2 }, f32s([1, 2, 3, 4, 5]), f32s([10, 20, 30, 40, 50])], threads: 5, block: 2, show: 2 },
  { kernel: 'collatz', params: [ints([1, 6, 7, 27, 97]), ints([0, 0, 0, 0, 0])], threads: 5, block: 256, show: 1 },
  { kernel: 'affine', params: [{ bytes: [0.5, 0.25] }, f32s([-1, 0.25, 0.5, 2]), f32s([0, 0, 0, 0])], threads: 4, block: 256, show: 2 },
  { kernel: 'places', params: [ints([0, 0, 0, 0, 0, 0, 0])], threads: 7, block: 3, show: 0 },
  { kernel: 'outOfRange', params: [i32s([0, 0, 0, 0])], threads: 4, block: 256, show: 0 },
  // Its numbers climb past 2^31: on WebGPU, whose integers hold 32 bits,
  // the thread fails rather than giving another count.
  { kernel: 'collatz', params: [ints([837799]), ints([0])], threads: 1, block: 1, show: 1 },
  { kernel: 'ownSlots', params: [ints([0, 0, 0, 0, 0, 0, 0, 0])], threads: 8, block: 4, show: 0 },
];
for (const l of launches) l.code = read(l.kernel);

const page = async (launches) => {
  const adapter = await navigator.gpu.requestAdapter();
  const device = await adapter.requestDevice();
  const out = [];
  // The shortest decimal that reads back as the same `f32`, as Dovy prints.
  const f32 = (v) => {
    if (Number.isInteger(v)) return String(v);
    for (let p = 1; p <= 9; p++) {
      const s = String(Number(v.toPrecision(p)));
      if (Math.fround(Number(s)) === v) return s;
    }
    return String(v);
  };
  for (const l of launches) {
    device.pushErrorScope('validation');
    const module = device.createShaderModule({ code: l.code });
    const info = await module.getCompilationInfo();
    for (const m of info.messages) if (m.type === 'error') out.push(`${l.kernel}: WGSL error ${m.lineNum}:${m.linePos}: ${m.message}`);
    const pipeline = device.createComputePipeline({
      layout: 'auto',
      compute: { module, entryPoint: l.kernel, constants: { dovy_block_size: l.block } },
    });
    // The device's buffer: every slice from byte 16 on, 16-aligned; the
    // arguments' words.
    let at = 16;
    const args = [];
    const places = [];
    for (const p of l.params) {
      if (p.slice) {
        const size = p.slice === 'i64' ? 8 : 4;
        places.push(at);
        args.push(at, 0, p.values.length, 0);
        at += Math.ceil((p.values.length * size) / 16) * 16;
      } else if (p.f32 !== undefined) {
        places.push(-1);
        args.push(new Uint32Array(new Float32Array([p.f32]).buffer)[0], 0);
      } else {
        places.push(-1);
        const words = new Uint32Array(new Float32Array(p.bytes).buffer);
        for (const w of words) args.push(w);
        if (words.length % 2) args.push(0);
      }
    }
    args.push(l.threads, 0);
    const memory = new ArrayBuffer(Math.max(at, 16));
    const dv = new DataView(memory);
    l.params.forEach((p, i) => {
      if (!p.slice) return;
      p.values.forEach((v, j) => {
        if (p.slice === 'f32') dv.setFloat32(places[i] + 4 * j, v, true);
        else if (p.slice === 'i32') dv.setInt32(places[i] + 4 * j, v, true);
        else dv.setBigInt64(places[i] + 8 * j, BigInt(v), true);
      });
    });
    const usage = GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC | GPUBufferUsage.COPY_DST;
    const mem = device.createBuffer({ size: memory.byteLength, usage });
    device.queue.writeBuffer(mem, 0, memory);
    const argBuf = device.createBuffer({ size: args.length * 4, usage });
    device.queue.writeBuffer(argBuf, 0, new Uint32Array(args));
    const failed = device.createBuffer({ size: 4, usage });
    device.queue.writeBuffer(failed, 0, new Int32Array([0x7fffffff]));
    const group = device.createBindGroup({
      layout: pipeline.getBindGroupLayout(0),
      entries: [mem, argBuf, failed].map((buffer, binding) => ({ binding, resource: { buffer } })),
    });
    const enc = device.createCommandEncoder();
    const pass = enc.beginComputePass();
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, group);
    pass.dispatchWorkgroups(Math.ceil(l.threads / l.block));
    pass.end();
    const back = device.createBuffer({ size: memory.byteLength + 16, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
    enc.copyBufferToBuffer(mem, 0, back, 0, memory.byteLength);
    enc.copyBufferToBuffer(failed, 0, back, memory.byteLength, 4);
    device.queue.submit([enc.finish()]);
    const err = await device.popErrorScope();
    if (err) out.push(`${l.kernel}: ${err.message}`);
    await back.mapAsync(GPUMapMode.READ);
    const got = new DataView(back.getMappedRange().slice(0));
    const thread = got.getInt32(memory.byteLength, true);
    if (thread !== 0x7fffffff) out.push(`kernel \`${l.kernel}\` failed in thread ${thread}`);
    const p = l.params[l.show];
    const vals = p.values.map((_, j) => {
      if (p.slice === 'f32') return f32(got.getFloat32(places[l.show] + 4 * j, true));
      if (p.slice === 'i32') return String(got.getInt32(places[l.show] + 4 * j, true));
      return String(got.getBigInt64(places[l.show] + 8 * j, true));
    });
    out.push(`${l.kernel}: [${vals.join(', ')}]`);
  }
  return { out, adapter: adapter.info ? `${adapter.info.vendor} ${adapter.info.architecture}` : '' };
};

const server = http.createServer((q, r) => { r.setHeader('content-type', 'text/html'); r.end('<!doctype html><title>kernels</title>'); });
server.listen(0, async () => {
  let code = 0;
  const browser = await chromium.launch({ args: ['--enable-unsafe-webgpu'] });
  try {
    const tab = await browser.newPage();
    await tab.goto(`http://localhost:${server.address().port}/`);
    const r = await tab.evaluate(page, launches);
    console.log(`adapter: ${r.adapter}`);
    for (const line of r.out) console.log(line);
  } catch (e) {
    console.log(`error: ${e.message}`);
    code = 1;
  }
  await browser.close();
  server.close();
  process.exit(code);
});
