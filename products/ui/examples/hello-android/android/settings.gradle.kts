// The hello-android app as an Android Studio project: the Dovy package is
// the directory above, built by the Gradle plugin dev.dovy.android, here
// from its sources in editors/gradle-android.
pluginManagement {
    includeBuild("../../../../../editors/gradle-android")
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "hello-android"
