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
            val sdk = System.getenv("KUMI_SDK_DIR") ?: "../../../dist/sdk"
            url = uri("$sdk/maven")
            content { includeGroup("dev.kumi") }
        }
        google()
        mavenCentral()
    }
}
rootProject.name = "consumer"
