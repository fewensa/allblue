plugins { `maven-publish` }

val workspaceVersion = Regex("""(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"""")
    .find(file("../rust/Cargo.toml").readText())!!.groupValues[1]

allprojects {
    group = providers.gradleProperty("allblueGroup").getOrElse("io.allblue")
    version = providers.gradleProperty("version").getOrElse(workspaceVersion)
}

val descriptions = mapOf(
    "allblue-api" to "Shared interfaces for the ALLBlue JVM SDK",
    "allblue-jni" to "Native library resolver and JNI bridge for ALLBlue",
    "allblue-java" to "Java bindings for ALLBlue",
    "allblue-kotlin" to "Kotlin bindings for ALLBlue",
    "allblue-hid" to "JVM bindings for ALLBlue HID",
    "allblue-android" to "ALLBlue Android library for four native ABIs",
    "allblue-hid-android" to "ALLBlue HID Android library for four native ABIs",
)

fun Project.configurePublishing() {
    extensions.configure<PublishingExtension> {
        repositories.maven {
            name = "GitHubPackages"
            url = uri("https://maven.pkg.github.com/fewensa/allblue")
            credentials {
                username = System.getenv("GITHUB_ACTOR")
                password = System.getenv("GITHUB_TOKEN")
            }
        }
        publications.withType<MavenPublication>().configureEach {
            pom {
                name.set(artifactId)
                description.set(descriptions[artifactId] ?: "ALLBlue Android native library ($artifactId)")
                url.set("https://github.com/fewensa/allblue")
                licenses { license {
                    name.set("MIT License")
                    url.set("https://opensource.org/licenses/MIT")
                } }
                scm {
                    url.set("https://github.com/fewensa/allblue")
                    connection.set("scm:git:https://github.com/fewensa/allblue.git")
                }
                developers { developer {
                    id.set("fewensa")
                    name.set("ALLBlue contributors")
                } }
            }
        }
    }
}

val androidAars = mutableMapOf(
    "allblue-android" to "allblueAndroidAar",
    "allblue-hid-android" to "allblueHidAndroidAar",
)
for (profile in listOf("", "-wireless", "-bluetooth", "-net")) {
    for (abi in listOf("", "-arm", "-arm64")) {
        if (profile.isEmpty() && abi.isEmpty()) continue
        val artifact = "allblue-android$profile$abi"
        androidAars[artifact] = "allblueAar-$artifact"
    }
}

for ((artifact, property) in androidAars) {
    val publication = when (artifact) {
        "allblue-android" -> "android"
        "allblue-hid-android" -> "hidAndroid"
        else -> artifact.removePrefix("allblue-").split("-").joinToString("") {
            it.replaceFirstChar(Char::uppercaseChar)
        }.replaceFirstChar(Char::lowercaseChar)
    }
    providers.gradleProperty(property).orNull?.let { path ->
        publishing.publications.create<MavenPublication>(publication) {
            artifactId = artifact
            artifact(file(path))
            pom.packaging = "aar"
            if (artifact == "allblue-hid-android") {
                pom.withXml {
                    val dependency = asNode().appendNode("dependencies").appendNode("dependency")
                    dependency.appendNode("groupId", project.group.toString())
                    dependency.appendNode("artifactId", "allblue-hid")
                    dependency.appendNode("version", project.version.toString())
                    dependency.appendNode("scope", "compile")
                }
            }
        }
    }
}
configurePublishing()

subprojects {
    repositories {
        google()
        maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
        mavenCentral()
    }
    if (name != "allblue-android") {
        apply(plugin = "java-library")
        apply(plugin = "maven-publish")
        extensions.configure<PublishingExtension> {
            publications.create<MavenPublication>("sdk") { from(components["java"]) }
        }
        configurePublishing()
        tasks.withType<JavaCompile>().configureEach { options.release.set(11) }
        if (name != "allblue-kotlin") {
            val moduleName = "io.allblue." + name.removePrefix("allblue-")
            extensions.configure<JavaPluginExtension> {
                sourceCompatibility = JavaVersion.VERSION_1_8
                targetCompatibility = JavaVersion.VERSION_1_8
            }
            val main = tasks.named<JavaCompile>("compileJava") { options.release.set(8) }
            val libraries = configurations.named("compileClasspath") {
                attributes.attribute(LibraryElements.LIBRARY_ELEMENTS_ATTRIBUTE,
                    objects.named(LibraryElements.JAR))
            }
            // Java 8 loads the base classes. Java 9+ also sees the original module exports.
            val descriptor = tasks.register<JavaCompile>("compileModuleDescriptor") {
                dependsOn(main, libraries)
                source("src/main/java9/module-info.java")
                classpath = files()
                inputs.files(main.map { it.destinationDirectory }, libraries)
                destinationDirectory.set(layout.buildDirectory.dir("classes/java9"))
                options.release.set(9)
                doFirst {
                    options.compilerArgs.addAll(listOf("--patch-module",
                        "$moduleName=" + main.get().destinationDirectory.get().asFile))
                    if (!libraries.get().isEmpty) {
                        options.compilerArgs.addAll(listOf("--module-path", libraries.get().asPath))
                    }
                }
            }
            tasks.named<Jar>("jar") {
                manifest.attributes("Multi-Release" to "true")
                into("META-INF/versions/9") { from(descriptor) }
            }
        }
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
