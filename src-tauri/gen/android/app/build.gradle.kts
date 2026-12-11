import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

// Release signing is driven by the environment so no secret ever lives in the
// repo. `scripts/android-env.sh` exports these when the keystore and pass file
// exist. Fail loudly on a release build rather than producing an unsigned APK.
val releaseKeystorePath = System.getenv("POCKETLIBRARY_KEYSTORE")
val releaseKeystorePassword = System.getenv("POCKETLIBRARY_KEYSTORE_PASS")
val releaseKeyAlias = System.getenv("POCKETLIBRARY_KEY_ALIAS") ?: "pocketlibrary"

val missingReleaseSigning = buildList {
    if (releaseKeystorePath.isNullOrBlank()) add("POCKETLIBRARY_KEYSTORE")
    if (releaseKeystorePassword.isNullOrBlank()) add("POCKETLIBRARY_KEYSTORE_PASS")
}
val releaseSigningReady = missingReleaseSigning.isEmpty()
val buildingRelease = gradle.startParameter.taskNames.any { it.contains("release", ignoreCase = true) }
if (buildingRelease && !releaseSigningReady) {
    throw GradleException(
        "Release signing is not configured: missing ${missingReleaseSigning.joinToString(", ")}. " +
            "Run `source scripts/android-env.sh` first, or export the variables manually."
    )
}

// Pin the NDK from NDK_HOME (see apply.py) so AGP finds llvm-strip.
val pocketLibraryNdkHome = System.getenv("NDK_HOME")
val pocketLibraryNdkRevision = pocketLibraryNdkHome?.let { home ->
    val sourceProperties = File(home, "source.properties")
    if (sourceProperties.isFile) {
        val properties = Properties()
        sourceProperties.inputStream().use { properties.load(it) }
        properties.getProperty("Pkg.Revision")?.trim()?.takeIf { it.isNotEmpty() }
    } else {
        null
    }
}

android {
    // SDK 37 is not yet offered by this machine's sdkmanager; 36 is supported by AGP 9.x.
    if (pocketLibraryNdkHome != null && pocketLibraryNdkRevision != null) {
        ndkPath = pocketLibraryNdkHome
        ndkVersion = pocketLibraryNdkRevision
    }
    compileSdk = 36
    namespace = "app.pocketlibrary"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "app.pocketlibrary"
        minSdk = 24
        targetSdk = 36
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    signingConfigs {
        if (releaseSigningReady) {
            create("release") {
                storeFile = file(releaseKeystorePath!!)
                storePassword = releaseKeystorePassword!!
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeystorePassword!!
            }
        }
    }
    buildTypes {
        getByName("debug") {
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
        }
        getByName("release") {
            if (releaseSigningReady) {
                signingConfig = signingConfigs.getByName("release")
            }
            optimization {
               enable = true
            }
            proguardFiles(
                *fileTree(".") {
                  include("**/*.pro")
                  exclude("build/**")
                }.files.toTypedArray()
            )
        }
    }
    packaging {
        jniLibs {
            // The spine engine dlopen()s libonnxruntime.so from
            // ApplicationInfo.nativeLibraryDir. With the modern AGP default
            // (useLegacyPackaging = false) native libs stay compressed inside
            // the APK and are mapped directly, so that directory has no
            // libonnxruntime.so. Force extraction on install instead.
            useLegacyPackaging = true
            keepDebugSymbols.add("**/libonnxruntime.so")
        }
    }
    androidResources {
        // The vendored alignment model is already a zstd frame. Storing it
        // avoids deflating high-entropy data a second time at build time.
        noCompress.add("zst")
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    buildFeatures {
        buildConfig = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

rust {
    rootDirRel = "../../../"
}

dependencies {
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    implementation("androidx.media3:media3-exoplayer:1.11.1")
    implementation("androidx.media3:media3-session:1.11.1")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = file("tauri.build.gradle.kts"))
