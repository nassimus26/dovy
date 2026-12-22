// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.gradle;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

import org.gradle.api.DefaultTask;
import org.gradle.api.file.DirectoryProperty;
import org.gradle.api.file.RegularFileProperty;
import org.gradle.api.provider.Property;
import org.gradle.api.tasks.Input;
import org.gradle.api.tasks.InputFile;
import org.gradle.api.tasks.Optional;
import org.gradle.api.tasks.OutputDirectory;
import org.gradle.api.tasks.PathSensitive;
import org.gradle.api.tasks.PathSensitivity;
import org.gradle.api.tasks.TaskAction;

/** Writes the Kotlin interface of the Dovy package (KotlinInterface) from the C header dovy wrote. */
public abstract class DovyKotlinTask extends DefaultTask {
    @InputFile
    @PathSensitive(PathSensitivity.NONE)
    public abstract RegularFileProperty getHeader();

    @Input
    public abstract Property<String> getLibrary();

    @Input
    @Optional
    public abstract Property<String> getKotlinPackage();

    @OutputDirectory
    public abstract DirectoryProperty getOutputDir();

    @TaskAction
    public void write() throws IOException {
        String name = getLibrary().get();
        String pkg = getKotlinPackage().getOrElse("dovy." + name);
        Path dir = getOutputDir().get().getAsFile().toPath();
        // Only this task writes here: what an earlier build wrote goes.
        if (Files.isDirectory(dir)) {
            try (var files = Files.walk(dir)) {
                files.sorted(java.util.Comparator.reverseOrder()).filter(f -> !f.equals(dir)).forEach(f -> f.toFile().delete());
            }
        }
        KotlinInterface.Parsed parsed = KotlinInterface.parse(Files.readString(getHeader().get().getAsFile().toPath()), name);
        if (parsed.functions().isEmpty()) {
            return;
        }
        Path file = dir.resolve(pkg.replace('.', '/')).resolve(KotlinInterface.objectName(name) + ".kt");
        Files.createDirectories(file.getParent());
        Files.writeString(file, KotlinInterface.kotlin(parsed, pkg, name));
    }
}
