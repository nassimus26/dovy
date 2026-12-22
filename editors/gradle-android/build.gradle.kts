// The Gradle plugin dev.dovy.android (spec 18.5): a Dovy package as one
// module of an Android app. Built and tested offline against the Gradle API
// alone; the Android Gradle plugin is reached through its public DSL at
// run time, so no version of it is a dependency.

plugins {
    `java-gradle-plugin`
    `maven-publish`
}

group = "dev.dovy"
version = "0.1.0"

repositories {
    mavenCentral()
}

// Java 17 class files, for the Gradle versions Android Studio runs.
tasks.withType<JavaCompile>().configureEach {
    options.release.set(17)
}

// The shell's Java classes and JNI glue (ui/shell-android) go into the
// plugin's jar, which writes them into each app's build.
val shell = layout.projectDirectory.dir("../../ui/shell-android")
tasks.processResources {
    from(shell.dir("java")) { into("dev/dovy/gradle/shell/java") }
    from(shell.file("jni/dovyjni.c")) { into("dev/dovy/gradle/shell/jni") }
}

gradlePlugin {
    plugins {
        create("dovyAndroid") {
            id = "dev.dovy.android"
            implementationClass = "dev.dovy.gradle.DovyAndroidPlugin"
            displayName = "Dovy for Android"
            description = "Builds a Dovy package with dovy build for each Android ABI and packages it in the app"
        }
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
}

tasks.test {
    // The fake dovy and clang of the tests are shell scripts.
    onlyIf { !System.getProperty("os.name").startsWith("Windows") }
}
