plugins {
    application
    kotlin("jvm") version "2.0.21"
}
repositories { mavenCentral() }
dependencies {
    implementation("io.allblue:allblue-java")
    implementation("io.allblue:allblue-kotlin")
}
application.mainClass.set("IdentityKt")
