plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

fun String.asBuildConfigString(): String =
    "\"${replace("\\", "\\\\").replace("\"", "\\\"")}\""

val kumiGitRevision = providers.gradleProperty("kumiGitRevision").getOrElse("INVALID_GIT_REVISION")
val kumiGitTreeState = providers.gradleProperty("kumiGitTreeState").getOrElse("invalid")
val kumiFixtureSha256 = providers.gradleProperty("kumiFixtureSha256").getOrElse("INVALID_FIXTURE_SHA256")
val kumiProfileHarnessVersion = providers.gradleProperty("kumiProfileHarnessVersion").getOrElse("-1")

// 配布するデモの版は SDK とそろえる。versionCode は版が上がるたびに大きくなる。
val kumiVersion = file("../../../../sdk/VERSION").readText().trim()
val kumiVersionCode = kumiVersion.split(".").map(String::toInt)
    .let { (major, minor, patch) -> major * 10_000 + minor * 100 + patch }

android {
    namespace = "dev.kumi.sample"
    compileSdk = 35

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "dev.kumi.sample"
        minSdk = 23
        targetSdk = 35
        versionCode = kumiVersionCode
        versionName = kumiVersion
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        externalNativeBuild {
            cmake {
                arguments += listOf(
                    "-DKUMI_FFI_LIB_DIR=${project.findProperty("kumiFfiLibDir") ?: ""}",
                )
            }
        }
    }

    buildFeatures {
        buildConfig = true
    }

    flavorDimensions += "profile"
    productFlavors {
        create("standard") {
            dimension = "profile"
            isDefault = true
            buildConfigField("String", "kumiGitRevision", kumiGitRevision.asBuildConfigString())
            buildConfigField("String", "kumiGitTreeState", kumiGitTreeState.asBuildConfigString())
            buildConfigField("String", "kumiFixtureSha256", kumiFixtureSha256.asBuildConfigString())
            buildConfigField("int", "kumiProfileHarnessVersion", kumiProfileHarnessVersion)
        }
        create("profile") {
            dimension = "profile"
            externalNativeBuild {
                cmake {
                    arguments += "-DKUMI_NATIVE_PROFILE=1"
                }
            }
            buildConfigField("String", "kumiGitRevision", kumiGitRevision.asBuildConfigString())
            buildConfigField("String", "kumiGitTreeState", kumiGitTreeState.asBuildConfigString())
            buildConfigField("String", "kumiFixtureSha256", kumiFixtureSha256.asBuildConfigString())
            buildConfigField("int", "kumiProfileHarnessVersion", kumiProfileHarnessVersion)
        }
    }

    externalNativeBuild {
        cmake {
            path = file("../CMakeLists.txt")
        }
    }

    packaging {
        jniLibs {
            pickFirsts += "**/libkumi_ffi.so"
        }
    }

    sourceSets.getByName("main").java.srcDir("../../../shared/android")
    sourceSets.getByName("main").assets.srcDir("../../fixtures")
    // 配布用のビルドでは、ライセンスの表示もアプリに入れる。
    findProperty("kumiNoticesDir")?.let { sourceSets.getByName("main").assets.srcDir(it) }
    // 組版見本は SDK の表示部品そのもので確かめる。性能計測用の描画コードには選択の入口がないため standard だけに含める。
    sourceSets.getByName("standard").java.srcDir("../../../../sdk/android/src/main/java")
    sourceSets.getByName("androidTest").assets.srcDirs("../../goldens", "../../profile/schema")
}

dependencies {
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
}
