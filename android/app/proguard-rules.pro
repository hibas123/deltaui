# The gallery's own R8 rules for release builds.

# deltaui's own rules come from crates/deltaui/android/proguard-rules.pro (see
# build.gradle.kts). The gallery's activity is started by name from the manifest.
-keep class dev.hibas.deltaui.gallery.MainActivity { *; }

# AccessKit's Android adapter loads its delegate (dev.accesskit.android.*) from a dex embedded in
# the native library at run time; nothing of it is in the APK to shrink.
