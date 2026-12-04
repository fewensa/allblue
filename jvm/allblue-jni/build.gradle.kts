plugins { `java-library` }

val os = System.getProperty("os.name").lowercase()
val arch = System.getProperty("os.arch").lowercase()
val platform = when {
    os.startsWith("windows") -> "windows"
    os.startsWith("mac") -> "macos"
    else -> "linux"
}
val nativeDir = layout.buildDirectory.dir("cmake")
val bridgeResources = layout.buildDirectory.dir("generated/resources")
val destination = bridgeResources.map { it.dir("io/allblue/jni/$platform-$arch") }
val configureBridge by tasks.registering(Exec::class) {
    inputs.file("src/main/native/CMakeLists.txt")
    outputs.file(nativeDir.map { it.file("CMakeCache.txt") })
    environment("JAVA_HOME", System.getProperty("java.home"))
    commandLine("cmake", "-S", "src/main/native", "-B", nativeDir.get().asFile,
        "-DCMAKE_BUILD_TYPE=Release", "-DBRIDGE_OUTPUT=" + destination.get().asFile.absolutePath)
}
val buildBridge by tasks.registering(Exec::class) {
    dependsOn(configureBridge)
    inputs.dir("src/main/native")
    inputs.dir("../../c/include")
    outputs.dir(destination)
    commandLine("cmake", "--build", nativeDir.get().asFile, "--config", "Release", "--parallel", System.getenv("CMAKE_BUILD_PARALLEL_LEVEL") ?: "4")
}
val prebuilt = providers.gradleProperty("allblueJniResourcesDir")
if (prebuilt.isPresent) {
    tasks.processResources {
        from(rootProject.file(prebuilt.get())) { include("io/allblue/jni/*-*/*") }
    }
} else {
    sourceSets.main { resources.srcDir(bridgeResources) }
    tasks.processResources { dependsOn(buildBridge) }
}
