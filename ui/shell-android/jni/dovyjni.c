// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The JNI glue of the Dovy-UI shell for Android: the native methods of
// cc.dovy.ui.DovyNative. A Dovy function that C calls runs on a thread of
// Dovy's while the calling thread waits, and a JNIEnv may only be used on
// its own thread, so every JNI call is made here, on the Java thread, and
// the shell's entry points (`dovy_shell_*`, src/jni.dovy) get plain
// numbers and pointers. The application's Dovy library is found with
// dlopen and its entry points with dlsym, so this library links nothing
// of it and serves any application. Built beside the application's
// library with the same NDK clang, as libdovyjni.so (apk.sh, the Gradle
// plugin; host-check.sh builds it for the host).

#include <dlfcn.h>
#include <jni.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#ifdef __ANDROID__
#include <android/native_window_jni.h>
#else
// The host check's stand-in libandroid (hostcheck/fakeandroid.c).
void *ANativeWindow_fromSurface(JNIEnv *env, jobject surface);
#endif

typedef int32_t (*StartFn)(uint8_t *, int32_t, int32_t);
typedef void (*SurfaceFn)(void *, int32_t, int32_t);
typedef void (*VoidFn)(void);
typedef void (*SizeFn)(int32_t, int32_t, float, float);
typedef void (*InsetsFn)(int32_t, int32_t, int32_t, int32_t, int32_t, int32_t, int32_t, int32_t, int32_t);
typedef void (*TouchFn)(int32_t, int32_t, int32_t, int64_t);
typedef uint8_t (*KeyFn)(int32_t, int32_t, int32_t, uint8_t);
typedef int32_t (*BeatFn)(int64_t);
typedef void (*IntFn)(int32_t);
typedef uint8_t (*ImeFn)(int32_t, int32_t, int32_t, int32_t);
typedef int32_t (*CountFn)(void);
typedef void (*FlagFn)(uint8_t);
typedef uint8_t (*ActionFn)(int32_t, int32_t, int32_t);
typedef uint8_t (*IdleFn)(int32_t);

static struct {
    StartFn start;
    VoidFn main;
    SurfaceFn surface;
    VoidFn surfaceLost;
    SizeFn size;
    InsetsFn insets;
    TouchFn touch;
    KeyFn key;
    BeatFn beat;
    VoidFn pause;
    VoidFn resume;
    IntFn trim;
    ImeFn ime;
    CountFn textState;
    FlagFn accessibility;
    CountFn a11yNodes;
    ActionFn a11yAction;
    IdleFn idle;
} shell;

static int ready;

static void *find(void *lib, const char *name, int *missing) {
    void *p = dlsym(lib, name);
    if (!p) {
        fprintf(stderr, "dovy: %s is not in the application's library\n", name);
        *missing = 1;
    }
    return p;
}

#define FIND(field, name, type) shell.field = (type)find(lib, name, &missing)

// The application's library: by its name, loaded already by
// System.loadLibrary, else by its path.
static int bind(const char *name, const char *path) {
    void *lib = dlopen(name, RTLD_NOW | RTLD_NOLOAD);
    if (!lib) lib = dlopen(path, RTLD_NOW);
    if (!lib) {
        fprintf(stderr, "dovy: cannot open %s: %s\n", path, dlerror());
        return 0;
    }
    int missing = 0;
    FIND(start, "dovy_shell_start", StartFn);
    FIND(main, "dovy_android_main", VoidFn);
    FIND(surface, "dovy_shell_surface", SurfaceFn);
    FIND(surfaceLost, "dovy_shell_surfaceLost", VoidFn);
    FIND(size, "dovy_shell_size", SizeFn);
    FIND(insets, "dovy_shell_insets", InsetsFn);
    FIND(touch, "dovy_shell_touch", TouchFn);
    FIND(key, "dovy_shell_key", KeyFn);
    FIND(beat, "dovy_shell_beat", BeatFn);
    FIND(pause, "dovy_shell_pause", VoidFn);
    FIND(resume, "dovy_shell_resume", VoidFn);
    FIND(trim, "dovy_shell_trim", IntFn);
    FIND(ime, "dovy_shell_ime", ImeFn);
    FIND(textState, "dovy_shell_textState", CountFn);
    FIND(accessibility, "dovy_shell_accessibility", FlagFn);
    FIND(a11yNodes, "dovy_shell_a11yNodes", CountFn);
    FIND(a11yAction, "dovy_shell_a11yAction", ActionFn);
    FIND(idle, "dovy_shell_idle", IdleFn);
    return !missing;
}

// start(ByteBuffer buffer, int size, int textLength, String library, String path):
// the log pipe's reading end, -1 when there is none, -2 when the
// application's library cannot be used.
JNIEXPORT jint JNICALL Java_cc_dovy_ui_DovyNative_start(JNIEnv *env, jclass cls, jobject buffer, jint size, jint length,
                                                        jstring library, jstring path) {
    (void)cls;
    if (!ready) {
        const char *n = (*env)->GetStringUTFChars(env, library, NULL);
        const char *p = (*env)->GetStringUTFChars(env, path, NULL);
        char soname[256];
        snprintf(soname, sizeof soname, "lib%s.so", n);
        ready = bind(soname, p);
        (*env)->ReleaseStringUTFChars(env, library, n);
        (*env)->ReleaseStringUTFChars(env, path, p);
        if (!ready) return -2;
    }
    uint8_t *at = (*env)->GetDirectBufferAddress(env, buffer);
    if (!at) return -2;
    return shell.start(at, size, length);
}

// The application's dovy_android_main, on the thread the Java side made
// for it: it never returns.
JNIEXPORT void JNICALL Java_cc_dovy_ui_DovyNative_appMain(JNIEnv *env, jclass cls) {
    (void)env;
    (void)cls;
    if (ready) shell.main();
}

JNIEXPORT void JNICALL Java_cc_dovy_ui_DovyNative_surface(JNIEnv *env, jclass cls, jobject surface, jint w, jint h) {
    (void)cls;
    if (!ready || !surface) return;
    // A reference of the window's own, which the shell releases.
    void *window = ANativeWindow_fromSurface(env, surface);
    if (window) shell.surface(window, w, h);
}

JNIEXPORT void JNICALL Java_cc_dovy_ui_DovyNative_surfaceLost(JNIEnv *env, jclass cls) {
    (void)env;
    (void)cls;
    if (ready) shell.surfaceLost();
}

JNIEXPORT void JNICALL Java_cc_dovy_ui_DovyNative_size(JNIEnv *env, jclass cls, jint w, jint h, jfloat density,
                                                       jfloat fontScale) {
    (void)env;
    (void)cls;
    if (ready) shell.size(w, h, density, fontScale);
}

JNIEXPORT void JNICALL Java_cc_dovy_ui_DovyNative_insets(JNIEnv *env, jclass cls, jint bt, jint br, jint bb, jint bl,
                                                         jint ct, jint cr, jint cb, jint cl, jint ime) {
    (void)env;
    (void)cls;
    if (ready) shell.insets(bt, br, bb, bl, ct, cr, cb, cl, ime);
}

JNIEXPORT void JNICALL Java_cc_dovy_ui_DovyNative_touch(JNIEnv *env, jclass cls, jint action, jint id, jint count,
                                                        jlong time) {
    (void)env;
    (void)cls;
    if (ready) shell.touch(action, id, count, time);
}

JNIEXPORT jboolean JNICALL Java_cc_dovy_ui_DovyNative_key(JNIEnv *env, jclass cls, jint code, jint meta, jint unicode,
                                                          jboolean down) {
    (void)env;
    (void)cls;
    return ready && shell.key(code, meta, unicode, down) ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jint JNICALL Java_cc_dovy_ui_DovyNative_beat(JNIEnv *env, jclass cls, jlong nanos) {
    (void)env;
    (void)cls;
    return ready ? shell.beat(nanos) : 0;
}

JNIEXPORT jboolean JNICALL Java_cc_dovy_ui_DovyNative_idle(JNIEnv *env, jclass cls, jint limitMs) {
    (void)env;
    (void)cls;
    return ready && shell.idle(limitMs) ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT void JNICALL Java_cc_dovy_ui_DovyNative_pause(JNIEnv *env, jclass cls) {
    (void)env;
    (void)cls;
    if (ready) shell.pause();
}

JNIEXPORT void JNICALL Java_cc_dovy_ui_DovyNative_resume(JNIEnv *env, jclass cls) {
    (void)env;
    (void)cls;
    if (ready) shell.resume();
}

JNIEXPORT void JNICALL Java_cc_dovy_ui_DovyNative_trim(JNIEnv *env, jclass cls, jint level) {
    (void)env;
    (void)cls;
    if (ready) shell.trim(level);
}

JNIEXPORT jboolean JNICALL Java_cc_dovy_ui_DovyNative_ime(JNIEnv *env, jclass cls, jint op, jint a, jint b,
                                                          jint length) {
    (void)env;
    (void)cls;
    return ready && shell.ime(op, a, b, length) ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jint JNICALL Java_cc_dovy_ui_DovyNative_textState(JNIEnv *env, jclass cls) {
    (void)env;
    (void)cls;
    return ready ? shell.textState() : 0;
}

JNIEXPORT void JNICALL Java_cc_dovy_ui_DovyNative_accessibility(JNIEnv *env, jclass cls, jboolean on) {
    (void)env;
    (void)cls;
    if (ready) shell.accessibility(on);
}

JNIEXPORT jint JNICALL Java_cc_dovy_ui_DovyNative_a11yNodes(JNIEnv *env, jclass cls) {
    (void)env;
    (void)cls;
    return ready ? shell.a11yNodes() : 0;
}

JNIEXPORT jboolean JNICALL Java_cc_dovy_ui_DovyNative_a11yAction(JNIEnv *env, jclass cls, jint id, jint action,
                                                                 jint length) {
    (void)env;
    (void)cls;
    return ready && shell.a11yAction(id, action, length) ? JNI_TRUE : JNI_FALSE;
}
