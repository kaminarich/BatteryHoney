import java.io.File

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val generatedRustAssetsDir = layout.buildDirectory.dir("generated/rustAssets")
val nativeDir = rootProject.file("native")
val rustBinaries = listOf("batteryhoney-bin", "autocut-bin", "bypass-bin")

android {
    namespace = "battery.honey"
    compileSdk = 34

    defaultConfig {
        applicationId = "battery.honey"
        minSdk = 26
        targetSdk = 34
        versionCode = 8
        versionName = "8.1-Awaken"

        vectorDrawables {
            useSupportLibrary = true
        }
    }

    sourceSets {
        getByName("main") {
            assets.srcDir(generatedRustAssetsDir)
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
        }
        jniLibs {
            useLegacyPackaging = false
        }
    }
}

fun findAndroidNdkClang(): String {
    val explicit = System.getenv("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER")
    if (!explicit.isNullOrBlank() && File(explicit).exists()) return explicit

    val ndkCandidates = buildList {
        System.getenv("ANDROID_NDK_HOME")?.let { add(File(it)) }
        System.getenv("ANDROID_NDK_ROOT")?.let { add(File(it)) }
        val sdkRoot = System.getenv("ANDROID_HOME")
            ?: System.getenv("ANDROID_SDK_ROOT")
            ?: "/opt/android-sdk"
        File(sdkRoot, "ndk").listFiles()?.filter { it.isDirectory }
            ?.sortedByDescending { it.name }
            ?.let { addAll(it) }
    }

    val hostTags = listOf("linux-x86_64", "darwin-x86_64", "darwin-arm64")
    for (ndk in ndkCandidates) {
        for (host in hostTags) {
            val clang = File(ndk, "toolchains/llvm/prebuilt/$host/bin/aarch64-linux-android26-clang")
            if (clang.exists()) return clang.absolutePath
        }
    }
    throw GradleException(
        "Could not locate Android NDK aarch64-linux-android26-clang. " +
            "Set ANDROID_NDK_HOME or CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER."
    )
}

val buildRustBinaries by tasks.registering {
    description = "Compiles native Rust daemons for aarch64-linux-android and stages them into generated assets/bin/"
    inputs.files(fileTree(nativeDir) {
        include("Cargo.toml", "Cargo.lock", "**/Cargo.toml", "**/src/**/*.rs")
    })
    outputs.dir(generatedRustAssetsDir)

    doLast {
        val linker = findAndroidNdkClang()
        val cargoBin = System.getenv("CARGO") ?: "cargo"
        exec {
            workingDir = nativeDir
            environment("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", linker)
            environment("RUSTFLAGS", "-D warnings")
            commandLine(cargoBin, "build", "--release", "--target", "aarch64-linux-android")
        }
        val binDir = File(generatedRustAssetsDir.get().asFile, "bin")
        binDir.mkdirs()
        val outDir = File(nativeDir, "target/aarch64-linux-android/release")
        for (bin in rustBinaries) {
            val src = File(outDir, bin)
            val dst = File(binDir, bin)
            src.copyTo(dst, overwrite = true)
            dst.setExecutable(true, false)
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
