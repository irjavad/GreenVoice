plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.irjavad.greenvoice"
    compileSdk = 34

    defaultConfig {
        applicationId = "com.irjavad.greenvoice"
        minSdk = 26
        targetSdk = 34
        versionCode = 430
        versionName = "4.3.0"

        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }

    signingConfigs {
        create("release") {
            val ks = file("../release.keystore")
            if (ks.exists()) {
                storeFile = ks
                storePassword = System.getenv("GV_STORE_PASS") ?: "greenvoice2026"
                keyAlias = System.getenv("GV_KEY_ALIAS") ?: "greenvoice"
                keyPassword = System.getenv("GV_KEY_PASS") ?: "greenvoice2026"
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            val ks = file("../release.keystore")
            if (ks.exists()) {
                signingConfig = signingConfigs.getByName("release")
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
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
    implementation("androidx.appcompat:appcompat:1.6.1")
    implementation("com.google.android.material:material:1.12.0")
}