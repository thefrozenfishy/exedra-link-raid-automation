plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "io.github.thefrozenfishy.crysreader"
    compileSdk = 34

    defaultConfig {
        applicationId = "io.github.thefrozenfishy.crysreader"
        minSdk = 30 // AccessibilityService.takeScreenshot
        targetSdk = 34
        versionCode = (project.findProperty("versionCode") as String?)?.toInt() ?: 1
        versionName = (project.findProperty("versionName") as String?) ?: "dev"
    }

    // CI passes the release keystore through env vars (see docs/ANDROID.md); without it the APK is
    // signed with the debug key, which works but can't be installed over a build signed differently.
    val keystore = System.getenv("KEYSTORE_FILE")
    signingConfigs {
        if (keystore != null) {
            create("release") {
                storeFile = file(keystore)
                storePassword = System.getenv("KEYSTORE_PASSWORD")
                keyAlias = System.getenv("KEY_ALIAS")
                keyPassword = System.getenv("KEY_PASSWORD")
            }
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = false // JNI calls Bridge methods by name
            signingConfig = if (keystore != null) signingConfigs.getByName("release") else signingConfigs.getByName("debug")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    // on-device text recognition, Latin model bundled in the APK (works offline)
    implementation("com.google.mlkit:text-recognition:16.0.1")
}
