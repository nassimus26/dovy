// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.gradle;

import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.List;

import org.gradle.api.DefaultTask;
import org.gradle.api.GradleException;
import org.gradle.api.file.DirectoryProperty;
import org.gradle.api.tasks.Input;
import org.gradle.api.tasks.OutputDirectory;
import org.gradle.api.tasks.TaskAction;

/** Writes the shell's Java classes and JNI glue, which the plugin's jar holds, into the build. */
public abstract class DovyShellTask extends DefaultTask {
    /** The files, under dev/dovy/gradle/shell in the jar. */
    static final List<String> JAVA = List.of(
            "DovyAccessibility.java", "DovyActivity.java", "DovyInputConnection.java", "DovyInstrumentation.java", "DovyNative.java",
            "DovyView.java");

    @OutputDirectory
    public abstract DirectoryProperty getJavaDir();

    @OutputDirectory
    public abstract DirectoryProperty getJniDir();

    /** The plugin's version: the files change with it. */
    @Input
    public String getShellVersion() {
        Package p = DovyShellTask.class.getPackage();
        String v = p == null ? null : p.getImplementationVersion();
        return v == null ? "dev" : v;
    }

    @TaskAction
    public void write() throws IOException {
        Path java = getJavaDir().get().getAsFile().toPath().resolve("cc/dovy/ui");
        Files.createDirectories(java);
        for (String name : JAVA) {
            copy("shell/java/cc/dovy/ui/" + name, java.resolve(name));
        }
        Path jni = getJniDir().get().getAsFile().toPath();
        Files.createDirectories(jni);
        copy("shell/jni/dovyjni.c", jni.resolve("dovyjni.c"));
    }

    private static void copy(String resource, Path to) throws IOException {
        try (InputStream in = DovyShellTask.class.getResourceAsStream(resource)) {
            if (in == null) {
                throw new GradleException("dovy: the plugin's jar has no " + resource);
            }
            Files.copy(in, to, StandardCopyOption.REPLACE_EXISTING);
        }
    }
}
