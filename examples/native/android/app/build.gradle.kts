plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

fun String.asBuildConfigString(): String =
    "\"${replace("\\", "\\\\").replace("\"", "\\\"")}\""

val pineGitRevision = providers.gradleProperty("pineGitRevision").getOrElse("INVALID_GIT_REVISION")
val pineGitTreeState = providers.gradleProperty("pineGitTreeState").getOrElse("invalid")
val pineFixtureSha256 = providers.gradleProperty("pineFixtureSha256").getOrElse("INVALID_FIXTURE_SHA256")
val pineProfileHarnessVersion = providers.gradleProperty("pineProfileHarnessVersion").getOrElse("-1")

android {
    namespace = "dev.pine.sample"
    compileSdk = 35

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "dev.pine.sample"
        minSdk = 23
        targetSdk = 35
        versionCode = 1
        versionName = "1.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        externalNativeBuild {
            cmake {
                arguments += listOf(
                    "-DPINE_FFI_LIB_DIR=${project.findProperty("pineFfiLibDir") ?: ""}",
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
            buildConfigField("String", "pineGitRevision", pineGitRevision.asBuildConfigString())
            buildConfigField("String", "pineGitTreeState", pineGitTreeState.asBuildConfigString())
            buildConfigField("String", "pineFixtureSha256", pineFixtureSha256.asBuildConfigString())
            buildConfigField("int", "pineProfileHarnessVersion", pineProfileHarnessVersion)
        }
        create("profile") {
            dimension = "profile"
            externalNativeBuild {
                cmake {
                    arguments += "-DPINE_NATIVE_PROFILE=1"
                }
            }
            buildConfigField("String", "pineGitRevision", pineGitRevision.asBuildConfigString())
            buildConfigField("String", "pineGitTreeState", pineGitTreeState.asBuildConfigString())
            buildConfigField("String", "pineFixtureSha256", pineFixtureSha256.asBuildConfigString())
            buildConfigField("int", "pineProfileHarnessVersion", pineProfileHarnessVersion)
        }
    }

    externalNativeBuild {
        cmake {
            path = file("../CMakeLists.txt")
        }
    }

    packaging {
        jniLibs {
            pickFirsts += "**/libpine_ffi.so"
        }
    }

    sourceSets.getByName("main").java.srcDir("../../../shared/android")
    sourceSets.getByName("main").assets.srcDir("../../fixtures")
    // 組版見本は SDK の表示部品そのもので確かめる。性能計測用の描画コードには選択の入口がないため standard だけに含める。
    sourceSets.getByName("standard").java.srcDir("../../../../sdk/android/src/main/java")
    sourceSets.getByName("androidTest").assets.srcDirs("../../goldens", "../../profile/schema")
}

dependencies {
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
}
