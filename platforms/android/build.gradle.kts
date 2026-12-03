plugins {
    id("com.android.library") version "8.7.2"
}

val allblueArtifact = (findProperty("allblueArtifact") as String?) ?: "allblue"
require(allblueArtifact == "allblue" || allblueArtifact == "allblue-hid") {
    "Unsupported allblueArtifact '$allblueArtifact'; expected 'allblue' or 'allblue-hid'."
}

android {
    namespace = if (allblueArtifact == "allblue-hid") {
        "io.allblue.hid.android"
    } else {
        "io.allblue.android"
    }
    compileSdk = 35

    defaultConfig {
        minSdk = 21
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }

    if (allblueArtifact == "allblue-hid") {
        sourceSets.named("main") {
            java.setSrcDirs(emptyList<String>())
        }
    }

    testOptions {
        unitTests {
            isReturnDefaultValues = true
            all {
                it.useJUnitPlatform()
                it.systemProperty("robolectric.dependency.repo.url",
                    "https://maven-central.storage-download.googleapis.com/maven2")
                it.systemProperty("robolectric.dependency.repo.id", "central")
            }
        }
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.13")
    testRuntimeOnly("org.junit.vintage:junit-vintage-engine:5.10.1")
    testImplementation("org.junit.jupiter:junit-jupiter-api:5.10.1")
    testRuntimeOnly("org.junit.jupiter:junit-jupiter-engine:5.10.1")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher:1.10.1")
}
