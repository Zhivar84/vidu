plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "app.vidu.player"
    compileSdk = 36

    defaultConfig {
        applicationId = "app.vidu.player"
        minSdk = 24
        targetSdk = 36
        versionCode = 7
        versionName = "0.3.5"
        manifestPlaceholders["appLabel"] = "Vidu"

        ndk {
            abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64")
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".preview035"
            manifestPlaceholders["appLabel"] = "Vidu 0.3.5"
            versionNameSuffix = "-preview"
        }
    }

    externalNativeBuild {
        cmake {
            path = file("src/main/cpp/CMakeLists.txt")
            version = "3.22.1"
        }
    }

    ndkVersion = "27.2.12479018"

    System.getenv("ANDROID_NDK_HOME")?.takeIf { it.isNotBlank() }?.let {
        ndkPath = it
    }

    buildFeatures {
        compose = true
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
    implementation(platform("androidx.compose:compose-bom:2024.12.01"))
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui")
}
