subprojects {
    group = "io.allblue"
    version = "0.1.0"
    repositories {
        google()
        maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
        mavenCentral()
    }
    if (name != "allblue-android") {
        apply(plugin = "java-library")
        tasks.withType<JavaCompile>().configureEach { options.release.set(11) }
        dependencies {
            "testImplementation"("org.junit.jupiter:junit-jupiter-api:5.10.1")
            "testRuntimeOnly"("org.junit.jupiter:junit-jupiter-engine:5.10.1")
            "testRuntimeOnly"("org.junit.platform:junit-platform-launcher:1.10.1")
        }
        tasks.withType<Test>().configureEach {
            useJUnitPlatform()
            jvmArgs("-Xcheck:jni")
            maxParallelForks = 1
            testLogging { events("failed", "skipped") }
        }
    }
}
