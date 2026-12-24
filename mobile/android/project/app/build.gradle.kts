plugins {
    id("com.android.application")
}

// Outputs go to the container's cache volume (see build.sh), not into the repository.
val out = System.getenv("NOTECHEST_ANDROID_OUT") ?: "${rootDir}/out"
layout.buildDirectory = file("$out/app")

// The version of the whole project, from the root Cargo.toml.
val version = Regex("(?m)^version = \"([^\"]+)\"")
    .find(providers.fileContents(layout.projectDirectory.file("../../../../Cargo.toml")).asText.get())!!.groupValues[1]

// Has to grow with every release: 2.2.0-beta.1 is 2020031 and 2.2.0 is 2020099.
fun versionCodeOf(version: String): Int {
    val (numbers, pre) = Regex("""^([\d.]+)(?:-(\w+)\.(\d+))?$""").find(version)!!.let { it.groupValues[1] to it.groupValues.drop(2) }
    val (major, minor, patch) = numbers.split(".").map(String::toInt)
    val step = when (pre[0]) {
        "" -> 99
        "alpha" -> pre[1].toInt()
        "beta" -> 30 + pre[1].toInt()
        "rc" -> 60 + pre[1].toInt()
        else -> error("unknown kind of pre-release: $version")
    }
    require(minor < 100 && patch < 100 && (pre[0] == "" || pre[1].toInt() in 1..29)) { "no version code for $version" }
    return major * 1_000_000 + minor * 10_000 + patch * 100 + step
}

val keystore: String? = System.getenv("NOTECHEST_KEYSTORE")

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
        versionCode = versionCodeOf(version)
        versionName = version
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }
    signingConfigs {
        if (keystore != null) create("release") {
            storeFile = file(keystore)
            storeType = "PKCS12"
            storePassword = System.getenv("NOTECHEST_KEYSTORE_PASSWORD")
            keyAlias = "notechest"
            keyPassword = storePassword
        }
    }
    buildTypes {
        release { signingConfig = signingConfigs.findByName("release") }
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
