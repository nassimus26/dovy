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

// The shell's Java classes and JNI glue (products/ui/shell-android) go into the
// plugin's jar, which writes them into each app's build.
val shell = layout.projectDirectory.dir("../../products/ui/shell-android")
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
    // KotlinInterfaceTest compiles the generated Kotlin and calls a Dovy library through it.
    testImplementation("org.jetbrains.kotlin:kotlin-compiler-embeddable:2.1.21")
    testImplementation("org.jetbrains.kotlin:kotlin-stdlib:2.1.21")
}

tasks.test {
    // The end-to-end test of the Kotlin interface uses a real dovy when DOVY names one.
    System.getenv("DOVY")?.let { environment("DOVY", it) }
    // Where that test puts the libraries the generated object loads by name.
    val libs = layout.buildDirectory.dir("kotlin-test-libs").get().asFile
    doFirst { libs.mkdirs() }
    systemProperty("java.library.path", libs.absolutePath)
    systemProperty("dovy.test.libs", libs.absolutePath)
    // The fake dovy and clang of the tests are shell scripts.
    onlyIf { !System.getProperty("os.name").startsWith("Windows") }
}
