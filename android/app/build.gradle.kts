plugins {
    id("com.android.application")
}

android {
    namespace = "dev.hibas.deltaui.gallery"
    compileSdk = 35
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = "dev.hibas.deltaui.gallery"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.0.1"
        ndk { abiFilters += listOf("arm64-v8a") }
    }
    // The Rust library is built by `android/build.sh` into src/main/jniLibs.
    buildTypes {
        release { signingConfig = signingConfigs.getByName("debug") }
    }
    packaging { jniLibs { useLegacyPackaging = false } }
    // deltaui's Java part (the activity with the system document pickers).
    sourceSets["main"].java.srcDir("../../crates/deltaui/android/java")
}

dependencies {
    // Avoids duplicate kotlin-stdlib-jdk7/jdk8 classes from older AndroidX versions.
    implementation(platform("org.jetbrains.kotlin:kotlin-bom:1.8.22"))
    implementation("androidx.appcompat:appcompat:1.7.0")
    // android-activity 0.6 supports this exact GameActivity version.
    implementation("androidx.games:games-activity:4.4.0")
}
