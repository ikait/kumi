plugins {
    id("com.android.application") version "8.7.3"
    id("org.jetbrains.kotlin.android") version "2.1.20"
}

android {
    namespace = "dev.kumi.consumer"
    compileSdk = 35
    ndkVersion = "27.0.12077973"
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets.getByName("main").assets.srcDir("../../../examples/native/fixtures")
    defaultConfig {
        minSdk = 24
        applicationId = "dev.kumi.consumer"
        targetSdk = 35
    }
}

dependencies {
    val sdkVersion = file("../../VERSION").readText().trim()
    implementation("dev.kumi:kumi:$sdkVersion")
}
