// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// A stand-in for the Objective-C runtime and Metal, for machines without
// them (src/compiler-rs/dovy_cli/tests/gpu.rs): `gpu.Device.openMetal()` loads it
// through `DOVY_METAL_LIBRARY`. It answers the messages src/std/gpu/metal.dovy
// sends, and refuses any other. A kernel's Metal source is compiled as C++
// against tests/gpu/metal/metal_stdlib and run on the CPU: each block's
// threads as contexts that hand over at a barrier, with the block's
// `threadgroup` arrays shared between them. It is not Metal: it shows that
// the messages, the arguments' layout and what the source computes are
// right, not that Apple's compiler takes the source, nor how fast it runs.
//
// Kernels run as late as Metal could run them, when the program waits, so
// a program that reads a buffer too early reads what was there before. A
// released buffer no kernel uses is overwritten. With DOVY_METAL_EAGER they
// run as early as Metal could, when they are committed.
//
// The kernels DOVY_METAL_REFUSE names do not compile; `MPS` there is a
// system without Metal Performance Shaders, whose matrix product is played
// here with the rules of its headers: steps that are multiples of each
// other, matrices that end within their buffer, no encoder left open.
//
// Like Metal it takes messages from any thread, here one at a time.
//
// `DOVY_METAL_HEADERS` is the directory of `metal_stdlib`.
#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <dlfcn.h>
#include <fstream>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <ucontext.h>
#include <unistd.h>
#include <vector>

namespace {

struct Memory {
    std::vector<unsigned long> words;
    explicit Memory(size_t n) : words(n / 8 + 1) {}
    ~Memory() { memset(words.data(), 0xA5, words.size() * 8); }
};
using Entry = void (*)(void **args, const uint32_t *place, void (*barrier)());

struct Object {
    std::string kind;
    int count = 1;
    std::string text;
    std::shared_ptr<Memory> memory;
    size_t length = 0;
    Entry entry = nullptr;
    bool syncs = false;
    // Whether its blocks run as one thread, a SIMD group.
    bool grouped = false;
    // The index of each of its buffers, in the order it takes them.
    std::vector<uint64_t> buffers;
    // An encoder's state and a command buffer's launches.
    Object *commands = nullptr;
    Object *pipeline = nullptr;
    std::map<uint64_t, std::pair<std::shared_ptr<Memory>, size_t>> bound;
    std::vector<std::function<void()>> launches;
    uint64_t status = 0;
    bool ended = false;
    // Of a command buffer: its encoder has not ended.
    bool encoding = false;
    // An `MPSMatrixDescriptor`'s and an `MPSMatrix`'s rows, columns,
    // matrices and steps, then a matrix's offset, all but the first three in
    // bytes; an `MPSMatrixMultiplication`'s turns, m, n, k.
    uint64_t sizes[6] = {};
    double alpha = 0, beta = 0;
    // When a command buffer's launches ran, in seconds.
    double began = 0, over = 0;
};

std::vector<Object *> committed;
double now() { return std::chrono::duration<double>(std::chrono::steady_clock::now().time_since_epoch()).count(); }
thread_local int pools = 0; // each thread has its own stack of them

[[noreturn]] void wrong(const std::string &why) {
    fprintf(stderr, "stand-in Metal: %s\n", why.c_str());
    abort();
}

Object *make(const char *kind) {
    auto *o = new Object;
    o->kind = kind;
    return o;
}

Object *error(const std::string &text) {
    auto *e = make("NSError");
    e->text = text;
    return e;
}

Object *library(const std::string &source, void **err) {
    static int made = 0;
    const char *headers = getenv("DOVY_METAL_HEADERS");
    std::string dir = getenv("TMPDIR") ? getenv("TMPDIR") : "/tmp";
    std::string base = dir + "/dovy-metal-" + std::to_string(getpid()) + "-" + std::to_string(made++);
    std::string text = source;
    for (auto [from, to] : {std::pair<std::string, std::string>{"    threadgroup float4 ", "    static float4 "},
                            {"    threadgroup float ", "    static float "}})
        for (size_t at = 0; (at = text.find(from, at)) != std::string::npos; at += to.size()) text.replace(at, from.size(), to);
    // What Apple's compiler said of it, on an M5 Pro.
    if (source.find("threadgroup alignas") != std::string::npos) {
        *err = error("error: 'alignas' attribute cannot be applied to types");
        return nullptr;
    }
    size_t at = text.rfind("kernel void ");
    std::string name = text.substr(at + 12, text.find('(', at) - at - 12);
    const char *refused = getenv("DOVY_METAL_REFUSE");
    if (refused && (std::string(" ") + refused + " ").find(" " + name + " ") != std::string::npos) {
        *err = error("refused");
        return nullptr;
    }
    // Which place a kernel's one `uint3` is: by its attribute.
    int lone = 2;
    for (size_t i = at, end = text.find('{', at); (i = text.find("uint3 ", i)) < end; i += 6) {
        std::string param = text.substr(i, std::min(text.find_first_of(",)", i), end) - i);
        if (param.find("[[thread_position_in_grid]]") != std::string::npos) lone = 0;
        if (param.find("[[thread_position_in_threadgroup]]") != std::string::npos) lone = 1;
    }
    {
        std::ofstream f(base + ".cpp");
        f << text << "\n#define DOVY_LONE " << lone << R"(
#include <type_traits>
#include <utility>
template <typename A> constexpr bool dovy_bound = std::is_reference_v<A> || std::is_pointer_v<A>;
// The arguments after the buffers: where the thread is, in the order the
// writer of kernels has them; a source of its own that has fewer has only
// its block, then its lane in the SIMD group and how many there are (one,
// as the group runs as one thread), or only the thread. Its one `uint3` is
// what its attribute names (`DOVY_LONE`): the thread in the grid, the
// thread in its block, or the block.
template <typename T> T dovy_arg(void **args, const uint3 *place, size_t i, size_t n, size_t all) {
    if constexpr (std::is_reference_v<T>) return *(std::remove_reference_t<T> *)args[i];
    else if constexpr (std::is_pointer_v<T>) return (T)args[i];
    else if constexpr (std::is_same_v<T, uint>) return i == n ? place[0].x : uint(i - n - 1);
    else return all - n == 5 ? place[i - n] : place[DOVY_LONE];
}
template <typename... A, size_t... I> void dovy_call(void (*f)(A...), void **args, const uint3 *place, std::index_sequence<I...>) {
    constexpr size_t n = (size_t(dovy_bound<A>) + ...);
    f(dovy_arg<A>(args, place, I, n, sizeof...(A))...);
}
template <typename... A> void dovy_call(void (*f)(A...), void **args, const uint3 *place) {
    dovy_call(f, args, place, std::index_sequence_for<A...>());
}
template <typename... A> constexpr int dovy_count(void (*)(A...)) { return (int(dovy_bound<A>) + ...); }
extern "C" void dovy_entry(void **args, const uint *place, void (*barrier)()) {
    metal::dovy_barrier = barrier;
    dovy_call()" << name << R"(, args, (const uint3 *)place);
}
extern "C" int dovy_buffers = dovy_count()" << name << R"();
)";
    }
    std::string cmd = "clang++ -std=c++17 -O2 -ffp-contract=off -shared -fPIC -w -DDOVY_METAL_RUN -I '" +
        std::string(headers ? headers : ".") + "' '" + base + ".cpp' -o '" + base + ".so' 2> '" + base + ".err'";
    int status = system(cmd.c_str());
    std::ifstream said(base + ".err");
    std::string why((std::istreambuf_iterator<char>(said)), {});
    void *lib = status == 0 ? dlopen((base + ".so").c_str(), RTLD_NOW | RTLD_LOCAL) : nullptr;
    for (const char *end : {".cpp", ".so", ".err"}) unlink((base + end).c_str());
    if (!lib) {
        *err = error(why);
        return nullptr;
    }
    auto *o = make("MTLLibrary");
    o->text = name;
    o->entry = (Entry)dlsym(lib, "dovy_entry");
    const std::string word = "[[buffer(";
    for (size_t i = at, end = text.find('{', at); (i = text.find(word, i)) < end; i += word.size())
        o->buffers.push_back(std::stoul(text.substr(i + word.size())));
    if (o->buffers.size() != size_t(*(int *)dlsym(lib, "dovy_buffers"))) wrong("a buffer of `" + name + "` has no index");
    o->syncs = text.find("threadgroup_barrier(mem_flags::mem_threadgroup);", at) != std::string::npos;
    o->grouped = text.find("simdgroup_multiply", at) != std::string::npos || text.find("simd_sum(", at) != std::string::npos;
    return o;
}

// The threads of a block, as contexts.
struct Fiber {
    ucontext_t context;
    std::vector<char> stack = std::vector<char>(256 * 1024);
    bool done = false;
};
std::vector<std::unique_ptr<Fiber>> fibers;
size_t current = 0;
ucontext_t back;
std::function<void(size_t)> body;

void hand_over() { swapcontext(&fibers[current]->context, &back); }
void fiber_main() {
    body(current);
    fibers[current]->done = true;
    swapcontext(&fibers[current]->context, &back);
}

void run(Object *p, std::vector<void *> args, uint32_t blocks, uint32_t size) {
    auto place = [=](uint32_t b, uint32_t t, uint32_t *out) {
        uint32_t v[15] = {b * size + t, 0, 0, t, 0, 0, b, 0, 0, size, 1, 1, blocks, 1, 1};
        memcpy(out, v, sizeof v);
    };
    if (p->grouped) size = 1;
    for (uint32_t b = 0; b < blocks; b++) {
        if (!p->syncs) {
            for (uint32_t t = 0; t < size; t++) {
                uint32_t at[15];
                place(b, t, at);
                p->entry(args.data(), at, nullptr);
            }
            continue;
        }
        body = [&](size_t t) {
            uint32_t at[15];
            place(b, uint32_t(t), at);
            p->entry(args.data(), at, hand_over);
        };
        while (fibers.size() < size) fibers.push_back(std::make_unique<Fiber>());
        for (uint32_t t = 0; t < size; t++) {
            Fiber &f = *fibers[t];
            f.done = false;
            getcontext(&f.context);
            f.context.uc_stack.ss_sp = f.stack.data();
            f.context.uc_stack.ss_size = f.stack.size();
            f.context.uc_link = nullptr;
            makecontext(&f.context, fiber_main, 0);
        }
        for (bool left = true; left;) {
            left = false;
            for (current = 0; current < size; current++) {
                if (fibers[current]->done) continue;
                swapcontext(&back, &fibers[current]->context);
                left = left || !fibers[current]->done;
            }
        }
    }
}

// `out = alpha a @ b + beta out` for each matrix of the three.
void multiply(const Object &p, const Object &a, const Object &b, const Object &out) {
    auto at = [](const Object &x, uint64_t i, uint64_t r, uint64_t c) {
        return (float *)((char *)x.memory->words.data() + x.sizes[5] + i * x.sizes[4] + r * x.sizes[3]) + c;
    };
    auto [aT, bT, m, n, k, none] = p.sizes;
    for (uint64_t i = 0; i < out.sizes[2]; i++)
        for (uint64_t r = 0; r < m; r++)
            for (uint64_t c = 0; c < n; c++) {
                float sum = 0;
                for (uint64_t j = 0; j < k; j++) sum += (aT ? *at(a, i, j, r) : *at(a, i, r, j)) * (bT ? *at(b, i, c, j) : *at(b, i, j, c));
                float *to = at(out, i, r, c);
                *to = float(p.alpha) * sum + (p.beta == 0 ? 0 : float(p.beta) * *to);
            }
}

void release(Object *o) {
    if (--o->count > 0) return;
    if (o->count < 0) wrong("a " + o->kind + " is released twice");
    if (o->kind == "MTLBuffer" || o->kind == "MPSMatrix") o->memory = nullptr;
}

} // namespace

extern "C" {

void *sel_registerName(const char *name) { return (void *)strdup(name); }
void *objc_getClass(const char *name) {
    const char *refused = getenv("DOVY_METAL_REFUSE");
    if (!strncmp(name, "MPS", 3) && refused && (std::string(" ") + refused + " ").find(" MPS ") != std::string::npos) return nullptr;
    return make((std::string("class ") + name).c_str());
}
void *objc_autoreleasePoolPush() { return (void *)(intptr_t)(++pools); }
void objc_autoreleasePoolPop(void *p) {
    if ((intptr_t)p != pools--) wrong("the autorelease pools are not nested");
}
void *MTLCreateSystemDefaultDevice() { return make("MTLDevice"); }

// Held through each message.
static std::mutex calls;

// A `double` comes back in a register of its own (on x86-64).
struct Answer {
    void *value;
    double number;
    Answer(void *v = nullptr, double n = 0) : value(v), number(n) {}
};

static void *answer(void *self, const char *sel, void *a, void *b, void *c, void *d, void *e, void *f, double x, double y) {
    auto *o = (Object *)self;
    if (!o) return nullptr;
    std::string s = sel;
    const std::string &k = o->kind;
    if (s == "retain") return o->count++, o;
    if (s == "release") return release(o), nullptr;
    if (o->count <= 0) wrong("`" + s + "` sent to a released " + k);
    if (k == "class NSString" && s == "stringWithUTF8String:") {
        auto *n = make("NSString");
        n->text = (const char *)a;
        return n;
    }
    if (k == "NSString" && s == "UTF8String") return (void *)o->text.c_str();
    if (k == "NSError" && s == "localizedDescription") {
        auto *n = make("NSString");
        n->text = o->text;
        return n;
    }
    if (k == "class MTLCompileOptions" && s == "alloc") return make("MTLCompileOptions");
    if (k == "MTLCompileOptions") {
        if (s == "init") return o;
        if (s == "setFastMathEnabled:") return ((uintptr_t)a & 0xff) ? (wrong("fast mathematics is on"), nullptr) : nullptr;
    }
    if (k == "class MPSMatrixDescriptor" && s == "matrixDescriptorWithRows:columns:matrices:rowBytes:matrixBytes:dataType:") {
        auto *n = make("MPSMatrixDescriptor");
        uint64_t given[] = {(uint64_t)a, (uint64_t)b, (uint64_t)c, (uint64_t)d, (uint64_t)e, 0};
        memcpy(n->sizes, given, sizeof given);
        if (!given[0] || !given[1] || !given[2]) wrong("an empty matrix");
        if ((uint32_t)(uintptr_t)f != 0x10000020) wrong("a matrix that is not of `f32`");
        if (given[3] % 4 || given[3] < 4 * given[1]) wrong("a matrix's `rowBytes` does not hold a row");
        if (given[4] % given[3] || given[4] < given[0] * given[3]) wrong("a matrix's `matrixBytes` is not whole rows, or too few");
        return n;
    }
    if (k == "class MPSMatrix" && s == "alloc") return make("MPSMatrix");
    if (k == "MPSMatrix" && s == "initWithBuffer:offset:descriptor:") {
        auto *m = (Object *)a, *shape = (Object *)c;
        if (!m || m->kind != "MTLBuffer" || m->count <= 0) wrong("a matrix is given no buffer");
        memcpy(o->sizes, shape->sizes, sizeof o->sizes);
        o->sizes[5] = (uint64_t)b;
        o->memory = m->memory;
        const uint64_t *z = o->sizes;
        if (z[5] % 4) wrong("a matrix's offset is not a multiple of 4");
        if (z[5] + (z[2] - 1) * z[4] + z[0] * z[3] > m->length) wrong("a matrix ends past its buffer");
        return o;
    }
    if (k == "class MPSMatrixMultiplication" && s == "alloc") return make("MPSMatrixMultiplication");
    if (k == "MPSMatrixMultiplication") {
        if (s == "initWithDevice:transposeLeft:transposeRight:resultRows:resultColumns:interiorColumns:alpha:beta:") {
            if (!a || ((Object *)a)->kind != "MTLDevice") wrong("a product is given no device");
            uint64_t given[] = {(uintptr_t)b & 0xff, (uintptr_t)c & 0xff, (uint64_t)d, (uint64_t)e, (uint64_t)f, 0};
            memcpy(o->sizes, given, sizeof given);
            o->alpha = x, o->beta = y;
            return o;
        }
        if (s == "encodeToCommandBuffer:leftMatrix:rightMatrix:resultMatrix:") {
            auto *q = (Object *)a, *left = (Object *)b, *right = (Object *)c, *out = (Object *)d;
            if (!q || q->kind != "MTLCommandBuffer" || q->status) wrong("a product is encoded to no open command buffer");
            if (q->encoding) wrong("a product is encoded while an encoder is open");
            auto [aT, bT, m, n, inner, none] = o->sizes;
            auto is = [](Object *z, uint64_t rows, uint64_t cols) { return z->sizes[0] == rows && z->sizes[1] == cols; };
            if (!is(left, aT ? inner : m, aT ? m : inner) || !is(right, bT ? n : inner, bT ? inner : n) || !is(out, m, n))
                wrong("a product's matrices are not of its sizes");
            if (left->sizes[2] != out->sizes[2] || right->sizes[2] != out->sizes[2]) wrong("a product's matrices are not as many");
            if (getenv("DOVY_METAL_LOG"))
                fprintf(stderr, "stand-in Metal: MPS of %lu times %lu x %lu x %lu\n", (unsigned long)out->sizes[2], (unsigned long)m,
                        (unsigned long)inner, (unsigned long)n);
            q->launches.push_back([p = *o, l = *left, r = *right, w = *out] { multiply(p, l, r, w); });
            return nullptr;
        }
    }
    if (k == "MTLDevice") {
        // Of no GPU family whose cores have matrix hardware.
        if (s == "supportsFamily:") return nullptr;
        if (s == "name") {
            auto *n = make("NSString");
            n->text = "Metal stand-in";
            return n;
        }
        // What a Mac with 1.3 GB would advise one program to keep.
        if (s == "recommendedMaxWorkingSetSize") return (void *)(size_t)(1ull << 30);
        if (s == "newCommandQueue") return make("MTLCommandQueue");
        if (s == "newBufferWithLength:options:") {
            if (b) wrong("a buffer is not shared");
            auto *n = make("MTLBuffer");
            n->memory = std::make_shared<Memory>((size_t)a);
            n->length = (size_t)a;
            return n;
        }
        if (s == "newLibraryWithSource:options:error:") return library(((Object *)a)->text, (void **)c);
        if (s == "newComputePipelineStateWithFunction:error:") {
            auto *n = make("MTLComputePipelineState");
            auto *f = (Object *)a;
            if (!f) return *(void **)b = error("no function"), nullptr;
            n->text = f->text, n->entry = f->entry, n->syncs = f->syncs, n->buffers = f->buffers, n->grouped = f->grouped;
            return n;
        }
    }
    if (k == "MTLLibrary" && s == "newFunctionWithName:") {
        if (((Object *)a)->text != o->text) return nullptr;
        auto *n = make("MTLFunction");
        n->text = o->text, n->entry = o->entry, n->syncs = o->syncs, n->buffers = o->buffers, n->grouped = o->grouped;
        return n;
    }
    if (k == "MTLComputePipelineState" && s == "maxTotalThreadsPerThreadgroup") return (void *)1024;
    if (k == "MTLComputePipelineState" && s == "threadExecutionWidth") return (void *)32;
    if (k == "MTLBuffer" && s == "contents") return o->memory->words.data();
    if (k == "MTLCommandQueue" && s == "commandBuffer") {
        auto *n = make("MTLCommandBuffer");
        n->count = 0; // autoreleased: the program retains it
        n->count++;
        return n;
    }
    if (k == "MTLCommandBuffer") {
        if (s == "computeCommandEncoder") {
            auto *n = make("MTLComputeCommandEncoder");
            n->commands = o;
            if (o->encoding) wrong("an encoder is made while another is open");
            o->encoding = true;
            return n;
        }
        if (s == "commit") {
            if (o->encoding) wrong("a command buffer is committed with its encoder open");
            o->status = 2;
            committed.push_back(o);
            // With DOVY_METAL_EAGER, a GPU that is done at once.
            if (!getenv("DOVY_METAL_EAGER") || !*getenv("DOVY_METAL_EAGER")) return nullptr;
        }
        if (s == "commit" || s == "waitUntilCompleted") {
            if (o->status < 2) wrong("a command buffer is waited for before `commit`");
            for (auto *q : committed) {
                q->began = now();
                for (auto &l : q->launches) l();
                q->over = now();
                q->launches.clear();
                q->status = 4;
                if (q == o) break;
            }
            std::vector<Object *> left;
            for (auto *q : committed)
                if (q->status != 4) left.push_back(q);
            committed = left;
            return nullptr;
        }
        if (s == "status") return (void *)o->status;
        if (s == "error") return nullptr;
    }
    if (k == "MTLComputeCommandEncoder") {
        if (o->ended) wrong("`" + s + "` sent to an encoder that ended");
        if (s == "endEncoding") return o->ended = true, o->commands->encoding = false, nullptr;
        if (s == "setComputePipelineState:") return o->pipeline = (Object *)a, nullptr;
        if (s == "setBuffer:offset:atIndex:") {
            auto *m = (Object *)a;
            if (!m || m->kind != "MTLBuffer" || m->count <= 0) wrong("`setBuffer` is given no buffer");
            if ((size_t)b % 4 != 0) wrong("a buffer's offset is not a multiple of 4");
            if ((uint64_t)c > 30) wrong("argument index past 30");
            o->bound[(uint64_t)c] = {m->memory, (size_t)b};
            return nullptr;
        }
        if (s == "setBytes:length:atIndex:") {
            if ((size_t)b > 4096) wrong("`setBytes` is given more than 4 KB");
            if ((uint64_t)c > 30) wrong("argument index past 30");
            auto m = std::make_shared<Memory>((size_t)b);
            memcpy(m->words.data(), a, (size_t)b);
            o->bound[(uint64_t)c] = {m, 0};
            return nullptr;
        }
        if (s == "dispatchThreadgroups:threadsPerThreadgroup:") {
            auto *p = o->pipeline;
            if (!p) wrong("a launch without a pipeline");
            const auto *blocks = (const uint64_t *)a, *size = (const uint64_t *)b;
            if (blocks[1] != 1 || blocks[2] != 1 || size[1] != 1 || size[2] != 1 || !blocks[0] || !size[0] || size[0] > 1024)
                wrong("a launch of wrong sizes");
            std::vector<std::shared_ptr<Memory>> held;
            std::vector<void *> args;
            for (uint64_t i : p->buffers) {
                auto it = o->bound.find(i);
                if (it == o->bound.end()) wrong("argument " + std::to_string(i) + " of `" + p->text + "` is not set");
                held.push_back(it->second.first);
                args.push_back((char *)it->second.first->words.data() + it->second.second);
            }
            uint32_t n = uint32_t(blocks[0]), t = uint32_t(size[0]);
            if (getenv("DOVY_METAL_LOG")) fprintf(stderr, "stand-in Metal: %s over %u blocks of %u\n", p->text.c_str(), n, t);
            o->commands->launches.push_back([p, held, args, n, t] { run(p, args, n, t); });
            return nullptr;
        }
    }
    wrong("`" + s + "` sent to a " + k);
}

Answer objc_msgSend(void *self, const char *sel, void *a, void *b, void *c, void *d, void *e, void *f, double x, double y) {
    std::lock_guard<std::mutex> held(calls);
    auto *o = (Object *)self;
    if (o && o->kind == "MTLCommandBuffer" && (!strcmp(sel, "GPUStartTime") || !strcmp(sel, "GPUEndTime"))) {
        if (o->count <= 0 || o->status != 4) wrong("a command buffer is asked for its times before it is done");
        return Answer(nullptr, strcmp(sel, "GPUEndTime") ? o->began : o->over);
    }
    return Answer(answer(self, sel, a, b, c, d, e, f, x, y));
}
}
