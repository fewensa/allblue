import org.jetbrains.kotlin.gradle.dsl.JvmTarget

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
    implementation("io.allblue:allblue-hid")
}
java {
    sourceCompatibility = JavaVersion.VERSION_1_8
    targetCompatibility = JavaVersion.VERSION_1_8
}
tasks.compileJava { options.release.set(8) }
kotlin.compilerOptions.jvmTarget.set(JvmTarget.JVM_1_8)
application.mainClass.set("contract.Runner")

// The runner consumes the JVM 11 Kotlin facade alongside the Java 8 SDKs.
configurations.matching { it.isCanBeResolved }.configureEach {
    attributes.attribute(TargetJvmVersion.TARGET_JVM_VERSION_ATTRIBUTE, 11)
}
