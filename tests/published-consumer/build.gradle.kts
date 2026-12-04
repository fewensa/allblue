plugins {
    application
    kotlin("jvm") version "2.0.21"
}
repositories {
    exclusiveContent {
        forRepository { maven("https://raw.githubusercontent.com/fewensa/allblue/maven-repo") }
        filter { includeGroup("io.allblue") }
    }
    mavenCentral()
}
val sdkVersion = providers.environmentVariable("VERSION").get()
dependencies {
    implementation("io.allblue:allblue-java:$sdkVersion")
    implementation("io.allblue:allblue-kotlin:$sdkVersion")
}
dependencyLocking { lockAllConfigurations() }
kotlin { jvmToolchain(17) }
application { mainClass.set("TcpKt") }
