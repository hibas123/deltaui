# Release builds shrink the Java side with R8. Rust calls these by name through JNI.
-keep class dev.hibas.deltaui.** { *; }
-keepclasseswithmembernames class * {
    native <methods>;
}
# The native glue (android-activity) looks up GameActivity's classes and methods by name.
-keep class com.google.androidgamesdk.** { *; }
