pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

rootProject.name = "allblue-sdk"
include("allblue-api", "allblue-jni", "allblue-java", "allblue-hid", "allblue-kotlin", "allblue-android")
