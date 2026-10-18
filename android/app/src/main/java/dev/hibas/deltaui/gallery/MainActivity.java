package dev.hibas.deltaui.gallery;

import dev.hibas.deltaui.DeltauiActivity;

/** Hosts the Rust app (`libgallery.so`, entry point `android_main`). */
public class MainActivity extends DeltauiActivity {
    static {
        System.loadLibrary("gallery");
    }
}
