import org.jetbrains.intellij.platform.gradle.IntelliJPlatformType
import org.jetbrains.intellij.platform.gradle.TestFrameworkType
import org.jetbrains.intellij.platform.gradle.tasks.PrepareSandboxTask
import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import org.jetbrains.kotlin.gradle.dsl.KotlinVersion

plugins {
    id("org.jetbrains.kotlin.jvm") version "2.5.0"
    id("org.jetbrains.intellij.platform") version "2.20.1"
}

group = "dev.dovy"
version = providers.gradleProperty("pluginVersion").get()

repositories {
    mavenCentral()
    intellijPlatform {
        defaultRepositories()
    }
}

val localPlatform = providers.gradleProperty("platformLocalPath").orNull?.takeIf { file(it).exists() }

dependencies {
    intellijPlatform {
        if (localPlatform != null) {
            local(localPlatform)
        } else {
            create(
                IntelliJPlatformType.fromCode(providers.gradleProperty("platformType").get()),
                providers.gradleProperty("platformVersion").get(),
            )
        }
        bundledPlugin("org.jetbrains.plugins.textmate")
        pluginVerifier()
        zipSigner()
        testFramework(TestFrameworkType.Platform)
    }
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.jetbrains.kotlin:kotlin-test-junit:2.5.0")
    testImplementation("org.opentest4j:opentest4j:1.3.0")
}

java {
    sourceCompatibility = JavaVersion.VERSION_21
    targetCompatibility = JavaVersion.VERSION_21
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_21)
        // The IDE brings its own Kotlin standard library; stay within its API.
        apiVersion.set(KotlinVersion.KOTLIN_2_3)
        languageVersion.set(KotlinVersion.KOTLIN_2_3)
    }
}

// The TextMate bundle is built from the grammar shared with the VS Code
// extension (editors/grammar), so both editors colour code the same way.
val textMateBundle = tasks.register<Sync>("textMateBundle") {
    from("../grammar") {
        include("dovy.tmLanguage.json")
        into("syntaxes")
    }
    from("../grammar") {
        include("language-configuration.json")
    }
    from("src/main/textmate") {
        include("package.json")
    }
    into(layout.buildDirectory.dir("textmate/dovy"))
}

// Icons shared with the VS Code extension.
val sharedIcons = tasks.register<Sync>("sharedIcons") {
    from("../icons") {
        into("icons")
    }
    into(layout.buildDirectory.dir("generated/sharedIcons"))
}
sourceSets["main"].resources.srcDir(sharedIcons)

intellijPlatform {
    pluginConfiguration {
        id = "dev.dovy"
        name = "Dovy"
        version = project.version.toString()
        ideaVersion {
            sinceBuild = providers.gradleProperty("pluginSinceBuild")
            untilBuild = provider { null }
        }
    }
    pluginVerification {
        ides {
            if (localPlatform != null) {
                local(file(localPlatform))
            } else {
                recommended()
            }
        }
    }
    // Signing and Marketplace publishing read their secrets from the
    // environment only (editors/release-intellij.sh); unset, buildPlugin
    // still builds the unsigned zip.
    signing {
        certificateChain = providers.environmentVariable("CERTIFICATE_CHAIN")
        privateKey = providers.environmentVariable("PRIVATE_KEY")
        password = providers.environmentVariable("PRIVATE_KEY_PASSWORD")
    }
    publishing {
        token = providers.environmentVariable("PUBLISH_TOKEN")
    }
    buildSearchableOptions = false
}

tasks {
    // Every sandbox: the plugin's zip, the tests' and runIde's.
    withType<PrepareSandboxTask>().configureEach {
        from(textMateBundle) {
            into(intellijPlatform.projectName.map { "$it/textmate/dovy" })
        }
    }
    test {
        // The DAP and LSP tests drive the real dovy binary when it is built.
        // DOVY names another than the release build.
        val built = providers.environmentVariable("DOVY").orNull ?: rootDir.resolve("../../target/release/dovy").absolutePath
        systemProperty("dovy.binary", built)
    }
}
