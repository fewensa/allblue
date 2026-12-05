pluginManagement {
    repositories {
        maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
    }
}

rootProject.name = "sdk-contract-jvm"
includeBuild("../../../../jvm")
