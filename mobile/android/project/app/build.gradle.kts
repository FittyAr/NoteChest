plugins {
    id("com.android.application")
}

// Outputs go to the container's cache volume (see build.sh), not into the repository.
val out = System.getenv("NOTECHEST_ANDROID_OUT") ?: "${rootDir}/out"
layout.buildDirectory = file("$out/app")

android {
    sourceSets["main"].jniLibs.setSrcDirs(listOf("$out/jniLibs"))
    // Our own classes; src/main/java holds the ones fetched from gpui-mobile.
    sourceSets["main"].java.srcDir("../../java")
    namespace = "ar.fittyar.notechest"
    compileSdk = 36
    buildToolsVersion = "36.0.0"
    defaultConfig {
        applicationId = "ar.fittyar.notechest"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.0.0"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }
    buildTypes {
        // Development builds install next to the published app and never touch its data.
        debug { applicationIdSuffix = ".debug" }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

// Both halves of rustls-platform-verifier have to be the same version.
val rustlsVerifier = providers.fileContents(layout.projectDirectory.file("../../Cargo.lock")).asText.map {
    Regex("name = \"rustls-platform-verifier-android\"\\nversion = \"([^\"]+)\"").find(it)!!.groupValues[1]
}

dependencies {
    implementation("org.rustls:rustls-platform-verifier:${rustlsVerifier.get()}")
}
