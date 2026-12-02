plugins {
    id("com.android.library") version "8.7.2"
}

android {
    namespace = "io.allblue.android"
    compileSdk = 35
    ndkVersion = "28.2.13676358"

    externalNativeBuild {
        cmake {
            path = file("../allblue-jni/src/main/native/CMakeLists.txt")
            version = "3.22.1"
        }
    }

    defaultConfig {
        minSdk = 21
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }

    sourceSets {
        getByName("main") {
            java.srcDirs("src/main/java", "../../platforms/android/src/main/java")
            jniLibs.srcDirs("src/main/jniLibs", "../../platforms/android/src/main/jniLibs")
        }
    }

    packaging {
        jniLibs {
            // Keep native .so libraries uncompressed and 16 KB page-aligned for Android 15+.
            useLegacyPackaging = false
        }
    }

    lint {
        checkReleaseBuilds = false
        // Bridges enforce runtime permissions via ALLBlueAndroidHost.preflight() so apps never
        // inherit unused manifest permissions, and gate Android API calls via currentSdkInt().
        disable += setOf("MissingPermission", "NewApi", "WrongConstant", "InlinedApi")
    }

    testOptions {
        unitTests {
            isIncludeAndroidResources = true
            isReturnDefaultValues = true
            all { test ->
                test.jvmArgs("-Xcheck:jni")
                test.maxParallelForks = 1
                test.systemProperty(
                    "robolectric.dependency.repo.url",
                    "https://maven-central.storage-download.googleapis.com/maven2",
                )
                test.systemProperty("robolectric.dependency.repo.id", "central")
                System.getProperty("allblue.lib.dir")?.let { dir ->
                    test.systemProperty("allblue.lib.dir", dir)
                }
                test.testLogging {
                    events("failed", "skipped")
                }
            }
        }
    }
}

dependencies {
    api(project(":allblue-api"))
    implementation(project(":allblue-java"))
    implementation(project(":allblue-jni"))

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.robolectric:robolectric:4.13")
    testImplementation("androidx.test:core:1.6.1")
}
