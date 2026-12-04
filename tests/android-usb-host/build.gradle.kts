plugins { id("com.android.application") version "8.7.2" }
android {
    namespace = "io.allblue.usbtest"
    compileSdk = 35
    defaultConfig {
        applicationId = "io.allblue.usbtest"
        minSdk = 26
        targetSdk = 35
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
    sourceSets.named("main") {
        java.srcDirs("../../platforms/android/src/main/java", "../../jvm/allblue-java/src/main/java",
            "../../jvm/allblue-api/src/main/java", "../../jvm/allblue-jni/src/main/java")
        jniLibs.srcDir(providers.gradleProperty("usbSmokeJniLibs").get())
    }
    packaging.jniLibs.useLegacyPackaging = true
}
