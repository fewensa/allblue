plugins {
    application
    kotlin("jvm") version "2.0.21"
}
repositories {
    maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
    exclusiveContent {
        forRepository { maven("https://raw.githubusercontent.com/fewensa/allblue-release/main/maven") }
        filter { includeGroup("io.allblue") }
    }
}
val sdkVersion = providers.environmentVariable("VERSION").get()
dependencies {
    implementation("io.allblue:allblue-java:$sdkVersion")
    implementation("io.allblue:allblue-kotlin:$sdkVersion")
}
dependencyLocking { lockAllConfigurations() }
kotlin { jvmToolchain(17) }
application { mainClass.set("TcpKt") }
