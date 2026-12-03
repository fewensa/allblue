plugins { `java-library` }
dependencies {
    api(project(":allblue-api"))
    implementation(project(":allblue-jni"))
}

// Compile consumer tests against the same Java 8 API as the public SDK.
tasks.compileTestJava { options.release.set(8) }
