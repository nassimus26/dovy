// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.gradle;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

import javax.inject.Inject;

import org.gradle.api.DefaultTask;
import org.gradle.api.GradleException;
import org.gradle.api.file.DirectoryProperty;
import org.gradle.api.file.RegularFileProperty;
import org.gradle.api.provider.Property;
import org.gradle.api.tasks.Input;
import org.gradle.api.tasks.InputFile;
import org.gradle.api.tasks.Internal;
import org.gradle.api.tasks.Optional;
import org.gradle.api.tasks.OutputDirectory;
import org.gradle.api.tasks.TaskAction;
import org.gradle.process.ExecOperations;

/**
 * {@code dovy build --target <target>} in the Dovy package, then the library
 * and the shell's JNI glue, built with the NDK's clang for the same ABI, into
 * {@code build/dovy/jniLibs/<abi>}. dovy decides whether the package needs
 * building again, so the task always runs it.
 */
public abstract class DovyBuildTask extends DefaultTask {
    /** The Android API level of the libraries, the same as dovy's (src/compiler-rs/dovy_cli/src/targets.rs). */
    static final int API = 26;

    @Input
    public abstract Property<String> getAbi();

    @Input
    public abstract Property<String> getTarget();

    @Internal
    public abstract DirectoryProperty getPackageDir();

    @Input
    public abstract Property<Boolean> getRelease();

    @Input
    public abstract Property<String> getDovy();

    @Input
    @Optional
    public abstract Property<String> getLibrary();

    @Internal
    public abstract DirectoryProperty getNdk();

    @InputFile
    public abstract RegularFileProperty getGlue();

    @OutputDirectory
    public abstract DirectoryProperty getOutputDir();

    @Input
    public abstract Property<Boolean> getKotlin();

    @Input
    @Optional
    public abstract Property<String> getKotlinPackage();

    /** The library's name: {@code library}, else the package's. */
    org.gradle.api.provider.Provider<String> libraryName() {
        return getLibrary().orElse(getPackageDir().map(d -> {
            try {
                return packageName(d.getAsFile());
            } catch (IOException e) {
                throw new GradleException("dovy: cannot read " + d + "/dovy.toml", e);
            }
        }));
    }

    /** The C header dovy writes beside the library. */
    org.gradle.api.provider.Provider<org.gradle.api.file.RegularFile> header() {
        return getPackageDir().zip(libraryName(), (d, name) -> d.file("target/" + getTarget().get() + "/"
                + (getRelease().get() ? "release" : "dev") + "/include/" + name + ".h"));
    }

    @Inject
    protected abstract ExecOperations getExec();

    public DovyBuildTask() {
        getOutputs().upToDateWhen(t -> false);
    }

    @TaskAction
    public void build() throws IOException {
        File pkg = getPackageDir().get().getAsFile();
        if (!new File(pkg, "dovy.toml").isFile()) {
            throw new GradleException("dovy: " + pkg + " has no dovy.toml (set dovy { project = file(\"…\") })");
        }
        File ndk = getNdk().isPresent() ? getNdk().get().getAsFile() : null;
        List<String> args = new ArrayList<>(List.of(getDovy().get(), "build", "--target", getTarget().get()));
        if (getRelease().get()) {
            args.add("--release");
        }
        getExec().exec(e -> {
            e.setWorkingDir(pkg);
            e.commandLine(args);
            if (ndk != null) {
                e.environment("DOVY_ANDROID_NDK", ndk.getAbsolutePath());
            }
        });
        String name = libraryName().get();
        Path built = pkg.toPath().resolve("target").resolve(getTarget().get())
                .resolve(getRelease().get() ? "release" : "dev").resolve("lib" + name + ".so");
        if (!Files.isRegularFile(built)) {
            throw new GradleException("dovy: dovy build made no " + built + ": is the package a [lib] type = \"c\"?");
        }
        Path out = getOutputDir().get().getAsFile().toPath();
        Files.createDirectories(out);
        Files.copy(built, out.resolve(built.getFileName()), StandardCopyOption.REPLACE_EXISTING);
        File clang = clang(ndk);
        String triple = (getAbi().get().equals("arm64-v8a") ? "aarch64" : "x86_64") + "-linux-android" + API;
        getExec().exec(e -> e.commandLine(clang.getAbsolutePath(), "--target=" + triple, "-shared", "-fPIC", "-O2",
                "-Wl,-z,max-page-size=16384", "-o", out.resolve("libdovyjni.so").toString(),
                getGlue().get().getAsFile().getAbsolutePath(), "-landroid", "-ldl", "-llog"));
        if (getKotlin().get()) {
            kotlinGlue(clang, triple, name, built.getParent().resolve("include/" + name + ".h"), out);
        }
    }

    /** The JNI glue of the Kotlin interface, linked to the library, as lib<name>_kt.so. */
    private void kotlinGlue(File clang, String triple, String name, Path header, Path out) throws IOException {
        if (!Files.isRegularFile(header)) {
            return;
        }
        String pkg = getKotlinPackage().getOrElse("dovy." + name);
        KotlinInterface.Parsed parsed = KotlinInterface.parse(Files.readString(header), name);
        if (parsed.functions().isEmpty()) {
            Files.deleteIfExists(out.resolve("lib" + KotlinInterface.glueLibrary(name) + ".so"));
            return;
        }
        Path c = getTemporaryDir().toPath().resolve(KotlinInterface.glueLibrary(name) + ".c");
        Files.writeString(c, KotlinInterface.glue(parsed, pkg, name, header.getFileName().toString()));
        getExec().exec(e -> e.commandLine(clang.getAbsolutePath(), "--target=" + triple, "-shared", "-fPIC", "-O2",
                "-Wl,-z,max-page-size=16384", "-I" + header.getParent(), "-o",
                out.resolve("lib" + KotlinInterface.glueLibrary(name) + ".so").toString(), c.toString(),
                "-L" + out, "-l" + name));
    }

    /** The package's name in its dovy.toml, which names its library. */
    static String packageName(File pkg) throws IOException {
        String text = Files.readString(pkg.toPath().resolve("dovy.toml"));
        boolean inPackage = false;
        for (String raw : text.split("\n")) {
            String line = raw.trim();
            if (line.startsWith("[")) {
                inPackage = line.equals("[package]");
                continue;
            }
            Matcher m = Pattern.compile("^name\\s*=\\s*\"([^\"]+)\"").matcher(line);
            if (inPackage && m.find()) {
                return m.group(1).replace('-', '_');
            }
        }
        throw new GradleException("dovy: " + pkg + "/dovy.toml names no package");
    }

    /** The NDK's clang: of {@code ndk}, else of the NDK dovy would find. */
    static File clang(File ndk) {
        File root = ndk != null ? ndk : findNdk();
        if (root == null) {
            throw new GradleException("dovy: no Android NDK: install one with the SDK Manager (NDK (Side by side)), or set DOVY_ANDROID_NDK or android.ndkVersion");
        }
        File prebuilt = new File(root, "toolchains/llvm/prebuilt");
        File[] hosts = prebuilt.listFiles(File::isDirectory);
        if (hosts != null) {
            for (File host : hosts) {
                File c = new File(host, System.getProperty("os.name").startsWith("Windows") ? "bin/clang.exe" : "bin/clang");
                if (c.isFile()) {
                    return c;
                }
            }
        }
        throw new GradleException("dovy: the NDK at " + root + " has no clang under toolchains/llvm/prebuilt");
    }

    /** The NDK the same way dovy looks for one (src/compiler-rs/dovy_cli/src/toolchain.rs). */
    static File findNdk() {
        for (String var : List.of("DOVY_ANDROID_NDK", "ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "ANDROID_NDK")) {
            String v = System.getenv(var);
            if (v != null && new File(v, "toolchains").isDirectory()) {
                return new File(v);
            }
        }
        List<File> sdks = new ArrayList<>();
        for (String var : List.of("ANDROID_HOME", "ANDROID_SDK_ROOT")) {
            String v = System.getenv(var);
            if (v != null) {
                sdks.add(new File(v));
            }
        }
        String home = System.getProperty("user.home");
        sdks.add(new File(home, "Android/Sdk"));
        sdks.add(new File(home, "Library/Android/sdk"));
        sdks.add(new File(home, ".dovy/toolchains/android-sdk"));
        for (File sdk : sdks) {
            File[] ndks = new File(sdk, "ndk").listFiles(File::isDirectory);
            if (ndks != null && ndks.length > 0) {
                return Arrays.stream(ndks).max(Comparator.comparing(DovyBuildTask::versionKey)).get();
            }
            if (new File(sdk, "ndk-bundle/toolchains").isDirectory()) {
                return new File(sdk, "ndk-bundle");
            }
        }
        File own = new File(home, ".dovy/toolchains/android-ndk");
        return new File(own, "toolchains").isDirectory() ? own : null;
    }

    /** 27.1.12297006 → a key that orders versions by their numbers. */
    static String versionKey(File dir) {
        StringBuilder b = new StringBuilder();
        for (String part : dir.getName().split("\\.")) {
            String digits = part.replaceAll("\\D", "");
            b.append(String.format("%012d", digits.isEmpty() ? 0 : Long.parseLong(digits.substring(0, Math.min(digits.length(), 12)))));
        }
        return b.toString();
    }
}
