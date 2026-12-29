plugins {
    id("com.android.application") version "8.7.3"
    id("org.jetbrains.kotlin.android") version "2.1.20"
}

android {
    namespace = "dev.pine.aozora"
    compileSdk = 35
    ndkVersion = "27.0.12077973"
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets.getByName("main").java.srcDir("../../shared/android")
    sourceSets.getByName("main").assets.srcDir("../assets")
    // 検索の期待値は iOS のテストと共有する。
    sourceSets.getByName("androidTest").assets.srcDir("../tests")
    defaultConfig {
        minSdk = 24
        applicationId = "dev.pine.aozora"
        targetSdk = 35
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }
}

dependencies {
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
    implementation(files("../../../dist/sdk/Pine.aar"))
}
