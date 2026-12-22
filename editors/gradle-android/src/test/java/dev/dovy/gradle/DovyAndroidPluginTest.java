// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.gradle;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

import org.gradle.testkit.runner.BuildResult;
import org.gradle.testkit.runner.GradleRunner;
import org.gradle.testkit.runner.TaskOutcome;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/**
 * The plugin in a real Gradle build, offline: a stand-in {@code android}
 * extension with the Android plugin's source-set DSL, a fake {@code dovy}
 * that writes the library where dovy does, and a fake NDK clang that notes
 * its arguments.
 */
public class DovyAndroidPluginTest {
    @Rule
    public TemporaryFolder dir = new TemporaryFolder();

    private static void write(Path p, String text) throws IOException {
        Files.createDirectories(p.getParent());
        Files.writeString(p, text);
    }

    private static void script(Path p, String text) throws IOException {
        write(p, "#!/bin/sh\n" + text);
        p.toFile().setExecutable(true);
    }

    private Path project(String dovyBlock) throws IOException {
        Path root = dir.getRoot().toPath();
        write(root.resolve("settings.gradle"), "rootProject.name = 'app'\n");
        write(root.resolve("build.gradle"), """
                plugins { id 'dev.dovy.android' }
                class DirSet { List dirs = []; void srcDir(Object d) { dirs << d } }
                class SourceSet { DirSet jniLibs = new DirSet(); DirSet java = new DirSet(); DirSet kotlin = new DirSet() }
                class Sets { SourceSet main = new SourceSet(); SourceSet getByName(String n) { main } }
                class Android { Sets sourceSets = new Sets(); File ndkDirectory }
                extensions.add('android', new Android(ndkDirectory: file('ndk')))
                tasks.register('preBuild')
                %s
                tasks.register('sets') {
                    dependsOn 'preBuild'
                    doLast {
                        def main = android.sourceSets.getByName('main')
                        println "jniLibs " + main.jniLibs.dirs.collect { project.relativePath(it) }
                        println "java " + main.java.dirs.collect { project.relativePath(it) }
                        println "kotlin " + main.kotlin.dirs.collect { project.relativePath(it) }
                    }
                }
                """.formatted(dovyBlock));
        write(root.resolve("dovy/dovy.toml"), "[package]\nname = \"hello-app\"\n\n[lib]\ntype = \"c\"\n");
        // dovy build --target T [--release]: the library where dovy puts it.
        script(root.resolve("fake-dovy"), """
                profile=dev
                [ "$4" = "--release" ] && profile=release
                mkdir -p target/$3/$profile
                echo "$3 $profile" > target/$3/$profile/libhello_app.so
                mkdir -p target/$3/$profile/include
                printf '#include <stdint.h>\nint64_t hello_app_add(int64_t a, int64_t b);\nvoid dovy_android_main(void);\n' > target/$3/$profile/include/hello_app.h
                echo "$@ in $(pwd) ndk=$DOVY_ANDROID_NDK" >> ../dovy-calls.txt
                """);
        script(root.resolve("ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/clang"), """
                while [ $# -gt 0 ]; do
                    case "$1" in
                        --target=*|-l*) echo "$1" >> "$(dirname "$0")/../../../../../../clang-calls.txt" ;;
                        -o) shift; echo glue > "$1" ;;
                    esac
                    shift
                done
                """);
        return root;
    }

    private BuildResult run(Path root, String... args) {
        return GradleRunner.create().withProjectDir(root.toFile()).withPluginClasspath().withArguments(args).forwardOutput().build();
    }

    @Test
    public void buildsEveryAbiAndAddsThemToTheApp() throws IOException {
        Path root = project("dovy { project = file('dovy'); dovy = file('fake-dovy').absolutePath }");
        BuildResult r = run(root, "sets");
        assertEquals(TaskOutcome.SUCCESS, r.task(":dovyBuildArm64V8a").getOutcome());
        assertEquals(TaskOutcome.SUCCESS, r.task(":dovyBuildX8664").getOutcome());
        assertEquals(TaskOutcome.SUCCESS, r.task(":dovyShell").getOutcome());
        Path libs = root.resolve("build/dovy/jniLibs");
        assertEquals("android-arm64 dev", Files.readString(libs.resolve("arm64-v8a/libhello_app.so")).trim());
        assertEquals("android-x64 dev", Files.readString(libs.resolve("x86_64/libhello_app.so")).trim());
        assertTrue(Files.isRegularFile(libs.resolve("arm64-v8a/libdovyjni.so")));
        assertTrue(Files.isRegularFile(libs.resolve("x86_64/libdovyjni.so")));
        // The Kotlin interface and its glue, linked to the library.
        assertTrue(Files.isRegularFile(libs.resolve("arm64-v8a/libhello_app_kt.so")));
        assertTrue(Files.isRegularFile(libs.resolve("x86_64/libhello_app_kt.so")));
        String kt = Files.readString(root.resolve("build/dovy/kotlin/dovy/hello_app/HelloApp.kt"));
        assertTrue(kt, kt.contains("@JvmStatic external fun add(a: Long, b: Long): Long"));
        assertTrue(kt, !kt.contains("dovy_android_main"));
        String clang = Files.readString(root.resolve("clang-calls.txt"));
        assertTrue(clang, clang.contains("--target=aarch64-linux-android26"));
        assertTrue(clang, clang.contains("--target=x86_64-linux-android26"));
        assertTrue(clang, clang.contains("-lhello_app"));
        // The NDK of android.ndkDirectory reaches dovy.
        assertTrue(Files.readString(root.resolve("dovy-calls.txt")).contains("ndk=" + root.resolve("ndk").toRealPath()));
        // The shell's classes and glue, from the plugin's jar.
        for (String name : DovyShellTask.JAVA) {
            assertTrue(name, Files.isRegularFile(root.resolve("build/dovy/java/cc/dovy/ui/" + name)));
        }
        assertTrue(Files.readString(root.resolve("build/dovy/jni/dovyjni.c")).contains("Java_cc_dovy_ui_DovyNative_start"));
        assertTrue(r.getOutput(), r.getOutput().contains("jniLibs [build" + File.separator + "dovy" + File.separator + "jniLibs]"));
        assertTrue(r.getOutput(), r.getOutput().contains("java [build" + File.separator + "dovy" + File.separator + "java]"));
        assertTrue(r.getOutput(), r.getOutput().contains("kotlin [build" + File.separator + "dovy" + File.separator + "kotlin]"));
    }

    @Test
    public void releaseAndOneAbi() throws IOException {
        Path root = project("dovy { project = file('dovy'); dovy = file('fake-dovy').absolutePath; abis = ['x86_64']; release = true }");
        BuildResult r = run(root, "preBuild");
        assertEquals(null, r.task(":dovyBuildArm64V8a"));
        assertEquals("android-x64 release", Files.readString(root.resolve("build/dovy/jniLibs/x86_64/libhello_app.so")).trim());
        assertTrue(Files.readString(root.resolve("dovy-calls.txt")).contains("build --target android-x64 --release"));
        assertTrue(Files.isRegularFile(root.resolve("build/dovy/kotlin/dovy/hello_app/HelloApp.kt")));
    }

    @Test
    public void kotlinCanBeTurnedOff() throws IOException {
        Path root = project("dovy { project = file('dovy'); dovy = file('fake-dovy').absolutePath; kotlin = false }");
        BuildResult r = run(root, "preBuild");
        assertEquals(null, r.task(":dovyKotlin"));
        assertTrue(!Files.exists(root.resolve("build/dovy/jniLibs/x86_64/libhello_app_kt.so")));
    }

    @Test
    public void namesOfTasksAndLibraries() throws IOException {
        assertEquals("Arm64V8a", DovyAndroidPlugin.taskSuffix("arm64-v8a"));
        assertEquals("X8664", DovyAndroidPlugin.taskSuffix("x86_64"));
        Path pkg = dir.newFolder("p").toPath();
        write(pkg.resolve("dovy.toml"), "[package]\nname = \"my-app\"\n[dependencies]\nname = \"x\"\n");
        assertEquals("my_app", DovyBuildTask.packageName(pkg.toFile()));
    }
}
