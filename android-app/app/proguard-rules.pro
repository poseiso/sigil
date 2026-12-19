# Keep GameActivity and GameTextInput classes/methods accessed via JNI by android-activity
-keep class com.google.androidgamesdk.** { *; }
-keep class com.posei.sigil.MainActivity { *; }

# Keep all native method signatures
-keepclasseswithmembernames,includedescriptorclasses class * {
    native <methods>;
}
