import java.io.File

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.lsposed.lsparanoid")
}

val generatedRustAssetsDir = layout.buildDirectory.dir("generated/rustAssets")
val generatedRustJniLibsDir = layout.buildDirectory.dir("generated/rustJniLibs")
val nativeDir = rootProject.file("native")

lsparanoid {
    seed = 0x5B31C9A7
    classFilter = { cls ->
        cls.startsWith("battery.honey.") && !cls.startsWith("battery.honey.a.")
    }
    includeDependencies = false
    variantFilter = { variant -> variant.buildType == "release" }
}

android {
    namespace = "battery.honey"
    compileSdk = 34

    defaultConfig {
        applicationId = "battery.honey"
        minSdk = 26
        targetSdk = 34
        versionCode = 9
        versionName = "8.1-Awaken"

        ndk {
            abiFilters += listOf("arm64-v8a")
        }

        vectorDrawables {
            useSupportLibrary = true
        }
    }

    sourceSets {
        getByName("main") {
            assets.srcDir(generatedRustAssetsDir)
            jniLibs.srcDir(generatedRustJniLibsDir)
        }
    }

    signingConfigs {
        create("release") {
            val storePath = System.getenv("SIGNING_STORE_FILE")
            if (!storePath.isNullOrBlank() && File(storePath).exists()) {
                storeFile = File(storePath)
                storePassword = System.getenv("SIGNING_STORE_PASSWORD")
                keyAlias = System.getenv("SIGNING_KEY_ALIAS")
                keyPassword = System.getenv("SIGNING_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            isDebuggable = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
            val storePath = System.getenv("SIGNING_STORE_FILE")
            val hasReleaseKey = !storePath.isNullOrBlank() && File(storePath).exists()
            signingConfig = if (hasReleaseKey) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
        freeCompilerArgs += listOf(
            "-Xno-param-assertions",
            "-Xno-call-assertions",
            "-Xno-receiver-assertions"
        )
    }

    buildFeatures {
        compose = true
    }

    composeOptions {
        kotlinCompilerExtensionVersion = "1.5.3"
    }

    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
            excludes += "/META-INF/*.kotlin_module"
            excludes += "/META-INF/*.version"
            excludes += "/kotlin/**"
        }
        jniLibs {
            useLegacyPackaging = false
        }
    }
}

val buildRustBinaries by tasks.registering {
    description = "Builds LLVM-20 Amice-obfuscated native Rust daemons and libbhguard.so for arm64-v8a"
    inputs.files(fileTree(nativeDir) {
        include(
            "Cargo.toml",
            "Cargo.lock",
            "**/Cargo.toml",
            "**/build.rs",
            "**/exports.map",
            "**/src/**/*.rs",
            "tools/build_native.py"
        )
    })
    outputs.dir(generatedRustAssetsDir)
    outputs.dir(generatedRustJniLibsDir)

    doLast {
        val assetsOut = generatedRustAssetsDir.get().asFile
        val jniOut = generatedRustJniLibsDir.get().asFile
        val script = File(nativeDir, "tools/build_native.py")
        exec {
            workingDir = rootProject.projectDir
            commandLine(
                "python3",
                script.absolutePath,
                "--target", "aarch64-linux-android",
                "--assets-out", assetsOut.absolutePath,
                "--jnilibs-out", jniOut.absolutePath
            )
        }
    }
}

tasks.named("preBuild") {
    dependsOn(buildRustBinaries)
}

dependencies {
    implementation("androidx.core:core-ktx:1.12.0")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.7.0")
    implementation("androidx.activity:activity-compose:1.8.2")

    implementation("androidx.compose.ui:ui:1.5.4")
    implementation("androidx.compose.ui:ui-graphics:1.5.4")
    implementation("androidx.compose.material3:material3:1.1.1")
    implementation("androidx.compose.material:material-icons-extended:1.5.4")
    implementation("io.coil-kt:coil-compose:2.5.0")
}
