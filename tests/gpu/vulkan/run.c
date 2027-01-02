// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Runs the SPIR-V form of the kernels of tests/conformance/run/gpu_kernels.dovy
// and gpu_shared.dovy on the first Vulkan device (lavapipe, Mesa's Vulkan
// on the CPU, where there is no GPU), with the arguments laid out as the
// WGSL writer reads them (src/compiler-rs/dovy_codegen_gpu/src/wgsl.rs), and prints
// what tests/gpu/webgpu/run.js prints for the same launches.
// src/compiler-rs/dovy_cli/tests/gpu.rs compares it with the CPU fallback.
//
//   run <directory of the kernels' .spv files>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <vulkan/vulkan.h>

#define CHECK(call) do { VkResult r_ = (call); if (r_ != VK_SUCCESS) { printf("error: %s: %d\n", #call, r_); exit(1); } } while (0)

static VkDevice dev;
static VkPhysicalDevice phys;
static VkQueue queue;
static uint32_t family;

typedef struct { VkBuffer buf; VkDeviceMemory mem; void *map; size_t size; } Buffer;

static Buffer buffer(size_t size) {
    Buffer b = {0};
    b.size = size;
    VkBufferCreateInfo bi = {VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO};
    bi.size = size;
    bi.usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
    CHECK(vkCreateBuffer(dev, &bi, NULL, &b.buf));
    VkMemoryRequirements req;
    vkGetBufferMemoryRequirements(dev, b.buf, &req);
    VkPhysicalDeviceMemoryProperties props;
    vkGetPhysicalDeviceMemoryProperties(phys, &props);
    uint32_t want = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, type = 0;
    for (uint32_t i = 0; i < props.memoryTypeCount; i++)
        if ((req.memoryTypeBits & (1u << i)) && (props.memoryTypes[i].propertyFlags & want) == want) { type = i; break; }
    VkMemoryAllocateInfo ai = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO};
    ai.allocationSize = req.size;
    ai.memoryTypeIndex = type;
    CHECK(vkAllocateMemory(dev, &ai, NULL, &b.mem));
    CHECK(vkBindBufferMemory(dev, b.buf, b.mem, 0));
    CHECK(vkMapMemory(dev, b.mem, 0, size, 0, &b.map));
    memset(b.map, 0, size);
    return b;
}

static void release(Buffer b) {
    vkUnmapMemory(dev, b.mem);
    vkDestroyBuffer(dev, b.buf, NULL);
    vkFreeMemory(dev, b.mem, NULL);
}

// A parameter: a scalar `f32`, a value of `f32`s, or a slice.
enum { F32, BYTES, SLICE_F32, SLICE_I64, SLICE_I32 };
typedef struct { int kind; int n; double v[8]; } Param;
typedef struct { const char *kernel; int nparams; Param p[3]; int threads, block, show; } Launch;

// The shortest decimal that reads back as the same `f32`, as Dovy prints.
static void print_f32(float v) {
    char s[32];
    if (v == (float)(long)v) { printf("%ld", (long)v); return; }
    for (int p = 1; p <= 9; p++) {
        snprintf(s, sizeof s, "%.*g", p, v);
        if (strtof(s, NULL) == v) { printf("%s", s); return; }
    }
    printf("%.9g", v);
}

static uint32_t *read_spv(const char *dir, const char *name, size_t *words) {
    char path[512];
    snprintf(path, sizeof path, "%s/%s.spv", dir, name);
    FILE *f = fopen(path, "rb");
    if (!f) { printf("error: no %s\n", path); exit(1); }
    fseek(f, 0, SEEK_END);
    long n = ftell(f);
    fseek(f, 0, SEEK_SET);
    uint32_t *w = malloc((size_t)n);
    if (fread(w, 1, (size_t)n, f) != (size_t)n) exit(1);
    fclose(f);
    *words = (size_t)n / 4;
    return w;
}

// The block's size over the entry point's `LocalSize` (as the `gpu`
// package and dovy_codegen_gpu::spirv::set_block_size do).
static void set_block_size(uint32_t *w, size_t n, uint32_t size) {
    for (size_t at = 5; at < n;) {
        uint32_t count = w[at] >> 16, op = w[at] & 0xffff;
        if (op == 16 && count == 6 && w[at + 2] == 17) { w[at + 3] = size; return; }
        if (count == 0) break;
        at += count;
    }
    printf("error: no LocalSize\n");
    exit(1);
}

static void run(const char *dir, const Launch *l) {
    size_t nwords;
    uint32_t *code = read_spv(dir, l->kernel, &nwords);
    set_block_size(code, nwords, (uint32_t)l->block);
    // The device's buffer, the arguments and the failed thread.
    uint32_t args[64];
    int na = 0, at = 16, places[3];
    for (int i = 0; i < l->nparams; i++) {
        const Param *p = &l->p[i];
        if (p->kind >= SLICE_F32) {
            int size = p->kind == SLICE_I64 ? 8 : 4;
            places[i] = at;
            args[na++] = (uint32_t)at; args[na++] = 0; args[na++] = (uint32_t)p->n; args[na++] = 0;
            at += (p->n * size + 15) / 16 * 16;
        } else if (p->kind == F32) {
            float f = (float)p->v[0];
            memcpy(&args[na++], &f, 4);
            args[na++] = 0;
            places[i] = -1;
        } else {
            for (int j = 0; j < p->n; j++) { float f = (float)p->v[j]; memcpy(&args[na++], &f, 4); }
            if (p->n % 2) args[na++] = 0;
            places[i] = -1;
        }
    }
    args[na++] = (uint32_t)l->threads; args[na++] = 0;
    Buffer mem = buffer((size_t)at), arg = buffer((size_t)na * 4), failed = buffer(4);
    memcpy(arg.map, args, (size_t)na * 4);
    *(int32_t *)failed.map = 0x7fffffff;
    for (int i = 0; i < l->nparams; i++) {
        const Param *p = &l->p[i];
        for (int j = 0; j < p->n && p->kind >= SLICE_F32; j++) {
            char *d = (char *)mem.map + places[i];
            if (p->kind == SLICE_F32) ((float *)d)[j] = (float)p->v[j];
            else if (p->kind == SLICE_I32) ((int32_t *)d)[j] = (int32_t)p->v[j];
            else ((int64_t *)d)[j] = (int64_t)p->v[j];
        }
    }
    VkShaderModuleCreateInfo si = {VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO};
    si.codeSize = nwords * 4;
    si.pCode = code;
    VkShaderModule module;
    CHECK(vkCreateShaderModule(dev, &si, NULL, &module));
    VkDescriptorSetLayoutBinding b[3];
    for (int i = 0; i < 3; i++) {
        b[i] = (VkDescriptorSetLayoutBinding){(uint32_t)i, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT, NULL};
    }
    VkDescriptorSetLayoutCreateInfo li = {VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO};
    li.bindingCount = 3;
    li.pBindings = b;
    VkDescriptorSetLayout set_layout;
    CHECK(vkCreateDescriptorSetLayout(dev, &li, NULL, &set_layout));
    VkPipelineLayoutCreateInfo pli = {VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
    pli.setLayoutCount = 1;
    pli.pSetLayouts = &set_layout;
    VkPipelineLayout layout;
    CHECK(vkCreatePipelineLayout(dev, &pli, NULL, &layout));
    VkComputePipelineCreateInfo ci = {VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO};
    ci.stage = (VkPipelineShaderStageCreateInfo){VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO};
    ci.stage.stage = VK_SHADER_STAGE_COMPUTE_BIT;
    ci.stage.module = module;
    ci.stage.pName = l->kernel;
    ci.layout = layout;
    VkPipeline pipeline;
    CHECK(vkCreateComputePipelines(dev, VK_NULL_HANDLE, 1, &ci, NULL, &pipeline));
    VkDescriptorPoolSize ps = {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 3};
    VkDescriptorPoolCreateInfo pi = {VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO};
    pi.maxSets = 1;
    pi.poolSizeCount = 1;
    pi.pPoolSizes = &ps;
    VkDescriptorPool pool;
    CHECK(vkCreateDescriptorPool(dev, &pi, NULL, &pool));
    VkDescriptorSetAllocateInfo dai = {VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO};
    dai.descriptorPool = pool;
    dai.descriptorSetCount = 1;
    dai.pSetLayouts = &set_layout;
    VkDescriptorSet set;
    CHECK(vkAllocateDescriptorSets(dev, &dai, &set));
    Buffer bufs[3] = {mem, arg, failed};
    VkDescriptorBufferInfo infos[3];
    VkWriteDescriptorSet writes[3];
    for (int i = 0; i < 3; i++) {
        infos[i] = (VkDescriptorBufferInfo){bufs[i].buf, 0, VK_WHOLE_SIZE};
        writes[i] = (VkWriteDescriptorSet){VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET};
        writes[i].dstSet = set;
        writes[i].dstBinding = (uint32_t)i;
        writes[i].descriptorCount = 1;
        writes[i].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
        writes[i].pBufferInfo = &infos[i];
    }
    vkUpdateDescriptorSets(dev, 3, writes, 0, NULL);
    VkCommandPoolCreateInfo cpi = {VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
    cpi.queueFamilyIndex = family;
    VkCommandPool cpool;
    CHECK(vkCreateCommandPool(dev, &cpi, NULL, &cpool));
    VkCommandBufferAllocateInfo cai = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
    cai.commandPool = cpool;
    cai.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
    cai.commandBufferCount = 1;
    VkCommandBuffer cmd;
    CHECK(vkAllocateCommandBuffers(dev, &cai, &cmd));
    VkCommandBufferBeginInfo bbi = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    CHECK(vkBeginCommandBuffer(cmd, &bbi));
    vkCmdBindPipeline(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, pipeline);
    vkCmdBindDescriptorSets(cmd, VK_PIPELINE_BIND_POINT_COMPUTE, layout, 0, 1, &set, 0, NULL);
    vkCmdDispatch(cmd, (uint32_t)((l->threads + l->block - 1) / l->block), 1, 1);
    VkMemoryBarrier mb = {VK_STRUCTURE_TYPE_MEMORY_BARRIER, NULL, VK_ACCESS_SHADER_WRITE_BIT, VK_ACCESS_HOST_READ_BIT};
    vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, VK_PIPELINE_STAGE_HOST_BIT, 0, 1, &mb, 0, NULL, 0, NULL);
    CHECK(vkEndCommandBuffer(cmd));
    VkSubmitInfo sub = {VK_STRUCTURE_TYPE_SUBMIT_INFO};
    sub.commandBufferCount = 1;
    sub.pCommandBuffers = &cmd;
    CHECK(vkQueueSubmit(queue, 1, &sub, VK_NULL_HANDLE));
    CHECK(vkQueueWaitIdle(queue));
    int32_t thread = *(int32_t *)failed.map;
    if (thread != 0x7fffffff) printf("kernel `%s` failed in thread %d\n", l->kernel, thread);
    const Param *p = &l->p[l->show];
    printf("%s: [", l->kernel);
    for (int j = 0; j < p->n; j++) {
        const char *d = (const char *)mem.map + places[l->show];
        if (j) printf(", ");
        if (p->kind == SLICE_F32) print_f32(((const float *)d)[j]);
        else if (p->kind == SLICE_I32) printf("%d", ((const int32_t *)d)[j]);
        else printf("%lld", (long long)((const int64_t *)d)[j]);
    }
    printf("]\n");
    vkDestroyCommandPool(dev, cpool, NULL);
    vkDestroyDescriptorPool(dev, pool, NULL);
    vkDestroyPipeline(dev, pipeline, NULL);
    vkDestroyPipelineLayout(dev, layout, NULL);
    vkDestroyDescriptorSetLayout(dev, set_layout, NULL);
    vkDestroyShaderModule(dev, module, NULL);
    release(mem); release(arg); release(failed);
    free(code);
}

int main(int argc, char **argv) {
    if (argc < 2) return 2;
    VkApplicationInfo app = {VK_STRUCTURE_TYPE_APPLICATION_INFO};
    app.apiVersion = VK_API_VERSION_1_1;
    VkInstanceCreateInfo ii = {VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
    ii.pApplicationInfo = &app;
    VkInstance inst;
    if (vkCreateInstance(&ii, NULL, &inst) != VK_SUCCESS) { printf("error: no Vulkan\n"); return 0; }
    uint32_t n = 1;
    if (vkEnumeratePhysicalDevices(inst, &n, &phys) < 0 || n == 0) { printf("error: no Vulkan device\n"); return 0; }
    VkPhysicalDeviceProperties props;
    vkGetPhysicalDeviceProperties(phys, &props);
    printf("device: %s\n", props.deviceName);
    uint32_t nf = 0;
    vkGetPhysicalDeviceQueueFamilyProperties(phys, &nf, NULL);
    VkQueueFamilyProperties qf[16];
    if (nf > 16) nf = 16;
    vkGetPhysicalDeviceQueueFamilyProperties(phys, &nf, qf);
    for (family = 0; family < nf && !(qf[family].queueFlags & VK_QUEUE_COMPUTE_BIT); family++) {}
    float prio = 1;
    VkDeviceQueueCreateInfo qi = {VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO};
    qi.queueFamilyIndex = family;
    qi.queueCount = 1;
    qi.pQueuePriorities = &prio;
    VkDeviceCreateInfo di = {VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO};
    di.queueCreateInfoCount = 1;
    di.pQueueCreateInfos = &qi;
    CHECK(vkCreateDevice(phys, &di, NULL, &dev));
    vkGetDeviceQueue(dev, family, 0, &queue);
    const Launch launches[] = {
        {"saxpy", 3, {{F32, 1, {2}}, {SLICE_F32, 5, {1, 2, 3, 4, 5}}, {SLICE_F32, 5, {10, 20, 30, 40, 50}}}, 5, 2, 2},
        {"collatz", 2, {{SLICE_I64, 5, {1, 6, 7, 27, 97}}, {SLICE_I64, 5, {0}}}, 5, 256, 1},
        {"affine", 3, {{BYTES, 2, {0.5, 0.25}}, {SLICE_F32, 4, {-1, 0.25, 0.5, 2}}, {SLICE_F32, 4, {0}}}, 4, 256, 2},
        {"places", 1, {{SLICE_I64, 7, {0}}}, 7, 3, 0},
        {"outOfRange", 1, {{SLICE_I32, 4, {0}}}, 4, 256, 0},
        // Its numbers climb past 2^31: the thread fails.
        {"collatz", 2, {{SLICE_I64, 1, {837799}}, {SLICE_I64, 1, {0}}}, 1, 1, 1},
        {"ownSlots", 1, {{SLICE_I64, 8, {0}}}, 8, 4, 0},
    };
    for (size_t i = 0; i < sizeof launches / sizeof launches[0]; i++) run(argv[1], &launches[i]);
    vkDestroyDevice(dev, NULL);
    vkDestroyInstance(inst, NULL);
    return 0;
}
