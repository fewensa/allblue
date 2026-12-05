plugins {
    application
    kotlin("jvm") version "2.0.21"
}
repositories {
    maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
}
dependencies {
    implementation("io.allblue:allblue-java")
    implementation("io.allblue:allblue-kotlin")
}
application.mainClass.set("IdentityKt")
