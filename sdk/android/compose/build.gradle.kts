plugins {
    id("maven-publish")
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose") version "2.1.20"
}

group = "dev.pine"
version = rootProject.file("../VERSION").readText().trim()

android {
    publishing { singleVariant("release") { withSourcesJar() } }
    namespace = "dev.pine.compose"
    compileSdk = 35
    defaultConfig { minSdk = 24 }
    buildFeatures { compose = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    api(project(":"))
    api("androidx.compose.ui:ui:1.7.8")
}

publishing {
    publications {
        register<MavenPublication>("release") {
            artifactId = "pine-compose"
            afterEvaluate { from(components["release"]) }
            pom {
                licenses { license { name.set("MIT"); url.set("https://opensource.org/license/mit") } }
            }
        }
    }
    repositories {
        maven { name = "sdk"; url = uri(rootProject.file("../../dist/sdk/maven")) }
    }
}
