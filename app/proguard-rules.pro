# R8 full-mode hardening rules for Battery Honey.
# Keep only AndroidManifest entrypoints and the opaque JNI bridge.

-repackageclasses 'o'
-allowaccessmodification
-overloadaggressively
-optimizationpasses 5
-renamesourcefileattribute a

# Manifest components
-keep class battery.honey.MainActivity
-keep class battery.honey.OverlayActivity
-keep class battery.honey.HoneyService
-keep class battery.honey.BootReceiver
-keep class battery.honey.QSTileService

# Opaque JNI bridge into libbhguard.so
-keep class battery.honey.a.a {
    static native <methods>;
}

# Strip Kotlin metadata and debug info where safe
-assumenosideeffects class android.util.Log {
    public static boolean isLoggable(java.lang.String, int);
    public static int v(...);
    public static int d(...);
    public static int i(...);
    public static int w(...);
    public static int e(...);
    public static int wtf(...);
}
-assumenosideeffects class java.lang.Throwable {
    public void printStackTrace();
}
-assumenosideeffects class kotlin.jvm.internal.Intrinsics {
    public static void checkNotNullParameter(java.lang.Object, java.lang.String);
    public static void checkNotNullExpressionValue(java.lang.Object, java.lang.String);
    public static void checkExpressionValueIsNotNull(java.lang.Object, java.lang.String);
    public static void checkReturnedValueIsNotNull(java.lang.Object, java.lang.String);
    public static void checkFieldIsNotNull(java.lang.Object, java.lang.String);
    public static void checkParameterIsNotNull(java.lang.Object, java.lang.String);
}

-dontwarn okhttp3.**
-dontwarn okio.**
