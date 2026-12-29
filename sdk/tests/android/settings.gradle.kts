pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositories {
        maven {
            val sdk = System.getenv("PINE_SDK_DIR") ?: "../../../dist/sdk"
            url = uri("$sdk/maven")
            content { includeGroup("dev.pine") }
        }
        google()
        mavenCentral()
    }
}
rootProject.name = "consumer"
