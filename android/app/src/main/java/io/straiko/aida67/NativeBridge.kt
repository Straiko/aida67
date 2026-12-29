package io.straiko.aida67

/**
 * JNI wrapper over `libaida67_android.so` (Rust `aida67-android-ffi` crate).
 */
object NativeBridge {
    init {
        System.loadLibrary("aida67_android")
    }

    external fun nativeInit(configDir: String, nativeLibDir: String): String
    external fun nativeGetState(): String
    external fun nativeImport(input: String): String
    external fun nativeRefreshSubscription(subId: String): String
    external fun nativeDeleteSubscription(subId: String): String
    external fun nativeSelectProfile(profileId: String): String
    external fun nativePingAll(): String
    external fun nativePickFastest(): String
    external fun nativeGenerateShareLink(targetId: String): String
    external fun nativeSetRoutingMode(mode: String): String
    external fun nativeSetSmartRuBypass(enabled: Boolean): String
    external fun nativeSetBypassCategory(category: String, enabled: Boolean): String
    external fun nativeSetExcludedApps(packagesJson: String): String
    external fun nativeAddCustomDomain(domain: String): String
    external fun nativeStartVpn(tunFd: Int, profileId: String): String
    external fun nativeStopVpn(): String
    external fun nativeGetTelemetry(): String
}
