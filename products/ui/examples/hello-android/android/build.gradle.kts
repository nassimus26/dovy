plugins {
    id("com.android.application") version "8.13.0"
    id("dev.dovy.android")
}

android {
    namespace = "cc.dovy.hello"
    compileSdk = 35
    defaultConfig {
        applicationId = "cc.dovy.hello"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
    }
    // The upload key of Play App Signing, when gradle.properties (or -P) names
    // it: `./gradlew bundleRelease` then makes the signed bundle for Google
    // Play, with the Dovy code built with --release for each ABI.
    val uploadStore = providers.gradleProperty("dovyUploadStore").orNull
    if (uploadStore != null) {
        signingConfigs.create("upload") {
            storeFile = file(uploadStore)
            storePassword = providers.gradleProperty("dovyUploadStorePassword").get()
            keyAlias = providers.gradleProperty("dovyUploadKeyAlias").orElse("upload").get()
            keyPassword = providers.gradleProperty("dovyUploadKeyPassword").orElse(storePassword!!).get()
        }
        buildTypes.getByName("release").signingConfig = signingConfigs.getByName("upload")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dovy {
    // The Dovy package: the directory above (its dovy.toml).
    project = layout.projectDirectory.dir("..")
    abis = listOf("arm64-v8a", "x86_64")
}
