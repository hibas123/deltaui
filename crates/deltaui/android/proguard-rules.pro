# R8/ProGuard rules for deltaui's Java part (the sources next to this file). An app that shrinks
# its release build (`isMinifyEnabled = true`) needs them: Rust calls these classes and methods by
# name through JNI, and R8 can't see that. Add this file to the app's release build type:
#
#     proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"),
#                   "<the deltaui crate>/android/proguard-rules.pro", "proguard-rules.pro")
#
# Without them a release build fails at run time where Rust calls into Java: permissions are
# never asked (`permission::try_request` reports it), the keyboard, shares and pickers don't work.

# Everything of deltaui's Java part, under its own names.
-keep class dev.hibas.deltaui.** { *; }

# The native methods Java calls into Rust with (registered by name at startup).
-keepclasseswithmembernames class * {
    native <methods>;
}

# GameActivity and GameTextInput: the native glue (android-activity) looks up their classes and
# methods by name.
-keep class com.google.androidgamesdk.** { *; }
