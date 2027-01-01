// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// A stand-in for the parts of libandroid and liblog the shell calls, so the
// shell's JNI path runs on a Linux host in a real JVM (host-check.sh): a
// "surface" is any Java object, its window a counted buffer, and each frame
// posted is counted and its first pixel row's checksum kept.

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    int32_t width, height, stride, format;
    void *bits;
    uint32_t reserved[6];
} ANativeWindow_Buffer;

typedef struct {
    int refs;
    int width, height;
    uint8_t *pixels;
} Window;

static Window window;
static int posted, released, acquired, geometry_w, geometry_h;
static uint64_t checksum;

static void report(void) {
    const char *path = getenv("FAKE_ANDROID_REPORT");
    if (!path) return;
    FILE *f = fopen(path, "w");
    if (!f) return;
    fprintf(f, "posted %d\nacquired %d\nreleased %d\nrefs %d\ngeometry %dx%d\nchecksum %llu\n", posted, acquired,
            released, window.refs, geometry_w, geometry_h, (unsigned long long)checksum);
    fclose(f);
}

void *ANativeWindow_fromSurface(void *env, void *surface) {
    (void)env;
    if (!surface) return NULL;
    window.refs++;
    acquired++;
    report();
    return &window;
}

void ANativeWindow_release(void *w) {
    if (w == &window) {
        window.refs--;
        released++;
        report();
    }
}

int32_t ANativeWindow_setBuffersGeometry(void *w, int32_t width, int32_t height, int32_t format) {
    (void)w;
    (void)format;
    free(window.pixels);
    window.width = width;
    window.height = height;
    window.pixels = calloc((size_t)width * height, 4);
    geometry_w = width;
    geometry_h = height;
    return 0;
}

int32_t ANativeWindow_lock(void *w, ANativeWindow_Buffer *out, void *dirty) {
    (void)w;
    (void)dirty;
    if (!window.pixels) return -1;
    memset(out, 0, sizeof *out);
    out->width = window.width;
    out->height = window.height;
    out->stride = window.width;
    out->format = 1;
    out->bits = window.pixels;
    return 0;
}

int32_t ANativeWindow_unlockAndPost(void *w) {
    (void)w;
    posted++;
    checksum = 0;
    for (int i = 0; i < window.width * window.height * 4; i++) checksum = checksum * 31 + window.pixels[i];
    report();
    return 0;
}

int __android_log_write(int prio, const char *tag, const char *text) {
    fprintf(stderr, "log %d %s: %s\n", prio, tag, text);
    return 1;
}
