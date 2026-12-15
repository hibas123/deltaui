plugins {
    id("com.android.application")
}

// Release signing comes from the environment, never from the repository:
//   DELTAUI_KEYSTORE=/path/to/release.keystore  DELTAUI_KEYSTORE_PASSWORD=...
//   DELTAUI_KEY_ALIAS=deltaui (default)  DELTAUI_KEY_PASSWORD=... (default: the keystore password)
// `android/make-keystore.sh` creates one. Without a keystore the release build is signed with
// the debug key (fine for trying it out, not for publishing).
val keystore: String? = System.getenv("DELTAUI_KEYSTORE")

android {
    namespace = "dev.hibas.deltaui.gallery"
    compileSdk = 35
    ndkVersion = "27.2.12479018"

    defaultConfig {
        // A suffix installs a second copy beside the published one (benchmarks of a build that
        // is signed with another key): `DELTAUI_APP_ID_SUFFIX=.perf android/build.sh ...`.
        applicationId = "dev.hibas.deltaui.gallery" + (System.getenv("DELTAUI_APP_ID_SUFFIX") ?: "")
        minSdk = 26
        targetSdk = 35
        // `android/build.sh` passes the version code and name.
        versionCode = (project.findProperty("versionCode") as String?)?.toInt() ?: 1
        versionName = (project.findProperty("versionName") as String?) ?: "0.0.1"
        // `android/build.sh --abis ...` copies the libraries it built into src/main/jniLibs/<abi>.
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    signingConfigs {
        if (keystore != null) {
            create("release") {
                storeFile = file(keystore)
                storePassword = System.getenv("DELTAUI_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("DELTAUI_KEY_ALIAS") ?: "deltaui"
                keyPassword = System.getenv("DELTAUI_KEY_PASSWORD") ?: System.getenv("DELTAUI_KEYSTORE_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            // R8 shrinks and obfuscates the Java side: deltaui's rules keep what Rust calls by
            // name, the app's own add the rest. The Rust library is stripped by the plugin.
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "../../crates/deltaui/android/proguard-rules.pro",
                "proguard-rules.pro",
            )
            signingConfig = signingConfigs.findByName("release") ?: run {
                logger.warn("DELTAUI_KEYSTORE is not set: signing the release build with the debug key")
                signingConfigs.getByName("debug")
            }
        }
        // A release build that `simpleperf` can sample (see src/profile): android/build.sh --profile.
        create("profile") {
            initWith(getByName("release"))
            matchingFallbacks += listOf("release")
        }
    }
    packaging { jniLibs { useLegacyPackaging = false } }
    // deltaui's Java part (the activity with the system document pickers, shares, notifications).
    sourceSets["main"].java.srcDir("../../crates/deltaui/android/java")

    lint {
        // The gallery is a demo: no translations for the app name. The dependencies are pinned on
        // purpose (games-activity must be the version android-activity supports).
        disable += listOf("MissingTranslation", "GradleDependency")
    }
}

dependencies {
    // Avoids duplicate kotlin-stdlib-jdk7/jdk8 classes from older AndroidX versions.
    implementation(platform("org.jetbrains.kotlin:kotlin-bom:1.8.22"))
    implementation("androidx.appcompat:appcompat:1.7.0")
    // android-activity 0.6 supports this exact GameActivity version.
    implementation("androidx.games:games-activity:4.4.0")
}
