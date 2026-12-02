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
                description.set(descriptions.getValue(artifactId))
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

for ((artifact, property) in mapOf("allblue-android" to "allblueAndroidAar",
                                  "allblue-hid-android" to "allblueHidAndroidAar")) {
    providers.gradleProperty(property).orNull?.let { path ->
        publishing.publications.create<MavenPublication>(if (artifact == "allblue-android") "android" else "hidAndroid") {
            artifactId = artifact
            artifact(file(path))
            pom.packaging = "aar"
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
