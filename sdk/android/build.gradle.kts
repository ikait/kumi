plugins {
    id("maven-publish")
    id("com.android.library") version "8.7.3"
    id("org.jetbrains.kotlin.android") version "2.1.20"
}

group = "dev.pine"
version = rootProject.file("../VERSION").readText().trim()

android {
    publishing { singleVariant("release") { withSourcesJar() } }
    namespace = "dev.pine"
    compileSdk = 35
    ndkVersion = "27.0.12077973"
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    defaultConfig {
        minSdk = 24
        consumerProguardFiles("consumer-rules.pro")
        externalNativeBuild {
            cmake {
                arguments += "-DPINE_FFI_LIB_DIR=" + file("../../dist/android/jniLibs").canonicalPath
            }
        }
    }
    externalNativeBuild {
        cmake {
            path = file("../../examples/native/android/CMakeLists.txt")
        }
    }
    sourceSets.getByName("main").java.srcDir(layout.buildDirectory.dir("generated/pine"))
}

// 画面・計測用の実装を除外し、デモで検査した描画と同じコードを利用する。
val rendererSources = tasks.register<Sync>("rendererSources") {
    val root = "../../examples/native/android/app/src/"
    from(root + "standard/java/dev/pine/sample") {
        include("PineNativeRendererSample.kt", "PineNativeTextView.kt")
    }
    from(root + "main/java/dev/pine/sample") {
        include("PineNativeAction.kt", "PineNativeScrollView.kt", "PineVerticalTextLayout.kt",
            "PineProportionalMetrics.kt")
    }
    into(layout.buildDirectory.dir("generated/pine/dev/pine/sample"))
}
tasks.named("preBuild") { dependsOn(rendererSources) }

publishing {
    publications {
        register<MavenPublication>("release") {
            artifactId = "pine"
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
