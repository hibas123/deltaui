package dev.hibas.deltaui.gallery;

import com.google.androidgamesdk.GameActivity;

/** Hosts the Rust app (`libgallery.so`, entry point `android_main`). */
public class MainActivity extends GameActivity {
    static {
        System.loadLibrary("gallery");
    }
}
