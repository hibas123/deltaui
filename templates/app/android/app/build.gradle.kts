plugins {
    id("com.android.application")
}

// Release signing comes from the environment, never from the repository:
//   APP_KEYSTORE=/path/to/release.keystore  APP_KEYSTORE_PASSWORD=...
//   APP_KEY_ALIAS=release (default)  APP_KEY_PASSWORD=... (default: the keystore password)
// `android/make-keystore.sh` creates one. Without a keystore the release build is signed with
// the debug key (fine for trying it out, not for publishing).
val keystore: String? = System.getenv("APP_KEYSTORE")

// deltaui's Java part (the activity: document pickers, shares, notifications) ships inside the
// deltaui crate; android/build.sh finds it with `cargo metadata` and passes `-PdeltauiJava=`.
val deltauiJava: String = (project.findProperty("deltauiJava") as String?)
    ?: error("run android/build.sh (it passes -PdeltauiJava=<the deltaui crate>/android/java)")

android {
    namespace = "{{app_id}}"
    compileSdk = 35

    defaultConfig {
        applicationId = "{{app_id}}"
        minSdk = 26
        targetSdk = 35
        // android/build.sh passes the crate's version and the commit count.
        versionCode = (project.findProperty("versionCode") as String?)?.toInt() ?: 1
        versionName = (project.findProperty("versionName") as String?) ?: "0.1.0"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    signingConfigs {
        if (keystore != null) {
            create("release") {
                storeFile = file(keystore)
                storePassword = System.getenv("APP_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("APP_KEY_ALIAS") ?: "release"
                keyPassword = System.getenv("APP_KEY_PASSWORD") ?: System.getenv("APP_KEYSTORE_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            // R8 shrinks the Java side: deltaui's rules (next to its Java part) keep what Rust
            // calls by name; proguard-rules.pro is for the app's own.
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "$deltauiJava/../proguard-rules.pro",
                "proguard-rules.pro",
            )
            signingConfig = signingConfigs.findByName("release") ?: run {
                logger.warn("APP_KEYSTORE is not set: signing the release build with the debug key")
                signingConfigs.getByName("debug")
            }
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    packaging { jniLibs { useLegacyPackaging = false } }
    sourceSets["main"].java.srcDir(deltauiJava)
    lint { disable += listOf("MissingTranslation", "GradleDependency") }
}

dependencies {
    // Avoids duplicate kotlin-stdlib-jdk7/jdk8 classes from older AndroidX versions.
    implementation(platform("org.jetbrains.kotlin:kotlin-bom:1.8.22"))
    implementation("androidx.appcompat:appcompat:1.7.0")
    // The GameActivity version deltaui's android-activity supports.
    implementation("androidx.games:games-activity:4.4.0")
}
