# Release builds shrink and obfuscate the Java side with R8. These are called by name.

# Rust calls the activity's deltaui* methods through JNI, and the activity calls its native
# method back (registered at startup).
-keep class dev.hibas.deltaui.DeltauiActivity { *; }
-keep class dev.hibas.deltaui.gallery.MainActivity { *; }
-keepclasseswithmembernames class * {
    native <methods>;
}

# GameActivity and GameTextInput: the native glue (android-activity) looks up their classes and
# methods by name.
-keep class com.google.androidgamesdk.** { *; }

# AccessKit's Android adapter loads its delegate (dev.accesskit.android.*) from a dex embedded in
# the native library at run time; nothing of it is in the APK to shrink.
