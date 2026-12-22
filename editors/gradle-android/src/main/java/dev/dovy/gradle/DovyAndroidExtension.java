// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.gradle;

import org.gradle.api.file.DirectoryProperty;
import org.gradle.api.provider.ListProperty;
import org.gradle.api.provider.Property;

/**
 * The {@code dovy { }} block of an Android module:
 *
 * <pre>
 * dovy {
 *     project = file("../dovy")        // the Dovy package (its dovy.toml), default: the module's src/main/dovy
 *     abis = ["arm64-v8a", "x86_64"]   // the ABIs to build, default both
 *     release = false                  // true: dovy build --release for debug builds too
 *     buildTypes = ["debug", "release"] // the app's build types: debug builds dev, the others --release
 *     dovy = "dovy"                    // the dovy command
 *     toolchain = "0.4.0"              // or a version from ~/.dovy/toolchains (dovy toolchain install, the editor plugins)
 *     library = "main"                 // the library's name (lib&lt;name&gt;.so), default: the package's name
 *     kotlin = true                    // the Kotlin interface of its @Export functions
 *     kotlinPackage = "dovy.main"      // its package, default dovy.&lt;library&gt;
 * }
 * </pre>
 *
 * The NDK is the one of {@code android.ndkDirectory}, else the one dovy finds
 * (DOVY_ANDROID_NDK, ANDROID_NDK_HOME, the SDK's ndk directory).
 */
public abstract class DovyAndroidExtension {
    public abstract DirectoryProperty getProject();

    public abstract ListProperty<String> getAbis();

    public abstract Property<Boolean> getRelease();

    public abstract ListProperty<String> getBuildTypes();

    public abstract Property<String> getDovy();

    /**
     * A version of Dovy downloaded into {@code ~/.dovy/toolchains} (or
     * {@code $DOVY_HOME/toolchains}) by {@code dovy toolchain install} or an
     * editor plugin; when set, its {@code dovy} is used instead of {@link #getDovy()}.
     */
    public abstract Property<String> getToolchain();

    public abstract Property<String> getLibrary();

    public abstract DirectoryProperty getNdk();

    public abstract Property<Boolean> getKotlin();

    public abstract Property<String> getKotlinPackage();
}
