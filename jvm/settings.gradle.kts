pluginManagement {
    repositories {
        google()
        maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
        mavenCentral()
        gradlePluginPortal()
    }
}

rootProject.name = "allblue-sdk"
include("allblue-api", "allblue-jni", "allblue-java", "allblue-hid", "allblue-kotlin")
if (!providers.gradleProperty("allbluePublishing").isPresent) {
    include("allblue-android")
}
