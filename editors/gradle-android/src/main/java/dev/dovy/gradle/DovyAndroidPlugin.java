// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.gradle;

import java.io.File;
import java.lang.reflect.Method;
import java.util.List;
import java.util.Map;

import org.gradle.api.GradleException;
import org.gradle.api.Plugin;
import org.gradle.api.Project;
import org.gradle.api.file.Directory;
import org.gradle.api.provider.Provider;
import org.gradle.api.tasks.TaskProvider;

/**
 * {@code dev.dovy.android}: builds a Dovy package for each Android ABI and
 * build type of the app with {@code dovy build --target android-…} (debug as
 * a dev build, release and the other types with {@code --release}), puts each
 * library and the shell's JNI glue into
 * {@code build/dovy/<type>/jniLibs/<abi>}, that build type's source set, so
 * {@code assembleRelease} and {@code bundleRelease} package optimized code in
 * the APK or the App Bundle and sign it with the app's own signing config
 * (Play App Signing's upload key), writes the shell's
 * Java classes (cc.dovy.ui) into {@code build/dovy/java}, writes the Kotlin
 * interface of the package's {@code @Export} functions into
 * {@code build/dovy/kotlin} with its JNI glue beside each library, and adds
 * them to the module's main source set, so {@code ./gradlew assembleDebug} and Android
 * Studio's Run button build the Dovy code with the rest of the app.
 */
public class DovyAndroidPlugin implements Plugin<Project> {
    /** The Android ABIs and the Dovy targets they build. */
    static final Map<String, String> TARGETS = Map.of(
            "arm64-v8a", "android-arm64",
            "x86_64", "android-x64");

    @Override
    public void apply(Project project) {
        DovyAndroidExtension ext = project.getExtensions().create("dovy", DovyAndroidExtension.class);
        ext.getProject().convention(project.getLayout().getProjectDirectory().dir("src/main/dovy"));
        ext.getAbis().convention(List.of("arm64-v8a", "x86_64"));
        ext.getRelease().convention(false);
        ext.getBuildTypes().convention(List.of("debug", "release"));
        ext.getDovy().convention("dovy");
        ext.getKotlin().convention(true);
        Provider<Directory> out = project.getLayout().getBuildDirectory().dir("dovy");

        TaskProvider<DovyShellTask> shell = project.getTasks().register("dovyShell", DovyShellTask.class, t -> {
            t.setGroup("dovy");
            t.setDescription("Writes the Dovy-UI shell's Java classes and JNI glue into the build");
            t.getJavaDir().set(out.map(d -> d.dir("java")));
            t.getJniDir().set(out.map(d -> d.dir("jni")));
        });
        TaskProvider<?> all = project.getTasks().register("dovyBuild", t -> {
            t.setGroup("dovy");
            t.setDescription("Builds the Dovy package for every ABI of the app");
        });
        project.afterEvaluate(p -> {
            for (String type : ext.getBuildTypes().get()) {
                // debug builds with dovy build, the others with --release, unless release = true.
                boolean release = ext.getRelease().get() || !type.equals("debug");
                String suffix = taskSuffix(type);
                Provider<Directory> typeOut = out.map(d -> d.dir(type));
                TaskProvider<?> ofType = p.getTasks().register("dovyBuild" + suffix, t -> {
                    t.setGroup("dovy");
                    t.setDescription("Builds the Dovy package for every ABI of the " + type + " build");
                });
                all.configure(t -> t.dependsOn(ofType));
                TaskProvider<DovyBuildTask> first = null;
                for (String abi : ext.getAbis().get()) {
                    String target = TARGETS.get(abi);
                    if (target == null) {
                        throw new GradleException("dovy: no Dovy target for the ABI " + abi + " (" + TARGETS.keySet() + ")");
                    }
                    TaskProvider<DovyBuildTask> build = p.getTasks().register("dovyBuild" + suffix + taskSuffix(abi), DovyBuildTask.class, t -> {
                        t.setGroup("dovy");
                        t.setDescription("Builds the Dovy package for " + abi + " (" + type + ")");
                        t.getAbi().set(abi);
                        t.getTarget().set(target);
                        t.getPackageDir().set(ext.getProject());
                        t.getRelease().set(release);
                        t.getDovy().set(ext.getToolchain().map(v -> toolchainBinary(toolchainHome(), v).getPath()).orElse(ext.getDovy()));
                        t.getLibrary().set(ext.getLibrary());
                        t.getNdk().set(ext.getNdk().orElse(androidNdk(p)));
                        t.getGlue().set(shell.flatMap(s -> s.getJniDir().file("dovyjni.c")));
                        t.getOutputDir().set(typeOut.map(d -> d.dir("jniLibs/" + abi)));
                        t.getKotlin().set(ext.getKotlin());
                        t.getKotlinPackage().set(ext.getKotlinPackage());
                        t.dependsOn(shell);
                    });
                    ofType.configure(t -> t.dependsOn(build));
                    if (first == null) {
                        first = build;
                    }
                }
                if (first != null && ext.getKotlin().get()) {
                    TaskProvider<DovyBuildTask> from = first;
                    TaskProvider<DovyKotlinTask> kotlin = p.getTasks().register("dovyKotlin" + suffix, DovyKotlinTask.class, t -> {
                        t.setGroup("dovy");
                        t.setDescription("Writes the Kotlin interface of the Dovy package's @Export functions (" + type + ")");
                        t.getHeader().set(from.flatMap(DovyBuildTask::header));
                        t.getLibrary().set(from.flatMap(b -> b.libraryName()));
                        t.getKotlinPackage().set(ext.getKotlinPackage());
                        t.getOutputDir().set(typeOut.map(d -> d.dir("kotlin")));
                        t.dependsOn(from);
                    });
                    ofType.configure(t -> t.dependsOn(kotlin));
                }
                addToSourceSet(p, type, typeOut.get().dir("jniLibs").getAsFile(), null, typeOut.get().dir("kotlin").getAsFile());
                // The Android plugin's pre<Type>Build, so a build of one type builds only its own libraries.
                String pre = "pre" + suffix + "Build";
                p.getTasks().matching(t -> t.getName().equals(pre)).configureEach(t -> t.dependsOn(ofType, shell));
            }
            addToSourceSet(p, "main", null, out.get().dir("java").getAsFile(), null);
            p.getTasks().matching(t -> t.getName().equals("preBuild")).configureEach(t -> t.dependsOn(shell));
        });
    }

    /** {@code arm64-v8a} → {@code Arm64V8a}. */
    static String taskSuffix(String abi) {
        StringBuilder b = new StringBuilder();
        boolean up = true;
        for (char c : abi.toCharArray()) {
            if (c == '-' || c == '_') {
                up = true;
            } else {
                b.append(up ? Character.toUpperCase(c) : c);
                up = false;
            }
        }
        return b.toString();
    }

    /** {@code android.ndkDirectory}, when the Android plugin knows an NDK. */
    static Provider<Directory> androidNdk(Project p) {
        return p.provider(() -> {
            Object android = p.getExtensions().findByName("android");
            if (android == null) {
                return null;
            }
            try {
                Object dir = android.getClass().getMethod("getNdkDirectory").invoke(android);
                if (dir instanceof File f && f.isDirectory()) {
                    return p.getLayout().getProjectDirectory().dir(f.getAbsolutePath());
                }
            } catch (ReflectiveOperationException | RuntimeException e) {
                // No NDK configured: dovy finds one.
            }
            return null;
        });
    }

    /**
     * {@code android.sourceSets.<set>.jniLibs.srcDir(jniLibs)}, and the same
     * for java and kotlin, each when given, through the Android plugin's
     * public DSL, which every version since 4 has.
     */
    static void addToSourceSet(Project p, String set, File jniLibs, File java, File kotlin) {
        Object android = p.getExtensions().findByName("android");
        if (android == null) {
            p.getLogger().warn("dovy: no android extension: apply com.android.application or com.android.library with dev.dovy.android");
            return;
        }
        try {
            Object sets = android.getClass().getMethod("getSourceSets").invoke(android);
            Object main = sets.getClass().getMethod("getByName", String.class).invoke(sets, set);
            if (jniLibs != null) {
                srcDir(main, "getJniLibs", jniLibs);
            }
            if (java != null) {
                srcDir(main, "getJava", java);
            }
            // The Kotlin directories (Android plugin 7 and later), else the Java ones,
            // which the Kotlin plugin compiles too.
            if (kotlin != null) {
                try {
                    srcDir(main, "getKotlin", kotlin);
                } catch (NoSuchMethodException e) {
                    srcDir(main, "getJava", kotlin);
                }
            }
        } catch (ReflectiveOperationException e) {
            throw new GradleException("dovy: cannot add the Dovy libraries to android.sourceSets." + set, e);
        }
    }

    private static void srcDir(Object set, String getter, File dir) throws ReflectiveOperationException {
        Object files = set.getClass().getMethod(getter).invoke(set);
        Method m = files.getClass().getMethod("srcDir", Object.class);
        m.invoke(files, dir);
    }

    /** {@code $DOVY_HOME/toolchains}, else {@code ~/.dovy/toolchains}: the store shared with the editor plugins. */
    static File toolchainHome() {
        String home = System.getenv("DOVY_HOME");
        if (home != null && !home.isBlank()) {
            return new File(home, "toolchains");
        }
        return new File(new File(System.getProperty("user.home"), ".dovy"), "toolchains");
    }

    /** The {@code dovy} of a downloaded toolchain, or an error that says how to get it. */
    static File toolchainBinary(File home, String version) {
        String v = version.trim().startsWith("v") ? version.trim().substring(1) : version.trim();
        String exe = System.getProperty("os.name").toLowerCase().startsWith("windows") ? "dovy.exe" : "dovy";
        File bin = new File(new File(home, v), exe);
        if (!bin.isFile()) {
            throw new GradleException("dovy: toolchain " + v + " is not downloaded (" + bin + "): run `dovy toolchain install " + v
                    + "`, or download it from the editor (Download Dovy… in Android Studio)");
        }
        return bin;
    }
}
